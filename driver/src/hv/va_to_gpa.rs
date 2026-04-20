//! 用户态虚拟地址 → GPA（软件页表遍历，禁用 `MmCopyVirtualMemory`）。
//!
//! **教学合规**：仅在授权实验环境使用；不得用于未授权访问他人进程或数据。
//!
//! **教学说明**：`EPROCESS::DirectoryTableBase` 偏移随 Windows 构建变化；此处使用 **固定偏移**（见 `EPROCESS_DIRECTORY_TABLE_BASE_OFFSET`），仅适用于本仓库验证环境。

use core::mem::MaybeUninit;

use shared_contract::{
    HV_PAGE_KIND_1G, HV_PAGE_KIND_2M, HV_PAGE_KIND_4K, HV_TRANSLATE_INVALID_PROCESS,
    HV_TRANSLATE_INVALID_VA, HV_TRANSLATE_OK, HV_TRANSLATE_WALK_FAILED, HvTranslateVaOutput,
};
use wdk_sys::{
    HANDLE, NTSTATUS, PEPROCESS, PHYSICAL_ADDRESS, SIZE_T, STATUS_INVALID_PARAMETER,
    STATUS_UNSUCCESSFUL,
    ntddk::{
        KeStackAttachProcess, KeUnstackDetachProcess, MmMapIoSpace, MmUnmapIoSpace,
        ObfDereferenceObject, PsLookupProcessByProcessId,
    },
};

const PAGE_SHIFT: u64 = 12;
const PAGE_SIZE: u64 = 1 << PAGE_SHIFT;
const PAGE_MASK: u64 = !(PAGE_SIZE - 1);

/// Win10/11 x64 常见偏移（**脆弱**：生产环境须用符号/版本表）。
const EPROCESS_DIRECTORY_TABLE_BASE_OFFSET: usize = 0x28;

const PTE_PRESENT: u64 = 1 << 0;
const PTE_LARGE: u64 = 1 << 7;

unsafe fn map_phys_page(pa: u64) -> Option<*mut u8> {
    let aligned = pa & PAGE_MASK;
    let phys = PHYSICAL_ADDRESS {
        QuadPart: aligned as i64,
    };
    let va = unsafe { MmMapIoSpace(phys, PAGE_SIZE as SIZE_T, 0) };
    if va.is_null() {
        None
    } else {
        Some(va.cast::<u8>())
    }
}

unsafe fn unmap_phys(va: *mut u8) {
    if !va.is_null() {
        unsafe { MmUnmapIoSpace(va.cast(), PAGE_SIZE as SIZE_T) };
    }
}

unsafe fn read_phys_u64_at(pa: u64) -> Result<u64, NTSTATUS> {
    let page_base = pa & PAGE_MASK;
    let off = (pa - page_base) as usize;
    let Some(mapped) = (unsafe { map_phys_page(page_base) }) else {
        return Err(STATUS_UNSUCCESSFUL);
    };
    let v = unsafe { mapped.add(off).cast::<u64>().read_unaligned() };
    unsafe { unmap_phys(mapped) };
    Ok(v)
}

/// 将用户 VA 翻译为 **4KiB 对齐 GPA 页** + 页内偏移 + 页类型。
///
/// # Safety
/// 调用者须确保 IRQL 与锁策略允许 `KeStackAttachProcess`。
pub unsafe fn translate_user_va_to_gpa(
    process_id: u64,
    virtual_address: u64,
) -> HvTranslateVaOutput {
    if virtual_address == 0 {
        return HvTranslateVaOutput {
            struct_size: core::mem::size_of::<HvTranslateVaOutput>() as u32,
            status_code: HV_TRANSLATE_INVALID_VA,
            gpa_page: 0,
            offset_in_page: 0,
            page_kind: 0,
        };
    }

    let mut process: PEPROCESS = core::ptr::null_mut();
    let st = unsafe { PsLookupProcessByProcessId(process_id as HANDLE, &raw mut process) };
    if !wdk::nt_success(st) || process.is_null() {
        return HvTranslateVaOutput {
            struct_size: core::mem::size_of::<HvTranslateVaOutput>() as u32,
            status_code: HV_TRANSLATE_INVALID_PROCESS,
            gpa_page: 0,
            offset_in_page: 0,
            page_kind: 0,
        };
    }

    let mut apc = MaybeUninit::<wdk_sys::KAPC_STATE>::uninit();
    unsafe { KeStackAttachProcess(process, apc.as_mut_ptr()) };

    let walk = unsafe { walk_page_tables(process, virtual_address) };

    unsafe {
        KeUnstackDetachProcess(apc.as_mut_ptr());
        ObfDereferenceObject(process.cast());
    }

    let walk = match walk {
        Ok(v) => v,
        Err(_) => {
            return HvTranslateVaOutput {
                struct_size: core::mem::size_of::<HvTranslateVaOutput>() as u32,
                status_code: HV_TRANSLATE_WALK_FAILED,
                gpa_page: 0,
                offset_in_page: 0,
                page_kind: 0,
            };
        }
    };

    HvTranslateVaOutput {
        struct_size: core::mem::size_of::<HvTranslateVaOutput>() as u32,
        status_code: HV_TRANSLATE_OK,
        gpa_page: walk.gpa_page,
        offset_in_page: walk.offset_in_page,
        page_kind: walk.page_kind,
    }
}

struct WalkResult {
    gpa_page: u64,
    offset_in_page: u32,
    page_kind: u32,
}

unsafe fn walk_page_tables(process: PEPROCESS, va: u64) -> Result<WalkResult, NTSTATUS> {
    let eproc = process.cast::<u8>();
    let dtb = unsafe {
        eproc
            .add(EPROCESS_DIRECTORY_TABLE_BASE_OFFSET)
            .cast::<u64>()
            .read_unaligned()
    };
    let cr3 = dtb & 0x000F_FFFF_FFFF_F000u64;

    let pml4_i = ((va >> 39) & 0x1FF) as usize;
    let pdpt_i = ((va >> 30) & 0x1FF) as usize;
    let pd_i = ((va >> 21) & 0x1FF) as usize;
    let pt_i = ((va >> 12) & 0x1FF) as usize;

    let pml4e = unsafe { read_phys_u64_at(cr3 + (pml4_i as u64 * 8)) }?;
    if (pml4e & PTE_PRESENT) == 0 {
        return Err(STATUS_INVALID_PARAMETER);
    }
    let pdpt_pa = pml4e & 0x000F_FFFF_FFFF_F000u64;

    let pdpte = unsafe { read_phys_u64_at(pdpt_pa + (pdpt_i as u64 * 8)) }?;
    if (pdpte & PTE_PRESENT) == 0 {
        return Err(STATUS_INVALID_PARAMETER);
    }
    if (pdpte & PTE_LARGE) != 0 {
        // 1G page
        let page_base = pdpte & 0x000F_FFFF_C000_0000u64;
        let offset = (va & 0x3FFF_FFFF) as u32;
        return Ok(WalkResult {
            gpa_page: page_base,
            offset_in_page: offset,
            page_kind: HV_PAGE_KIND_1G,
        });
    }
    let pd_pa = pdpte & 0x000F_FFFF_FFFF_F000u64;

    let pde = unsafe { read_phys_u64_at(pd_pa + (pd_i as u64 * 8)) }?;
    if (pde & PTE_PRESENT) == 0 {
        return Err(STATUS_INVALID_PARAMETER);
    }
    if (pde & PTE_LARGE) != 0 {
        // 2M page
        let page_base = pde & 0x000F_FFFF_FFE0_0000u64;
        let offset = (va & 0x1F_FFFF) as u32;
        return Ok(WalkResult {
            gpa_page: page_base,
            offset_in_page: offset,
            page_kind: HV_PAGE_KIND_2M,
        });
    }
    let pt_pa = pde & 0x000F_FFFF_FFFF_F000u64;

    let pte = unsafe { read_phys_u64_at(pt_pa + (pt_i as u64 * 8)) }?;
    if (pte & PTE_PRESENT) == 0 {
        return Err(STATUS_INVALID_PARAMETER);
    }
    let pfn = (pte & 0x000F_FFFF_FFFF_F000u64) >> 12;
    let gpa_page = pfn << 12;
    let offset_in_page = (va & (PAGE_SIZE - 1)) as u32;
    Ok(WalkResult {
        gpa_page,
        offset_in_page,
        page_kind: HV_PAGE_KIND_4K,
    })
}
