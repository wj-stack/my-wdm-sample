//! 处理器与固件级虚拟化能力探测：CPUID、`IA32_FEATURE_CONTROL`、VMX/EPT 相关 MSR。
//!
//! 与第三方 hypervisor 冲突检测（`research.md` R-005）在本模块实现。

use core::arch::x86_64::__cpuid_count;

use shared_contract::{
    HV_FAILURE_EPT_NOT_SUPPORTED, HV_FAILURE_FEATURE_CONTROL_LOCKED, HV_FAILURE_HYPERVISOR_PRESENT,
    HV_FAILURE_NONE, HV_FAILURE_NOT_SUPPORTED, HV_FAILURE_VMX_DISABLED_IN_BIOS, HV_FEATURE_EPT,
    HV_FEATURE_UNRESTRICTED_GUEST, HV_FEATURE_VMX, HV_FEATURE_VPID, HvCapabilities,
};
use wdk_sys::ntddk::KeQueryActiveProcessorCount;

const IA32_FEATURE_CONTROL: u32 = 0x3A;
const IA32_VMX_BASIC: u32 = 0x480;
const IA32_VMX_EPT_VPID_CAP: u32 = 0x48C;

#[inline(always)]
pub(crate) unsafe fn rdmsr(msr: u32) -> u64 {
    let lo: u32;
    let hi: u32;
    unsafe {
        core::arch::asm!(
            "rdmsr",
            in("ecx") msr,
            out("eax") lo,
            out("edx") hi,
            options(nostack, preserves_flags),
        );
    }
    ((hi as u64) << 32) | lo as u64
}

/// 单处理器上的探测结果（不含处理器数量）。
#[derive(Clone, Copy)]
pub struct ProcessorProbe {
    pub feature_bits: u32,
    pub failure_reason: u32,
}

/// 读取 CPUID 并填充 `HvCapabilities`（`struct_size` 由调用方或本函数写入）。
pub fn fill_capabilities(out: &mut HvCapabilities) {
    let p = probe_processor();
    let count = unsafe { KeQueryActiveProcessorCount(core::ptr::null_mut()) } as u16;
    out.struct_size = core::mem::size_of::<HvCapabilities>() as u32;
    out.feature_bits = p.feature_bits;
    out.failure_reason = p.failure_reason;
    out.processor_count = count;
    out.reserved = 0;
}

/// 对当前处理器执行 VMX/EPT 相关探测（可在任意 CPU 上调用以得到一致结论）。
pub fn probe_processor() -> ProcessorProbe {
    if !has_vmx_cpu_flag() {
        return ProcessorProbe {
            feature_bits: 0,
            failure_reason: HV_FAILURE_NOT_SUPPORTED,
        };
    }

    if hypervisor_bit_set() {
        // 保守策略：已有 Type-1/2 hypervisor 时拒绝独占 VMX（R-005）。
        return ProcessorProbe {
            feature_bits: 0,
            failure_reason: HV_FAILURE_HYPERVISOR_PRESENT,
        };
    }

    let fc = unsafe { rdmsr(IA32_FEATURE_CONTROL) };
    let locked = (fc & 1) != 0;
    let vmx_outside_smx = (fc & (1 << 2)) != 0;
    if !vmx_outside_smx {
        return ProcessorProbe {
            feature_bits: 0,
            failure_reason: if locked {
                HV_FAILURE_FEATURE_CONTROL_LOCKED
            } else {
                HV_FAILURE_VMX_DISABLED_IN_BIOS
            },
        };
    }

    let mut bits = HV_FEATURE_VMX;

    let ept_cap = unsafe { rdmsr(IA32_VMX_EPT_VPID_CAP) };
    if (ept_cap & (1 << 0)) != 0 {
        bits |= HV_FEATURE_EPT;
    } else {
        return ProcessorProbe {
            feature_bits: bits,
            failure_reason: HV_FAILURE_EPT_NOT_SUPPORTED,
        };
    }
    if (ept_cap & (1 << 5)) != 0 {
        bits |= HV_FEATURE_VPID;
    }

    // unrestricted guest：常见实现位（占位，与真实 PROC2 能力位独立）
    if (ept_cap & (1 << 16)) != 0 {
        bits |= HV_FEATURE_UNRESTRICTED_GUEST;
    }

    ProcessorProbe {
        feature_bits: bits,
        failure_reason: HV_FAILURE_NONE,
    }
}

fn has_vmx_cpu_flag() -> bool {
    let r = __cpuid_count(1, 0);
    (r.ecx & (1 << 5)) != 0
}

fn hypervisor_bit_set() -> bool {
    let r = __cpuid_count(1, 0);
    (r.ecx & (1 << 31)) != 0
}

/// 第三方 hypervisor / 固件独占虚拟化冲突的快速检测（`research.md` R-005），独立于 `probe_processor` 供诊断复用。
pub fn detect_third_party_hypervisor_by_cpuid() -> bool {
    hypervisor_bit_set()
}

/// IA32_VMX_BASIC[30:0] VMCS 修订 ID（写入 VMXON/VMCS 区域首部）。
pub fn vmx_basic_revision() -> u32 {
    unsafe { rdmsr(IA32_VMX_BASIC) as u32 & 0x7FFF_FFFF }
}

/// 每 CPU `VMXON`→`VMCLEAR`→`VMPTRLD` 链路的失败阶段（对齐 T012 / FR-002 诊断）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VmxInitPartialStage {
    Vmxon,
    Vmclear,
    Vmptrld,
}

/// 部分初始化失败时输出可检索日志（WinDbg / 调试打印）；不改变返回码语义。
pub fn log_partial_init_failure(stage: VmxInitPartialStage, cpu_index: usize) {
    wdk::println!(
        "hv: partial VMX init failed stage={:?} cpu_index={}",
        stage,
        cpu_index
    );
}
