//! VMCS 区域生命周期与字段编程：`VMCLEAR`/`VMPTRLD`、控制字段与 host/guest 状态占位。
//!
//! 字段编码见 Intel SDM Vol 3 Appendix B；此处仅写入教学用 **最小宿主/访客占位**，不执行 `VMLAUNCH`。

/// VMCS 字段编码（16 位索引 + 类型位，以 `u32` 传入 `vmwrite`）。
#[allow(dead_code)]
mod encoding {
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
    const EPT_POINTER: u32 = 0x0000_201A;
    unsafe { vmwrite(EPT_POINTER, eptp) }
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

/// `vmwrite`：第一个操作数为 **值**，第二个为 **字段编码**（与 Intel 汇编助记符顺序一致）。
pub unsafe fn vmwrite(field: u32, value: u64) -> Result<(), ()> {
    let mut c: u8;
    unsafe {
        core::arch::asm!(
            "vmwrite {v}, {f:e}",
            "setc al",
            v = in(reg) value,
            f = in(reg) field as u64,
            out("al") c,
            options(nostack),
        );
    }
    if c != 0 { Err(()) } else { Ok(()) }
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

unsafe fn read_cr0() -> u64 {
    let v: u64;
    unsafe {
        core::arch::asm!("mov {}, cr0", out(reg) v, options(nomem, nostack));
    }
    v
}

unsafe fn read_cr3() -> u64 {
    let v: u64;
    unsafe {
        core::arch::asm!("mov {}, cr3", out(reg) v, options(nomem, nostack));
    }
    v
}

unsafe fn read_cr4() -> u64 {
    let v: u64;
    unsafe {
        core::arch::asm!("mov {}, cr4", out(reg) v, options(nomem, nostack));
    }
    v
}
