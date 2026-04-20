//! VMCS 区域生命周期与字段编程：`VMCLEAR`/`VMPTRLD`、控制字段与 host/guest 状态占位。
//!
//! 字段编码见 Intel SDM Vol 3 Appendix B；`configure_minimal_64bit_guest_vmcs` 为教学用 **最小长模式 Guest**（`VMLAUNCH` 前置）。

use crate::hv::caps::rdmsr;

/// VMCS 字段编码（16 位索引 + 类型位，以 `u32` 传入 `vmwrite`）。
#[allow(dead_code)]
pub(crate) mod encoding {
    pub const CTRL_PIN_BASED: u32 = 0x4000;
    pub const CTRL_PROC_BASED: u32 = 0x4002;
    pub const CTRL_PROC_BASED2: u32 = 0x401E;
    pub const CTRL_EXIT: u32 = 0x400C;
    pub const CTRL_ENTRY: u32 = 0x4012;
    pub const HOST_CR0: u32 = 0x6C00;
    pub const HOST_CR3: u32 = 0x6C02;
    pub const HOST_CR4: u32 = 0x6C04;
    pub const HOST_RSP: u32 = 0x6C14;
    pub const HOST_RIP: u32 = 0x6C16;
    pub const GUEST_CR0: u32 = 0x6800;
    pub const GUEST_CR3: u32 = 0x6802;
    pub const GUEST_CR4: u32 = 0x6804;
    pub const GUEST_RSP: u32 = 0x681C;
    pub const GUEST_RIP: u32 = 0x681E;
    pub const GUEST_RFLAGS: u32 = 0x6820;
    pub const GUEST_ES_SELECTOR: u32 = 0x0800;
    pub const GUEST_CS_SELECTOR: u32 = 0x0802;
    pub const GUEST_SS_SELECTOR: u32 = 0x0804;
    pub const GUEST_DS_SELECTOR: u32 = 0x0806;
    pub const GUEST_FS_SELECTOR: u32 = 0x0808;
    pub const GUEST_GS_SELECTOR: u32 = 0x080A;
    pub const GUEST_TR_SELECTOR: u32 = 0x080E;
    pub const GUEST_LDTR_SELECTOR: u32 = 0x080C;
    pub const GUEST_ES_BASE: u32 = 0x6806;
    pub const GUEST_CS_BASE: u32 = 0x6808;
    pub const GUEST_SS_BASE: u32 = 0x680A;
    pub const GUEST_DS_BASE: u32 = 0x680C;
    pub const GUEST_FS_BASE: u32 = 0x680E;
    pub const GUEST_GS_BASE: u32 = 0x6810;
    pub const GUEST_LDTR_BASE: u32 = 0x6812;
    pub const GUEST_TR_BASE: u32 = 0x6814;
    pub const GUEST_GDTR_BASE: u32 = 0x6816;
    pub const GUEST_IDTR_BASE: u32 = 0x6818;
    pub const GUEST_CS_LIMIT: u32 = 0x4802;
    pub const GUEST_SS_LIMIT: u32 = 0x4804;
    pub const GUEST_DS_LIMIT: u32 = 0x4806;
    pub const GUEST_ES_LIMIT: u32 = 0x4800;
    pub const GUEST_FS_LIMIT: u32 = 0x4808;
    pub const GUEST_GS_LIMIT: u32 = 0x480A;
    pub const GUEST_LDTR_LIMIT: u32 = 0x480C;
    pub const GUEST_TR_LIMIT: u32 = 0x480E;
    pub const GUEST_CS_AR_BYTES: u32 = 0x4816;
    pub const GUEST_SS_AR_BYTES: u32 = 0x4818;
    pub const GUEST_DS_AR_BYTES: u32 = 0x481A;
    pub const GUEST_ES_AR_BYTES: u32 = 0x4814;
    pub const GUEST_FS_AR_BYTES: u32 = 0x481C;
    pub const GUEST_GS_AR_BYTES: u32 = 0x481E;
    pub const GUEST_TR_AR_BYTES: u32 = 0x4820;
    pub const GUEST_LDTR_AR_BYTES: u32 = 0x4822;
    pub const GUEST_IA32_EFER: u32 = 0x2806;
    pub const GUEST_SYSENTER_CS: u32 = 0x482A;
    pub const GUEST_SYSENTER_ESP: u32 = 0x6824;
    pub const GUEST_SYSENTER_EIP: u32 = 0x6826;
    pub const GUEST_DR7: u32 = 0x681A;
    pub const GUEST_INTERRUPTIBILITY_INFO: u32 = 0x4824;
    pub const GUEST_ACTIVITY_STATE: u32 = 0x4826;
    pub const VMCS_LINK_POINTER: u32 = 0x2800;
    pub const VM_EXIT_REASON: u32 = 0x4402;
    pub const EXIT_QUALIFICATION: u32 = 0x6400;
    pub const GUEST_PHYSICAL_ADDRESS: u32 = 0x2400;
    pub const GUEST_RAX: u32 = 0x6810;
    pub const EPT_POINTER: u32 = 0x201A;
    pub const HOST_ES_SELECTOR: u32 = 0x0C00;
    pub const HOST_CS_SELECTOR: u32 = 0x0C02;
    pub const HOST_SS_SELECTOR: u32 = 0x0C04;
    pub const HOST_DS_SELECTOR: u32 = 0x0C06;
    pub const HOST_FS_SELECTOR: u32 = 0x0C08;
    pub const HOST_GS_SELECTOR: u32 = 0x0C0A;
    pub const HOST_TR_SELECTOR: u32 = 0x0C0C;
    pub const HOST_FS_BASE: u32 = 0x6C06;
    pub const HOST_GS_BASE: u32 = 0x6C08;
    pub const HOST_TR_BASE: u32 = 0x6C0A;
    pub const HOST_GDTR_BASE: u32 = 0x6C0C;
    pub const HOST_IDTR_BASE: u32 = 0x6C0E;
}

const IA32_VMX_PINBASED_CTLS: u32 = 0x481;
const IA32_VMX_PROCBASED_CTLS: u32 = 0x482;
const IA32_VMX_EXIT_CTLS: u32 = 0x483;
const IA32_VMX_ENTRY_CTLS: u32 = 0x484;
const IA32_VMX_PROCBASED_CTLS2: u32 = 0x48B;
const IA32_VMX_CR0_FIXED0: u32 = 0x486;
const IA32_VMX_CR0_FIXED1: u32 = 0x487;
const IA32_VMX_CR4_FIXED0: u32 = 0x488;
const IA32_VMX_CR4_FIXED1: u32 = 0x489;

/// 与 KVM 相同的 `IA32_VMX_*_CTLS` 合法化：`(desired & high) | low`。
pub fn vmx_control_from_msr(msr: u32, desired: u32) -> u32 {
    let v = unsafe { rdmsr(msr) };
    let low = v as u32;
    let high = (v >> 32) as u32;
    (desired & high) | low
}

pub unsafe fn vmclear(vmcs_phys: u64) -> Result<(), ()> {
    let pa = vmcs_phys;
    let mut c: u8;
    unsafe {
        core::arch::asm!(
            "vmclear qword ptr [{p}]",
            "setc al",
            p = in(reg) &pa,
            out("al") c,
            options(nostack),
        );
    }
    if c != 0 { Err(()) } else { Ok(()) }
}

/// 将 `EPT_POINTER`（`EPTP`）写入当前 VMCS（启用 EPT 的 secondary control 已置位时调用）。
pub unsafe fn write_ept_pointer(eptp: u64) -> Result<(), ()> {
    unsafe { vmwrite(encoding::EPT_POINTER, eptp) }
}

pub unsafe fn vmptrld(vmcs_phys: u64) -> Result<(), ()> {
    let pa = vmcs_phys;
    let mut c: u8;
    unsafe {
        core::arch::asm!(
            "vmptrld qword ptr [{p}]",
            "setc al",
            p = in(reg) &pa,
            out("al") c,
            options(nostack),
        );
    }
    if c != 0 { Err(()) } else { Ok(()) }
}

/// `vmwrite`：值 → `rax`，字段编码 → `rcx`（64 位寄存器，满足 `VMWRITE` 操作数约束）。
pub unsafe fn vmwrite(field: u32, value: u64) -> Result<(), ()> {
    let mut c: u8;
    let enc = field as u64;
    unsafe {
        core::arch::asm!(
            "vmwrite rdx, rcx",
            "setc bl",
            in("rdx") value,
            in("rcx") enc,
            out("bl") c,
            options(nostack),
        );
    }
    if c != 0 { Err(()) } else { Ok(()) }
}

/// `vmread`：读出的值 → `rax`，字段编码 → `rcx`。
pub unsafe fn vmread(field: u32) -> Result<u64, ()> {
    let mut c: u8;
    let dst: u64;
    let enc = field as u64;
    unsafe {
        core::arch::asm!(
            "vmread rax, rcx",
            "setc bl",
            in("rcx") enc,
            out("rax") dst,
            out("bl") c,
            options(nostack),
        );
    }
    if c != 0 { Err(()) } else { Ok(dst) }
}

/// 写入最小宿主/访客占位（不启动 guest）。
pub unsafe fn write_minimal_placeholders(
    host_rsp: u64,
    host_rip: u64,
    guest_rip: u64,
) -> Result<(), ()> {
    use encoding::*;
    unsafe {
        vmwrite(GUEST_CR0, 0)?;
        vmwrite(GUEST_CR3, 0)?;
        vmwrite(GUEST_CR4, 0)?;
        vmwrite(GUEST_RSP, 0)?;
        vmwrite(GUEST_RIP, guest_rip)?;
        vmwrite(HOST_CR0, read_cr0())?;
        vmwrite(HOST_CR3, read_cr3())?;
        vmwrite(HOST_CR4, read_cr4())?;
        vmwrite(HOST_RSP, host_rsp)?;
        vmwrite(HOST_RIP, host_rip)?;
        vmwrite(CTRL_PIN_BASED, 0)?;
        vmwrite(CTRL_PROC_BASED, 0)?;
        vmwrite(CTRL_PROC_BASED2, 0)?;
        vmwrite(CTRL_EXIT, 0)?;
        vmwrite(CTRL_ENTRY, 0)?;
    }
    Ok(())
}

pub(crate) fn read_cr0_host() -> u64 {
    let v: u64;
    unsafe {
        core::arch::asm!("mov {}, cr0", out(reg) v, options(nomem, nostack));
    }
    v
}

pub(crate) fn read_cr3_host() -> u64 {
    let v: u64;
    unsafe {
        core::arch::asm!("mov {}, cr3", out(reg) v, options(nomem, nostack));
    }
    v
}

pub(crate) fn read_cr4_host() -> u64 {
    let v: u64;
    unsafe {
        core::arch::asm!("mov {}, cr4", out(reg) v, options(nomem, nostack));
    }
    v
}

unsafe fn read_cr0() -> u64 {
    read_cr0_host()
}

unsafe fn read_cr3() -> u64 {
    read_cr3_host()
}

unsafe fn read_cr4() -> u64 {
    read_cr4_host()
}
