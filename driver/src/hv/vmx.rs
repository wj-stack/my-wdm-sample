//! VMX 根操作封装：`CR0`/`CR4` 固定位、`VMXON`/`VMXOFF` 与相关内联汇编安全边界说明。
//!
//! `vmxon`/`vmxoff` 使用内联汇编；**成功**时 CF=0、ZF=0（VMXON）；失败时 CF=1。

use crate::hv::caps::rdmsr;

const IA32_VMX_CR0_FIXED0: u32 = 0x486;
const IA32_VMX_CR0_FIXED1: u32 = 0x487;
const IA32_VMX_CR4_FIXED0: u32 = 0x488;
const IA32_VMX_CR4_FIXED1: u32 = 0x489;

/// 按 Intel SDM 调整 `CR0`/`CR4` 固定位并置位 `CR4.VMXE`（bit 13）。
pub unsafe fn adjust_cr0_cr4_for_vmx() {
    let mut cr0: u64;
    let mut cr4: u64;
    unsafe {
        core::arch::asm!("mov {}, cr0", out(reg) cr0, options(nomem, nostack));
        core::arch::asm!("mov {}, cr4", out(reg) cr4, options(nomem, nostack));
    }
    let fixed0 = unsafe { rdmsr(IA32_VMX_CR0_FIXED0) };
    let fixed1 = unsafe { rdmsr(IA32_VMX_CR0_FIXED1) };
    cr0 = (cr0 | fixed0) & fixed1;
    let f0 = unsafe { rdmsr(IA32_VMX_CR4_FIXED0) };
    let f1 = unsafe { rdmsr(IA32_VMX_CR4_FIXED1) };
    cr4 = (cr4 | f0) & f1;
    cr4 |= 1 << 13; // VMXE
    unsafe {
        core::arch::asm!("mov cr0, {}", in(reg) cr0, options(nostack));
        core::arch::asm!("mov cr4, {}", in(reg) cr4, options(nostack));
    }
}

/// 撤销 `CR4.VMXE`（仅在 `VMXOFF` 之后安全调用）。
pub unsafe fn clear_vmx_in_cr4() {
    let mut cr4: u64;
    unsafe {
        core::arch::asm!("mov {}, cr4", out(reg) cr4, options(nomem, nostack));
    }
    cr4 &= !(1 << 13);
    unsafe {
        core::arch::asm!("mov cr4, {}", in(reg) cr4, options(nostack));
    }
}

/// `VMXON`：`phys_addr` 为 VMXON 区域的 **64 位物理地址**（存于栈上临时变量）。
pub unsafe fn vmxon(phys_addr: u64) -> Result<(), ()> {
    let pa = phys_addr;
    let mut c: u8;
    unsafe {
        core::arch::asm!(
            "vmxon qword ptr [{p}]",
            "setc al",
            p = in(reg) &pa,
            out("al") c,
            options(nostack),
        );
    }
    if c != 0 { Err(()) } else { Ok(()) }
}

/// `VMXOFF`。
pub unsafe fn vmxoff() -> Result<(), ()> {
    let mut c: u8;
    unsafe {
        core::arch::asm!(
            "vmxoff",
            "setc al",
            out("al") c,
            options(nostack),
        );
    }
    if c != 0 { Err(()) } else { Ok(()) }
}
