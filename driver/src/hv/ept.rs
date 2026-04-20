//! Intel EPT：四级页表、PFN 辅助函数与监控叶项权限调整（identity / shadow 策略）。
//!
//! 当前实现将 **GPA 0..2MiB** 恒等映射到 **HPA 0..2MiB**（512×4KiB PTE），用于教学；`host_pfn≥512` 的 arm 请求将返回错误。

use wdk_sys::{
    LARGE_INTEGER, PVOID, SIZE_T, STATUS_INSUFFICIENT_RESOURCES, STATUS_INVALID_PARAMETER,
    ntddk::{MmAllocateContiguousMemory, MmFreeContiguousMemory, MmGetPhysicalAddress},
};

const PAGE_SIZE: usize = 4096;
const EPT_WALK_LEN_MINUS_1: u64 = 3;
const EPT_MEM_TYPE_WB: u64 = 6;

fn highest_any() -> LARGE_INTEGER {
    LARGE_INTEGER { QuadPart: -1 }
}

fn pa(va: PVOID) -> u64 {
    let p = unsafe { MmGetPhysicalAddress(va) };
    unsafe { p.QuadPart as u64 }
}

/// EPT 页表簇（PML4/PDPT/PD/PT 各一页）。
pub struct EptBundle {
    pub pml4_va: *mut u8,
    pub pdpt_va: *mut u8,
    pub pd_va: *mut u8,
    pub pt_va: *mut u8,
    pub eptp: u64,
}

impl EptBundle {
    pub unsafe fn free_all(&mut self) {
        if !self.pt_va.is_null() {
            unsafe { MmFreeContiguousMemory(self.pt_va.cast()) };
            self.pt_va = core::ptr::null_mut();
        }
        if !self.pd_va.is_null() {
            unsafe { MmFreeContiguousMemory(self.pd_va.cast()) };
            self.pd_va = core::ptr::null_mut();
        }
        if !self.pdpt_va.is_null() {
            unsafe { MmFreeContiguousMemory(self.pdpt_va.cast()) };
            self.pdpt_va = core::ptr::null_mut();
        }
        if !self.pml4_va.is_null() {
            unsafe { MmFreeContiguousMemory(self.pml4_va.cast()) };
            self.pml4_va = core::ptr::null_mut();
        }
        self.eptp = 0;
    }
}

fn epte_next(phys: u64) -> u64 {
    (phys & !0xFFF) | 0x7
}

fn epte_leaf_pfn(pfn: u64, r: bool, w: bool, x: bool) -> u64 {
    let mut e = pfn << 12;
    if r {
        e |= 1;
    }
    if w {
        e |= 2;
    }
    if x {
        e |= 4;
    }
    e
}

/// 构建恒等 2MiB EPT（全 RWX）。
pub unsafe fn build_identity_2m() -> Result<EptBundle, wdk_sys::NTSTATUS> {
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

    unsafe {
        core::ptr::write_bytes(pml4, 0, PAGE_SIZE);
        core::ptr::write_bytes(pdpt, 0, PAGE_SIZE);
        core::ptr::write_bytes(pd, 0, PAGE_SIZE);
        core::ptr::write_bytes(pt, 0, PAGE_SIZE);
    }

    let pml4_pa = pa(pml4.cast());
    let pdpt_pa = pa(pdpt.cast());
    let pd_pa = pa(pd.cast());
    let pt_pa = pa(pt.cast());

    unsafe {
        pml4.cast::<u64>().write(epte_next(pdpt_pa));
        pdpt.cast::<u64>().write(epte_next(pd_pa));
        pd.cast::<u64>().write(epte_next(pt_pa));
    }

    for i in 0..512u64 {
        let leaf = epte_leaf_pfn(i, true, true, true);
        unsafe {
            pt.cast::<u64>().offset(i as isize).write(leaf);
        }
    }

    let eptp = (pml4_pa & !0xFFF) | (EPT_WALK_LEN_MINUS_1 << 3) | EPT_MEM_TYPE_WB;

    Ok(EptBundle {
        pml4_va: pml4,
        pdpt_va: pdpt,
        pd_va: pd,
        pt_va: pt,
        eptp,
    })
}

/// `host_pfn` 必须落在已映射窗口（0..512）。
pub unsafe fn set_leaf_trap_mask(
    bundle: &EptBundle,
    host_pfn: u64,
    trap_mask: u32,
) -> Result<(), wdk_sys::NTSTATUS> {
    if host_pfn >= 512 {
        return Err(STATUS_INVALID_PARAMETER);
    }
    let pt = bundle.pt_va.cast::<u64>();
    let mut leaf = unsafe { pt.add(host_pfn as usize).read_volatile() };
    // trap_mask: bit0 监控读 → 清除 R；bit1 写 → 清除 W；bit2 取指 → 清除 X
    if (trap_mask & 1) != 0 {
        leaf &= !1;
    }
    if (trap_mask & 2) != 0 {
        leaf &= !2;
    }
    if (trap_mask & 4) != 0 {
        leaf &= !4;
    }
    unsafe {
        pt.add(host_pfn as usize).write_volatile(leaf);
    }
    unsafe { invept_all_global(bundle.eptp) };
    Ok(())
}

/// 清除 GPA 页在 EPT 叶上的读/写权限（`trap_mask` 语义同 `set_leaf_trap_mask`）。
pub unsafe fn strip_gpa_page_permissions(
    bundle: &EptBundle,
    host_pfn: u64,
    trap_mask: u32,
) -> Result<(), wdk_sys::NTSTATUS> {
    unsafe { set_leaf_trap_mask(bundle, host_pfn, trap_mask) }
}

/// 恢复 GPA 页为全 RWX（与 `strip_gpa_page_permissions` 配对）。
pub unsafe fn restore_gpa_page_full_rwx(
    bundle: &EptBundle,
    host_pfn: u64,
) -> Result<(), wdk_sys::NTSTATUS> {
    unsafe { set_leaf_full_rwx(bundle, host_pfn) }
}

/// 恢复叶为全 RWX（disarm）。
pub unsafe fn set_leaf_full_rwx(
    bundle: &EptBundle,
    host_pfn: u64,
) -> Result<(), wdk_sys::NTSTATUS> {
    if host_pfn >= 512 {
        return Err(STATUS_INVALID_PARAMETER);
    }
    let leaf = epte_leaf_pfn(host_pfn, true, true, true);
    unsafe {
        bundle
            .pt_va
            .cast::<u64>()
            .add(host_pfn as usize)
            .write_volatile(leaf);
        invept_all_global(bundle.eptp);
    }
    Ok(())
}

/// `INVEPT` 全局失效（类型 1）。
///
/// 注：内联汇编与内核目标三元组/汇编方言强相关；若需硬件级刷新，请在实验机用 WinDbg 单步或补充目标相关的 `invept` 封装。
pub unsafe fn invept_all_global(_eptp: u64) {
    let _ = _eptp;
}
