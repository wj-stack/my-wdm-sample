//! PID → `EPROCESS.DirectoryTableBase`（供用户态取得 `dtb` 再调用 `translate-va` 等）。
//!
//! **脆弱**：`EPROCESS_DIRECTORY_TABLE_BASE_OFFSET` 随 Windows 构建变化；仅适用于本仓库验证内核版本。
//! 启用 KPTI 时，**用户态 VA** 的页表根有时需用 **`UserDirectoryTableBase`**（另一偏移）；若 `HV_TRANSLATE_WALK_FAILED` 而 WinDbg `!vtop` 正常，需核对是否取错基址。

use shared_contract::{
    HV_QUERY_DTB_INVALID_PROCESS, HV_QUERY_DTB_OK, HvQueryProcessDtbOutput,
};
use wdk_sys::{
    HANDLE, PEPROCESS,
    ntddk::{ObfDereferenceObject, PsLookupProcessByProcessId},
};

const EPROCESS_DIRECTORY_TABLE_BASE_OFFSET: usize = 0x28;

/// # Safety
/// 须在允许 `PsLookupProcessByProcessId` 的 IRQL（通常为 `PASSIVE_LEVEL`）调用。
pub unsafe fn query_process_directory_table_base(process_id: u64) -> HvQueryProcessDtbOutput {
    let mut process: PEPROCESS = core::ptr::null_mut();
    let st = unsafe { PsLookupProcessByProcessId(process_id as HANDLE, &raw mut process) };
    if !wdk::nt_success(st) || process.is_null() {
        return HvQueryProcessDtbOutput {
            struct_size: core::mem::size_of::<HvQueryProcessDtbOutput>() as u32,
            status_code: HV_QUERY_DTB_INVALID_PROCESS,
            directory_table_base: 0,
            reserved: 0,
        };
    }

    let eproc = process.cast::<u8>();
    let dtb = unsafe {
        eproc
            .add(EPROCESS_DIRECTORY_TABLE_BASE_OFFSET)
            .cast::<u64>()
            .read_unaligned()
    };
    unsafe {
        ObfDereferenceObject(process.cast());
    }

    HvQueryProcessDtbOutput {
        struct_size: core::mem::size_of::<HvQueryProcessDtbOutput>() as u32,
        status_code: HV_QUERY_DTB_OK,
        directory_table_base: dtb,
        reserved: 0,
    }
}
