//! 最小 `VMLAUNCH` / `VM-exit` / `VMXOFF` 教学路径（单 CPU、当前 VMCS）。
//!
//! 依赖：`IOCTL_HV_START` 已成功、`VMPTRLD` 当前 CPU 的 VMCS。仅在 `HV_START_FLAG_RUN_MINIMAL_GUEST` 时由 `state::try_start` 调用。

use wdk_sys::{
    LARGE_INTEGER, PVOID, SIZE_T, STATUS_INSUFFICIENT_RESOURCES,
    ntddk::{MmAllocateContiguousMemory, MmFreeContiguousMemory, MmGetPhysicalAddress},
};

use crate::hv::guest_image::{MINIMAL_GUEST_BYTES, EXPECTED_VMCALL_EXIT_REASON};
use crate::hv::state::HypervisorGlobals;
use crate::hv::vmcs::{self, encoding};
use crate::hv::vmexit;
use crate::hv::vmx::vmxoff;

const PAGE_SIZE: usize = 4096;

fn highest_any() -> LARGE_INTEGER {
    LARGE_INTEGER { QuadPart: -1 }
}

fn pa(va: PVOID) -> u64 {
    let p = unsafe { MmGetPhysicalAddress(va) };
    unsafe { p.QuadPart as u64 }
}

fn pfn_from_pa(pa_addr: u64) -> u64 {
    pa_addr >> 12
}

struct GuestPages {
    pml4: *mut u8,
    pdpt: *mut u8,
    pd: *mut u8,
    pt: *mut u8,
    code: *mut u8,
    stack: *mut u8,
}

impl GuestPages {
    unsafe fn free_all(&mut self) {
        if !self.pt.is_null() {
            unsafe { MmFreeContiguousMemory(self.pt.cast()) };
            self.pt = core::ptr::null_mut();
        }
        if !self.pd.is_null() {
            unsafe { MmFreeContiguousMemory(self.pd.cast()) };
            self.pd = core::ptr::null_mut();
        }
        if !self.pdpt.is_null() {
            unsafe { MmFreeContiguousMemory(self.pdpt.cast()) };
            self.pdpt = core::ptr::null_mut();
        }
        if !self.pml4.is_null() {
            unsafe { MmFreeContiguousMemory(self.pml4.cast()) };
            self.pml4 = core::ptr::null_mut();
        }
        if !self.code.is_null() {
            unsafe { MmFreeContiguousMemory(self.code.cast()) };
            self.code = core::ptr::null_mut();
        }
        if !self.stack.is_null() {
            unsafe { MmFreeContiguousMemory(self.stack.cast()) };
            self.stack = core::ptr::null_mut();
        }
    }
}

unsafe fn alloc_guest_pages() -> Result<GuestPages, wdk_sys::NTSTATUS> {
    let mut high = highest_any();
    let pml4 = unsafe { MmAllocateContiguousMemory(PAGE_SIZE as SIZE_T, high).cast::<u8>() };
    if pml4.is_null() {
        return Err(STATUS_INSUFFICIENT_RESOURCES);
    }
    high = highest_any();
    let pdpt = unsafe { MmAllocateContiguousMemory(PAGE_SIZE as SIZE_T, high).cast::<u8>() };
    if pdpt.is_null() {
        unsafe { MmFreeContiguousMemory(pml4.cast()) };
        return Err(STATUS_INSUFFICIENT_RESOURCES);
    }
    high = highest_any();
    let pd = unsafe { MmAllocateContiguousMemory(PAGE_SIZE as SIZE_T, high).cast::<u8>() };
    if pd.is_null() {
        unsafe {
            MmFreeContiguousMemory(pml4.cast());
            MmFreeContiguousMemory(pdpt.cast());
        }
        return Err(STATUS_INSUFFICIENT_RESOURCES);
    }
    high = highest_any();
    let pt = unsafe { MmAllocateContiguousMemory(PAGE_SIZE as SIZE_T, high).cast::<u8>() };
    if pt.is_null() {
        unsafe {
            MmFreeContiguousMemory(pml4.cast());
            MmFreeContiguousMemory(pdpt.cast());
            MmFreeContiguousMemory(pd.cast());
        }
        return Err(STATUS_INSUFFICIENT_RESOURCES);
    }
    high = highest_any();
    let code = unsafe { MmAllocateContiguousMemory(PAGE_SIZE as SIZE_T, high).cast::<u8>() };
    if code.is_null() {
        unsafe {
            MmFreeContiguousMemory(pml4.cast());
            MmFreeContiguousMemory(pdpt.cast());
            MmFreeContiguousMemory(pd.cast());
            MmFreeContiguousMemory(pt.cast());
        }
        return Err(STATUS_INSUFFICIENT_RESOURCES);
    }
    high = highest_any();
    let stack = unsafe { MmAllocateContiguousMemory(PAGE_SIZE as SIZE_T, high).cast::<u8>() };
    if stack.is_null() {
        unsafe {
            MmFreeContiguousMemory(pml4.cast());
            MmFreeContiguousMemory(pdpt.cast());
            MmFreeContiguousMemory(pd.cast());
            MmFreeContiguousMemory(pt.cast());
            MmFreeContiguousMemory(code.cast());
        }
        return Err(STATUS_INSUFFICIENT_RESOURCES);
    }

    unsafe {
        core::ptr::write_bytes(pml4, 0, PAGE_SIZE);
        core::ptr::write_bytes(pdpt, 0, PAGE_SIZE);
        core::ptr::write_bytes(pd, 0, PAGE_SIZE);
        core::ptr::write_bytes(pt, 0, PAGE_SIZE);
        core::ptr::write_bytes(code, 0, PAGE_SIZE);
        core::ptr::write_bytes(stack, 0, PAGE_SIZE);
    }

    Ok(GuestPages {
        pml4,
        pdpt,
        pd,
        pt,
        code,
        stack,
    })
}

unsafe fn fill_guest_pt(pages: &GuestPages) {
    let pdpt_pa = pa(pages.pdpt.cast());
    let pd_pa = pa(pages.pd.cast());
    let pt_pa = pa(pages.pt.cast());
    unsafe {
        pages.pml4.cast::<u64>().write((pdpt_pa & !0xFFF) | 0x7);
        pages.pdpt.cast::<u64>().write((pd_pa & !0xFFF) | 0x7);
        pages.pd.cast::<u64>().write((pt_pa & !0xFFF) | 0x7);
    }
    for i in 0..512u64 {
        let leaf = (i << 12) | 0x107;
        unsafe {
            pages.pt.cast::<u64>().offset(i as isize).write(leaf);
        }
    }
}

fn read_cs_selector() -> u16 {
    let v: u16;
    unsafe {
        core::arch::asm!("mov {0:x}, cs", out(reg) v, options(nomem, nostack));
    }
    v
}

/// 在当前 CPU 上配置 VMCS 并执行一次 `VMLAUNCH`；成功进入 guest 后经 `VMCALL` VM-exit → `VMXOFF` 返回。
///
/// # Safety
/// 调用方须已 `VMXON`/`VMPTRLD` 当前 `ctx`，且与 `g.ept` 一致（恒等 EPT）。
pub unsafe fn run_minimal_guest_on_current_cpu(
    g: &mut HypervisorGlobals,
    cpu_idx: usize,
) -> Result<(), ()> {
    let ctx = match g.contexts.get_mut(cpu_idx) {
        Some(c) => c,
        None => return Err(()),
    };
    if g.ept.is_none() {
        match unsafe { crate::hv::ept::build_identity_2m() } {
            Ok(b) => g.ept = Some(b),
            Err(_) => return Err(()),
        }
    }
    let eptp = g.ept.as_ref().map(|b| b.eptp).unwrap_or(0);
    if eptp == 0 {
        return Err(());
    }

    let mut pages = match unsafe { alloc_guest_pages() } {
        Ok(p) => p,
        Err(_) => return Err(()),
    };

    unsafe { fill_guest_pt(&pages) };

    let guest_cr3 = pa(pages.pml4.cast()) & !0xFFF;
    let code_pa = pa(pages.code.cast());
    let stack_top = unsafe { pages.stack.add(PAGE_SIZE) } as u64;

    unsafe {
        core::ptr::copy_nonoverlapping(
            MINIMAL_GUEST_BYTES.as_ptr(),
            pages.code,
            MINIMAL_GUEST_BYTES.len(),
        );
    }

    let guest_rip = code_pa;
    let guest_rsp = stack_top;

    let host_sel = read_cs_selector() as u64;
    let host_cs = host_sel;
    let host_ds = host_sel;
    let host_es = host_sel;
    let host_ss = host_sel;

    let host_sp = ctx.host_stack_top - 8;
    unsafe {
        (host_sp as *mut u64).write(hv_minimal_guest_vmexit_epilogue as *const () as usize as u64);
    }

    unsafe {
        vmcs::vmptrld(ctx.vmcs_pa).map_err(|_| ())?;
        configure_minimal_64bit_guest_vmcs(
            host_sp,
            vmexit_entry as *const () as u64,
            guest_cr3,
            guest_rip,
            guest_rsp,
            eptp,
            host_cs,
            host_ds,
            host_es,
            host_ss,
        )?;
    }

    let launch_err = unsafe { vmlaunch() };
    match launch_err {
        Err(()) => {
            unsafe {
                pages.free_all();
            }
            Err(())
        }
        Ok(()) => {
            unsafe {
                core::mem::forget(pages);
                core::hint::unreachable_unchecked();
            }
        }
    }
}

unsafe extern "C" {
    fn vmexit_entry();
}

#[unsafe(no_mangle)]
pub extern "C" fn hv_minimal_guest_vmexit_epilogue() {
    wdk::println!("hv: minimal guest VMX path returned after VMXOFF");
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn vmexit_host_rust() -> u8 {
    let reason = match unsafe { vmcs::vmread(encoding::VM_EXIT_REASON) } {
        Ok(r) => r as u32,
        Err(()) => 0xFFFF_FFFF,
    };
    let qual = unsafe { vmcs::vmread(encoding::EXIT_QUALIFICATION).unwrap_or(0) };
    let gpa = unsafe { vmcs::vmread(encoding::GUEST_PHYSICAL_ADDRESS).unwrap_or(0) };
    let rax = unsafe { vmcs::vmread(encoding::GUEST_RAX).unwrap_or(0) };

    unsafe {
        vmexit::dispatch_exit_reason(reason, qual, pfn_from_pa(gpa), rax);
    }

    if reason == EXPECTED_VMCALL_EXIT_REASON {
        wdk::println!(
            "hv: first VMCALL VM-exit reason={} (expected {})",
            reason, EXPECTED_VMCALL_EXIT_REASON
        );
    }

    let _ = unsafe { vmxoff() };
    1u8
}

core::arch::global_asm!(
    ".global vmexit_entry",
    "vmexit_entry:",
    "push rbp",
    "mov rbp, rsp",
    "sub rsp, 32",
    "call vmexit_host_rust",
    "cmp al, 0",
    "je 1f",
    "leave",
    "ret",
    "1:",
    "vmresume",
    "ud2",
);

unsafe fn configure_minimal_64bit_guest_vmcs(
    host_rsp: u64,
    host_rip: u64,
    guest_cr3: u64,
    guest_rip: u64,
    guest_rsp: u64,
    eptp: u64,
    host_cs: u64,
    host_ds: u64,
    host_es: u64,
    host_ss: u64,
) -> Result<(), ()> {
    use encoding::*;

    let pin = vmcs::vmx_control_from_msr(0x481, 0);
    let proc1_desired = (1u32 << 31) | (1u32 << 18);
    let proc1 = vmcs::vmx_control_from_msr(0x482, proc1_desired);
    let proc2_desired = 1u32 << 1;
    let proc2 = vmcs::vmx_control_from_msr(0x48B, proc2_desired);
    let exit_desired = 1u32 << 9;
    let exit_ctrl = vmcs::vmx_control_from_msr(0x483, exit_desired);
    let entry_desired = (1u32 << 9) | (1u32 << 15);
    let entry_ctrl = vmcs::vmx_control_from_msr(0x484, entry_desired);

    let f0 = unsafe { crate::hv::caps::rdmsr(0x486) };
    let f1 = unsafe { crate::hv::caps::rdmsr(0x487) };
    let guest_cr0 = (0x8000_0001u64 | f0) & f1;
    let f4_0 = unsafe { crate::hv::caps::rdmsr(0x488) };
    let f4_1 = unsafe { crate::hv::caps::rdmsr(0x489) };
    let guest_cr4 = ((1u64 << 5) | (1u64 << 9) | f4_0) & f4_1;

    unsafe {
        vmcs::vmwrite(VMCS_LINK_POINTER, 0xFFFF_FFFF_FFFF_FFFF)?;
        vmcs::vmwrite(CTRL_PIN_BASED, pin as u64)?;
        vmcs::vmwrite(CTRL_PROC_BASED, proc1 as u64)?;
        vmcs::vmwrite(CTRL_PROC_BASED2, proc2 as u64)?;
        vmcs::vmwrite(CTRL_EXIT, exit_ctrl as u64)?;
        vmcs::vmwrite(CTRL_ENTRY, entry_ctrl as u64)?;

        vmcs::vmwrite(GUEST_CR0, guest_cr0)?;
        vmcs::vmwrite(GUEST_CR3, guest_cr3)?;
        vmcs::vmwrite(GUEST_CR4, guest_cr4)?;
        vmcs::vmwrite(GUEST_RSP, guest_rsp)?;
        vmcs::vmwrite(GUEST_RIP, guest_rip)?;
        vmcs::vmwrite(GUEST_RFLAGS, 0x2)?;

        vmcs::vmwrite(GUEST_ES_SELECTOR, 0x10)?;
        vmcs::vmwrite(GUEST_CS_SELECTOR, 0x10)?;
        vmcs::vmwrite(GUEST_SS_SELECTOR, 0x18)?;
        vmcs::vmwrite(GUEST_DS_SELECTOR, 0x18)?;
        vmcs::vmwrite(GUEST_FS_SELECTOR, 0)?;
        vmcs::vmwrite(GUEST_GS_SELECTOR, 0)?;
        vmcs::vmwrite(GUEST_LDTR_SELECTOR, 0)?;
        vmcs::vmwrite(GUEST_TR_SELECTOR, 0)?;

        vmcs::vmwrite(GUEST_ES_BASE, 0)?;
        vmcs::vmwrite(GUEST_CS_BASE, 0)?;
        vmcs::vmwrite(GUEST_SS_BASE, 0)?;
        vmcs::vmwrite(GUEST_DS_BASE, 0)?;
        vmcs::vmwrite(GUEST_FS_BASE, 0)?;
        vmcs::vmwrite(GUEST_GS_BASE, 0)?;
        vmcs::vmwrite(GUEST_LDTR_BASE, 0)?;
        vmcs::vmwrite(GUEST_TR_BASE, 0)?;
        vmcs::vmwrite(GUEST_GDTR_BASE, 0)?;
        vmcs::vmwrite(GUEST_IDTR_BASE, 0)?;

        vmcs::vmwrite(GUEST_ES_LIMIT, 0xFFFF)?;
        vmcs::vmwrite(GUEST_CS_LIMIT, 0xFFFF_FFFF)?;
        vmcs::vmwrite(GUEST_SS_LIMIT, 0xFFFF_FFFF)?;
        vmcs::vmwrite(GUEST_DS_LIMIT, 0xFFFF_FFFF)?;
        vmcs::vmwrite(GUEST_FS_LIMIT, 0xFFFF_FFFF)?;
        vmcs::vmwrite(GUEST_GS_LIMIT, 0xFFFF_FFFF)?;
        vmcs::vmwrite(GUEST_LDTR_LIMIT, 0xFFFF)?;
        vmcs::vmwrite(GUEST_TR_LIMIT, 0xFFFF_FFFF)?;

        vmcs::vmwrite(GUEST_ES_AR_BYTES, 0xC093)?;
        vmcs::vmwrite(GUEST_CS_AR_BYTES, 0xA09B)?;
        vmcs::vmwrite(GUEST_SS_AR_BYTES, 0xC093)?;
        vmcs::vmwrite(GUEST_DS_AR_BYTES, 0xC093)?;
        vmcs::vmwrite(GUEST_FS_AR_BYTES, 0xC093)?;
        vmcs::vmwrite(GUEST_GS_AR_BYTES, 0xC093)?;
        vmcs::vmwrite(GUEST_LDTR_AR_BYTES, 0x0001_0000)?;
        vmcs::vmwrite(GUEST_TR_AR_BYTES, 0x008B)?;

        vmcs::vmwrite(GUEST_IA32_EFER, 0x500)?;
        vmcs::vmwrite(GUEST_DR7, 0x400)?;
        vmcs::vmwrite(GUEST_INTERRUPTIBILITY_INFO, 0)?;
        vmcs::vmwrite(GUEST_ACTIVITY_STATE, 0)?;
        vmcs::vmwrite(GUEST_SYSENTER_CS, 0)?;
        vmcs::vmwrite(GUEST_SYSENTER_ESP, 0)?;
        vmcs::vmwrite(GUEST_SYSENTER_EIP, 0)?;

        vmcs::vmwrite(HOST_CR0, vmcs::read_cr0_host())?;
        vmcs::vmwrite(HOST_CR3, vmcs::read_cr3_host())?;
        vmcs::vmwrite(HOST_CR4, vmcs::read_cr4_host())?;
        vmcs::vmwrite(HOST_RSP, host_rsp)?;
        vmcs::vmwrite(HOST_RIP, host_rip)?;

        vmcs::vmwrite(HOST_ES_SELECTOR, host_es)?;
        vmcs::vmwrite(HOST_CS_SELECTOR, host_cs)?;
        vmcs::vmwrite(HOST_SS_SELECTOR, host_ss)?;
        vmcs::vmwrite(HOST_DS_SELECTOR, host_ds)?;
        vmcs::vmwrite(HOST_FS_SELECTOR, 0)?;
        vmcs::vmwrite(HOST_GS_SELECTOR, 0)?;
        vmcs::vmwrite(HOST_TR_SELECTOR, 0)?;

        vmcs::vmwrite(HOST_FS_BASE, 0)?;
        vmcs::vmwrite(HOST_GS_BASE, 0)?;
        vmcs::vmwrite(HOST_TR_BASE, 0)?;
        vmcs::vmwrite(HOST_GDTR_BASE, 0)?;
        vmcs::vmwrite(HOST_IDTR_BASE, 0)?;

        vmcs::vmwrite(EPT_POINTER, eptp)?;
    }
    Ok(())
}

unsafe fn vmlaunch() -> Result<(), ()> {
    let mut c: u8;
    unsafe {
        core::arch::asm!("vmlaunch", "setc al", out("al") c, options(nostack));
    }
    if c != 0 {
        Err(())
    } else {
        Ok(())
    }
}
