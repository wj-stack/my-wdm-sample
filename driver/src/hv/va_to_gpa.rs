//! 用户态虚拟地址 → GPA（软件页表遍历，禁用 `MmCopyVirtualMemory`）。
//!
//! **VM root**：调用方提供 **`directory_table_base`（CR3）**，仅 **物理读页表**；不使用 `PsLookupProcessByProcessId` / `KeStackAttachProcess`。
//!
//! 与无痕读/写一致：**须先 `IOCTL_HV_START`**；每次 `MmMapIoSpace` 读物理页前对 PFN 做 **`hv_ensure_ept_identity_pfn`**。
//!
//! 详细跟踪日志前缀 **`hv:gva:`**（DbgView / 调试器）；关闭可将 `GVA_TRANSLATE_VERBOSE` 设为 `false`。
//!
//! **教学合规**：仅在授权实验环境使用；不得用于未授权访问他人进程或数据。

use shared_contract::{
    HV_PAGE_KIND_1G, HV_PAGE_KIND_2M, HV_PAGE_KIND_4K, HV_TRANSLATE_HV_INACTIVE,
    HV_TRANSLATE_INVALID_CR3, HV_TRANSLATE_INVALID_VA, HV_TRANSLATE_OK,
    HV_TRANSLATE_WALK_FAILED, HvTranslateVaOutput,
};
use wdk::println;
use wdk_sys::{
    NTSTATUS, PHYSICAL_ADDRESS, SIZE_T, STATUS_INVALID_PARAMETER, STATUS_UNSUCCESSFUL,
    ntddk::{MmMapIoSpace, MmUnmapIoSpace},
};

use crate::hv::state::{hv_ensure_ept_identity_pfn, hv_guest_memory_ops_ready};

/// 设为 `false` 可关闭本模块内 `println!` 跟踪（仍保留 walk 失败等关键一行）。
const GVA_TRANSLATE_VERBOSE: bool = true;

const PAGE_SHIFT: u64 = 12;
const PAGE_SIZE: u64 = 1 << PAGE_SHIFT;
const PAGE_MASK: u64 = !(PAGE_SIZE - 1);
const CR3_PAGE_MASK: u64 = 0x000F_FFFF_FFFF_F000u64;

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
    let pfn = page_base >> PAGE_SHIFT;
    if unsafe { hv_ensure_ept_identity_pfn(pfn).is_err() } {
        if GVA_TRANSLATE_VERBOSE {
            println!(
                "hv:gva: read_phys FAIL hv_ensure_ept_identity_pfn pa={:#x} page_base={:#x} pfn={:#x}",
                pa, page_base, pfn
            );
        }
        return Err(STATUS_UNSUCCESSFUL);
    }
    let off = (pa - page_base) as usize;
    let Some(mapped) = (unsafe { map_phys_page(page_base) }) else {
        if GVA_TRANSLATE_VERBOSE {
            println!(
                "hv:gva: read_phys FAIL MmMapIoSpace null page_base={:#x} (off={:#x} in page)",
                page_base, off
            );
        }
        return Err(STATUS_UNSUCCESSFUL);
    };
    let v = unsafe { mapped.add(off).cast::<u64>().read_unaligned() };
    unsafe { unmap_phys(mapped) };
    if GVA_TRANSLATE_VERBOSE {
        println!(
            "hv:gva: read_phys ok pa={:#x} -> raw_pte={:#x} present={} large={}",
            pa,
            v,
            (v & PTE_PRESENT) != 0,
            (v & PTE_LARGE) != 0
        );
    }
    Ok(v)
}

/// 将 **GVA**（给定 `directory_table_base` / CR3）翻译为 **GPA 页基** + 页内偏移 + 页类型。
pub unsafe fn translate_gva_to_gpa(
    directory_table_base: u64,
    virtual_address: u64,
) -> HvTranslateVaOutput {
    if GVA_TRANSLATE_VERBOSE {
        println!(
            "hv:gva: translate_gva_to_gpa enter dtb(raw)={:#x} gva={:#x}",
            directory_table_base, virtual_address
        );
    }

    if virtual_address == 0 {
        println!("hv:gva: translate abort INVALID_VA (gva==0)");
        return HvTranslateVaOutput {
            struct_size: core::mem::size_of::<HvTranslateVaOutput>() as u32,
            status_code: HV_TRANSLATE_INVALID_VA,
            gpa_page: 0,
            offset_in_page: 0,
            page_kind: 0,
        };
    }

    if !hv_guest_memory_ops_ready() {
        println!("hv:gva: translate abort HV_TRANSLATE_HV_INACTIVE (guest_memory_ops not ready)");
        return HvTranslateVaOutput {
            struct_size: core::mem::size_of::<HvTranslateVaOutput>() as u32,
            status_code: HV_TRANSLATE_HV_INACTIVE,
            gpa_page: 0,
            offset_in_page: 0,
            page_kind: 0,
        };
    }

    let cr3 = directory_table_base & CR3_PAGE_MASK;
    if cr3 == 0 {
        println!(
            "hv:gva: translate abort INVALID_CR3 (dtb & mask == 0) dtb(raw)={:#x}",
            directory_table_base
        );
        return HvTranslateVaOutput {
            struct_size: core::mem::size_of::<HvTranslateVaOutput>() as u32,
            status_code: HV_TRANSLATE_INVALID_CR3,
            gpa_page: 0,
            offset_in_page: 0,
            page_kind: 0,
        };
    }

    if GVA_TRANSLATE_VERBOSE {
        println!("hv:gva: using cr3(phys pml4)={:#x} (dtb low bits stripped)", cr3);
    }

    let walk = unsafe { walk_page_tables(cr3, virtual_address) };

    let walk = match walk {
        Ok(v) => v,
        Err(e) => {
            println!(
                "hv:gva: translate walk FAILED NTSTATUS={:#x} -> HV_TRANSLATE_WALK_FAILED",
                e as u32
            );
            return HvTranslateVaOutput {
                struct_size: core::mem::size_of::<HvTranslateVaOutput>() as u32,
                status_code: HV_TRANSLATE_WALK_FAILED,
                gpa_page: 0,
                offset_in_page: 0,
                page_kind: 0,
            };
        }
    };

    println!(
        "hv:gva: translate OK gva={:#x} -> gpa_page={:#x} offset_in_page={} page_kind={} (0=4K 1=2M 2=1G)",
        virtual_address, walk.gpa_page, walk.offset_in_page, walk.page_kind
    );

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

unsafe fn walk_page_tables(cr3: u64, va: u64) -> Result<WalkResult, NTSTATUS> {
    let pml4_i = ((va >> 39) & 0x1FF) as usize;
    let pdpt_i = ((va >> 30) & 0x1FF) as usize;
    let pd_i = ((va >> 21) & 0x1FF) as usize;
    let pt_i = ((va >> 12) & 0x1FF) as usize;

    if GVA_TRANSLATE_VERBOSE {
        println!(
            "hv:gva: walk indices pml4[{}] pdpt[{}] pd[{}] pt[{}]",
            pml4_i, pdpt_i, pd_i, pt_i
        );
    }

    let pml4_pa = cr3 + (pml4_i as u64 * 8);
    let pml4e = unsafe { read_phys_u64_at(pml4_pa) }?;
    if (pml4e & PTE_PRESENT) == 0 {
        println!(
            "hv:gva: walk fail PML4E not present idx={} @pa={:#x} raw={:#x}",
            pml4_i, pml4_pa, pml4e
        );
        return Err(STATUS_INVALID_PARAMETER);
    }
    let pdpt_pa = pml4e & CR3_PAGE_MASK;
    if GVA_TRANSLATE_VERBOSE {
        println!(
            "hv:gva: PML4 -> pdpt_pa={:#x} (from PML4E[{pml4_i}]={:#x})",
            pdpt_pa, pml4e
        );
    }

    let pdpte_pa = pdpt_pa + (pdpt_i as u64 * 8);
    let pdpte = unsafe { read_phys_u64_at(pdpte_pa) }?;
    if (pdpte & PTE_PRESENT) == 0 {
        println!(
            "hv:gva: walk fail PDPTE not present idx={} @pa={:#x} raw={:#x}",
            pdpt_i, pdpte_pa, pdpte
        );
        return Err(STATUS_INVALID_PARAMETER);
    }
    if (pdpte & PTE_LARGE) != 0 {
        let page_base = pdpte & 0x000F_FFFF_C000_0000u64;
        let offset = (va & 0x3FFF_FFFF) as u32;
        println!(
            "hv:gva: walk 1G page gpa_base={:#x} offset_in_region={:#x}",
            page_base, offset
        );
        return Ok(WalkResult {
            gpa_page: page_base,
            offset_in_page: offset,
            page_kind: HV_PAGE_KIND_1G,
        });
    }
    let pd_pa = pdpte & CR3_PAGE_MASK;
    if GVA_TRANSLATE_VERBOSE {
        println!(
            "hv:gva: PDPT -> pd_pa={:#x} (from PDPTE[{pdpt_i}]={:#x})",
            pd_pa, pdpte
        );
    }

    let pde_pa = pd_pa + (pd_i as u64 * 8);
    let pde = unsafe { read_phys_u64_at(pde_pa) }?;
    if (pde & PTE_PRESENT) == 0 {
        println!(
            "hv:gva: walk fail PDE not present idx={} @pa={:#x} raw={:#x}",
            pd_i, pde_pa, pde
        );
        return Err(STATUS_INVALID_PARAMETER);
    }
    if (pde & PTE_LARGE) != 0 {
        let page_base = pde & 0x000F_FFFF_FFE0_0000u64;
        let offset = (va & 0x1F_FFFF) as u32;
        println!(
            "hv:gva: walk 2M page gpa_base={:#x} offset_in_region={:#x}",
            page_base, offset
        );
        return Ok(WalkResult {
            gpa_page: page_base,
            offset_in_page: offset,
            page_kind: HV_PAGE_KIND_2M,
        });
    }
    let pt_pa = pde & CR3_PAGE_MASK;
    if GVA_TRANSLATE_VERBOSE {
        println!("hv:gva: PD -> pt_pa={:#x} (from PDE[{pd_i}]={:#x})", pt_pa, pde);
    }

    let pte_pa = pt_pa + (pt_i as u64 * 8);
    let pte = unsafe { read_phys_u64_at(pte_pa) }?;
    if (pte & PTE_PRESENT) == 0 {
        println!(
            "hv:gva: walk fail PTE not present idx={} @pa={:#x} raw={:#x}",
            pt_i, pte_pa, pte
        );
        return Err(STATUS_INVALID_PARAMETER);
    }
    let pfn = (pte & CR3_PAGE_MASK) >> 12;
    let gpa_page = pfn << 12;
    let offset_in_page = (va & (PAGE_SIZE - 1)) as u32;
    if GVA_TRANSLATE_VERBOSE {
        println!(
            "hv:gva: walk 4K pte_pfn={:#x} gpa_page={:#x} offset_in_page={:#x}",
            pfn, gpa_page, offset_in_page
        );
    }
    Ok(WalkResult {
        gpa_page,
        offset_in_page,
        page_kind: HV_PAGE_KIND_4K,
    })
}
