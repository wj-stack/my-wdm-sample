//! Minimal WDM driver template: device object, symbolic link, ping/echo IOCTLs only.
//! Pairing constants come from `shared-contract`; device strings MUST stay aligned with
//! `shared_contract::DEVICE_BASENAME` / `USER_DEVICE_PATH` (see project `README.md`).

#![no_std]
extern crate alloc;

mod hv;

#[cfg(not(test))]
extern crate wdk_panic;

use core::mem::size_of;

use wdk::println;
#[cfg(not(test))]
use wdk_alloc::WdkAllocator;
use wdk_sys::{
    CCHAR, DEVICE_OBJECT, DRIVER_OBJECT, IO_NO_INCREMENT, IRP, NTSTATUS, PCUNICODE_STRING,
    STATUS_BUFFER_TOO_SMALL, STATUS_INVALID_DEVICE_REQUEST, STATUS_INVALID_PARAMETER,
    STATUS_SUCCESS, STATUS_UNSUCCESSFUL, UNICODE_STRING,
};

#[cfg(not(test))]
#[global_allocator]
static GLOBAL_ALLOCATOR: WdkAllocator = WdkAllocator;

use shared_contract::{
    AccessEventRecord, ECHO_MAX_LEN, HvArmPageInput, HvCapabilities, HvDisarmPageInput,
    HvInvokeHypercallInput, HvInvokeHypercallOutput, HvProcessMemoryIoctlInput,
    HvProcessMemoryIoctlOutput, HvQueryProcessDtbInput, HvQueryProcessDtbOutput,
    HvSetWhitelistInput, HvStartInput, HvStartOutput, HvStopOutput, HvTraceHeader,
    HvTranslateVaInput, HvTranslateVaOutput, IOCTL_ECHO, IOCTL_HV_ARM_PAGE,
    IOCTL_HV_DISARM_PAGE, IOCTL_HV_GET_TRACE, IOCTL_HV_INVOKE_HYPERCALL, IOCTL_HV_QUERY_CAPS,
    IOCTL_HV_QUERY_PROCESS_DTB, IOCTL_HV_READ_PROCESS_MEMORY, IOCTL_HV_SET_WHITELIST,
    IOCTL_HV_START, IOCTL_HV_STOP, IOCTL_HV_TRANSLATE_VA, IOCTL_HV_WRITE_PROCESS_MEMORY,
    HV_MAX_PROCESS_MEMORY_BYTES, HV_PROCESS_MEM_FLAG_READ, HV_PROCESS_MEM_FLAG_WRITE,
    HV_QUERY_DTB_OK, IOCTL_PING, PING_RESPONSE_U32,
};

const IRP_MJ_CREATE_INDEX: usize = 0x00;
const IRP_MJ_CLOSE_INDEX: usize = 0x02;
const IRP_MJ_DEVICE_CONTROL_INDEX: usize = 0x0e;

const FILE_DEVICE_UNKNOWN: u32 = 0x0000_0022;
const FILE_DEVICE_SECURE_OPEN: u32 = 0x0000_0100;
const DO_BUFFERED_IO: u32 = 0x0000_0004;

/// Must match `shared_contract::DEVICE_BASENAME` (`\Device\{basename}`).
const DEVICE_NAME: &str = "\\Device\\MyWdmSampleTpl";
/// Must match user-mode `\\.\{basename}`.
const SYMLINK_NAME: &str = "\\DosDevices\\MyWdmSampleTpl";

fn encode_utf16z(input: &str, out: &mut [u16]) -> Option<usize> {
    let mut idx = 0;
    for code_unit in input.encode_utf16() {
        if idx + 1 >= out.len() {
            return None;
        }
        out[idx] = code_unit;
        idx += 1;
    }
    out[idx] = 0;
    Some(idx + 1)
}

fn to_unicode_string(buffer: &mut [u16], used_with_nul: usize) -> UNICODE_STRING {
    UNICODE_STRING {
        Length: ((used_with_nul - 1) * core::mem::size_of::<u16>()) as u16,
        MaximumLength: (used_with_nul * core::mem::size_of::<u16>()) as u16,
        Buffer: buffer.as_mut_ptr(),
    }
}

unsafe fn complete_request(irp: *mut IRP, status: NTSTATUS, info: usize) -> NTSTATUS {
    unsafe {
        (*irp).IoStatus.__bindgen_anon_1.Status = status;
        (*irp).IoStatus.Information = info as u64;
        wdk_sys::ntddk::IofCompleteRequest(irp, IO_NO_INCREMENT as CCHAR);
    }
    status
}

unsafe extern "C" fn dispatch_create_close(
    _device_object: *mut DEVICE_OBJECT,
    irp: *mut IRP,
) -> NTSTATUS {
    unsafe { complete_request(irp, STATUS_SUCCESS, 0) }
}

unsafe extern "C" fn dispatch_device_control(
    _device_object: *mut DEVICE_OBJECT,
    irp: *mut IRP,
) -> NTSTATUS {
    let stack_location = unsafe {
        (*irp)
            .Tail
            .Overlay
            .__bindgen_anon_2
            .__bindgen_anon_1
            .CurrentStackLocation
    };
    if stack_location.is_null() {
        return unsafe { complete_request(irp, STATUS_UNSUCCESSFUL, 0) };
    }

    let device_io_control = unsafe { (*stack_location).Parameters.DeviceIoControl };
    let ioctl_code = device_io_control.IoControlCode;
    let input_len = device_io_control.InputBufferLength as usize;
    let output_len = device_io_control.OutputBufferLength as usize;
    let system_buffer = unsafe { (*irp).AssociatedIrp.SystemBuffer.cast::<u8>() };

    // FR-001：001 既有 IOCTL 码与语义保持不变；002 增量为 `IOCTL_HV_TRANSLATE_VA` 等（见 `shared-contract`）。
    match ioctl_code {
        IOCTL_PING => {
            if output_len < size_of::<u32>() {
                return unsafe { complete_request(irp, STATUS_BUFFER_TOO_SMALL, 0) };
            }
            if system_buffer.is_null() {
                return unsafe { complete_request(irp, STATUS_UNSUCCESSFUL, 0) };
            }
            unsafe {
                system_buffer
                    .cast::<u32>()
                    .write_unaligned(PING_RESPONSE_U32);
            }
            unsafe { complete_request(irp, STATUS_SUCCESS, size_of::<u32>()) }
        }
        IOCTL_ECHO => {
            if input_len == 0 || input_len > ECHO_MAX_LEN {
                return unsafe { complete_request(irp, STATUS_INVALID_PARAMETER, 0) };
            }
            if output_len < input_len {
                return unsafe { complete_request(irp, STATUS_BUFFER_TOO_SMALL, 0) };
            }
            if system_buffer.is_null() {
                return unsafe { complete_request(irp, STATUS_UNSUCCESSFUL, 0) };
            }
            // METHOD_BUFFERED: I/O manager already placed input in `SystemBuffer`; echo is identity.
            unsafe { complete_request(irp, STATUS_SUCCESS, input_len) }
        }
        IOCTL_HV_QUERY_CAPS => {
            if output_len < size_of::<HvCapabilities>() {
                return unsafe { complete_request(irp, STATUS_BUFFER_TOO_SMALL, 0) };
            }
            if system_buffer.is_null() {
                return unsafe { complete_request(irp, STATUS_INVALID_PARAMETER, 0) };
            }
            let mut caps = HvCapabilities {
                struct_size: 0,
                feature_bits: 0,
                failure_reason: 0,
                processor_count: 0,
                reserved: 0,
            };
            crate::hv::caps::fill_capabilities(&mut caps);
            unsafe {
                system_buffer.cast::<HvCapabilities>().write_unaligned(caps);
            }
            unsafe { complete_request(irp, STATUS_SUCCESS, size_of::<HvCapabilities>()) }
        }
        IOCTL_HV_START => {
            if input_len < size_of::<HvStartInput>() {
                return unsafe { complete_request(irp, STATUS_INVALID_PARAMETER, 0) };
            }
            if output_len < size_of::<HvStartOutput>() {
                return unsafe { complete_request(irp, STATUS_BUFFER_TOO_SMALL, 0) };
            }
            if system_buffer.is_null() {
                return unsafe { complete_request(irp, STATUS_INVALID_PARAMETER, 0) };
            }
            let inp = unsafe { system_buffer.cast::<HvStartInput>().read_unaligned() };
            println!(
                "hv: IOCTL_HV_START struct_size={} flags={:#x}",
                inp.struct_size, inp.flags
            );
            let st = unsafe { crate::hv::state::try_start(inp.flags) };
            println!("hv: IOCTL_HV_START complete NTSTATUS={:#x}", st as u32);
            let out = HvStartOutput {
                struct_size: size_of::<HvStartOutput>() as u32,
                status_code: st as u32,
                processors_initialized: crate::hv::globals_processor_count(),
                reserved: 0,
            };
            unsafe {
                system_buffer.cast::<HvStartOutput>().write_unaligned(out);
            }
            unsafe { complete_request(irp, st, size_of::<HvStartOutput>()) }
        }
        IOCTL_HV_STOP => {
            if output_len < size_of::<HvStopOutput>() {
                return unsafe { complete_request(irp, STATUS_BUFFER_TOO_SMALL, 0) };
            }
            if system_buffer.is_null() {
                return unsafe { complete_request(irp, STATUS_INVALID_PARAMETER, 0) };
            }
            println!("hv: IOCTL_HV_STOP");
            let st = unsafe { crate::hv::state::try_stop() };
            println!("hv: IOCTL_HV_STOP complete NTSTATUS={:#x}", st as u32);
            let out = HvStopOutput {
                struct_size: size_of::<HvStopOutput>() as u32,
                status_code: st as u32,
            };
            unsafe {
                system_buffer.cast::<HvStopOutput>().write_unaligned(out);
            }
            unsafe { complete_request(irp, st, size_of::<HvStopOutput>()) }
        }
        IOCTL_HV_ARM_PAGE => {
            if input_len < size_of::<HvArmPageInput>() {
                return unsafe { complete_request(irp, STATUS_INVALID_PARAMETER, 0) };
            }
            if system_buffer.is_null() {
                return unsafe { complete_request(irp, STATUS_INVALID_PARAMETER, 0) };
            }
            let inp = unsafe { system_buffer.cast::<HvArmPageInput>().read_unaligned() };
            let g = crate::hv::state::globals();
            let st = unsafe { crate::hv::monitored::arm_page(g, &inp) };
            unsafe { complete_request(irp, st, 0) }
        }
        IOCTL_HV_DISARM_PAGE => {
            if input_len < size_of::<HvDisarmPageInput>() {
                return unsafe { complete_request(irp, STATUS_INVALID_PARAMETER, 0) };
            }
            if system_buffer.is_null() {
                return unsafe { complete_request(irp, STATUS_INVALID_PARAMETER, 0) };
            }
            let inp = unsafe { system_buffer.cast::<HvDisarmPageInput>().read_unaligned() };
            let g = crate::hv::state::globals();
            let st = unsafe { crate::hv::monitored::disarm_page(g, inp.host_pfn) };
            unsafe { complete_request(irp, st, 0) }
        }
        IOCTL_HV_GET_TRACE => {
            let header_sz = size_of::<HvTraceHeader>();
            let rec_sz = size_of::<AccessEventRecord>();
            let max_recs = if output_len > header_sz {
                (output_len - header_sz) / rec_sz
            } else {
                0
            };
            if output_len < header_sz || system_buffer.is_null() {
                return unsafe { complete_request(irp, STATUS_BUFFER_TOO_SMALL, 0) };
            }
            let mut scratch = [AccessEventRecord {
                exit_reason: 0,
                exit_qualification: 0,
                guest_physical_pfn: 0,
                timestamp: 0,
            }; 64];
            let take = max_recs.min(64);
            let (n, dropped) =
                unsafe { crate::hv::trace::trace_global().copy_out(&mut scratch[..take]) };
            let hdr = HvTraceHeader {
                struct_size: header_sz as u32,
                record_count: n as u32,
                dropped,
            };
            unsafe {
                system_buffer.cast::<HvTraceHeader>().write_unaligned(hdr);
                if n > 0 {
                    core::ptr::copy_nonoverlapping(
                        scratch.as_ptr(),
                        system_buffer.add(header_sz).cast::<AccessEventRecord>(),
                        n,
                    );
                }
            }
            unsafe { complete_request(irp, STATUS_SUCCESS, header_sz + n * rec_sz) }
        }
        IOCTL_HV_SET_WHITELIST => {
            if input_len < size_of::<HvSetWhitelistInput>() {
                return unsafe { complete_request(irp, STATUS_INVALID_PARAMETER, 0) };
            }
            if system_buffer.is_null() {
                return unsafe { complete_request(irp, STATUS_INVALID_PARAMETER, 0) };
            }
            let inp = unsafe { system_buffer.cast::<HvSetWhitelistInput>().read_unaligned() };
            let n = inp.range_count.min(16) as usize;
            unsafe {
                crate::hv::whitelist::whitelist_global().replace(&inp.ranges, n);
            }
            unsafe { complete_request(irp, STATUS_SUCCESS, 0) }
        }
        IOCTL_HV_QUERY_PROCESS_DTB => {
            if input_len < size_of::<HvQueryProcessDtbInput>() {
                return unsafe { complete_request(irp, STATUS_INVALID_PARAMETER, 0) };
            }
            if output_len < size_of::<HvQueryProcessDtbOutput>() {
                return unsafe { complete_request(irp, STATUS_BUFFER_TOO_SMALL, 0) };
            }
            if system_buffer.is_null() {
                return unsafe { complete_request(irp, STATUS_INVALID_PARAMETER, 0) };
            }
            let inp = unsafe { system_buffer.cast::<HvQueryProcessDtbInput>().read_unaligned() };
            if inp.struct_size < size_of::<HvQueryProcessDtbInput>() as u32 {
                return unsafe { complete_request(irp, STATUS_INVALID_PARAMETER, 0) };
            }
            let out = unsafe {
                crate::hv::process_dtb::query_process_directory_table_base(inp.process_id)
            };
            unsafe {
                system_buffer
                    .cast::<HvQueryProcessDtbOutput>()
                    .write_unaligned(out);
            }
            let st = if out.status_code == HV_QUERY_DTB_OK {
                STATUS_SUCCESS
            } else {
                STATUS_UNSUCCESSFUL
            };
            unsafe { complete_request(irp, st, size_of::<HvQueryProcessDtbOutput>()) }
        }
        IOCTL_HV_TRANSLATE_VA => {
            if input_len < size_of::<HvTranslateVaInput>() {
                return unsafe { complete_request(irp, STATUS_INVALID_PARAMETER, 0) };
            }
            if output_len < size_of::<HvTranslateVaOutput>() {
                return unsafe { complete_request(irp, STATUS_BUFFER_TOO_SMALL, 0) };
            }
            if system_buffer.is_null() {
                return unsafe { complete_request(irp, STATUS_INVALID_PARAMETER, 0) };
            }
            let inp = unsafe { system_buffer.cast::<HvTranslateVaInput>().read_unaligned() };
            if inp.struct_size < size_of::<HvTranslateVaInput>() as u32 {
                return unsafe { complete_request(irp, STATUS_INVALID_PARAMETER, 0) };
            }
            let out = unsafe {
                crate::hv::va_to_gpa::translate_gva_to_gpa(
                    inp.directory_table_base,
                    inp.virtual_address,
                )
            };
            unsafe {
                system_buffer.cast::<HvTranslateVaOutput>().write_unaligned(out);
            }
            unsafe { complete_request(irp, STATUS_SUCCESS, size_of::<HvTranslateVaOutput>()) }
        }
        IOCTL_HV_READ_PROCESS_MEMORY => {
            if input_len < size_of::<HvProcessMemoryIoctlInput>() {
                return unsafe { complete_request(irp, STATUS_INVALID_PARAMETER, 0) };
            }
            if output_len < size_of::<HvProcessMemoryIoctlOutput>() {
                return unsafe { complete_request(irp, STATUS_BUFFER_TOO_SMALL, 0) };
            }
            if system_buffer.is_null() {
                return unsafe { complete_request(irp, STATUS_INVALID_PARAMETER, 0) };
            }
            let inp = unsafe {
                system_buffer
                    .cast::<HvProcessMemoryIoctlInput>()
                    .read_unaligned()
            };
            if inp.struct_size < size_of::<HvProcessMemoryIoctlInput>() as u32 {
                return unsafe { complete_request(irp, STATUS_INVALID_PARAMETER, 0) };
            }
            if (inp.flags & HV_PROCESS_MEM_FLAG_READ) == 0 || (inp.flags & HV_PROCESS_MEM_FLAG_WRITE) != 0
            {
                return unsafe { complete_request(irp, STATUS_INVALID_PARAMETER, 0) };
            }
            if inp.length == 0 || inp.length > HV_MAX_PROCESS_MEMORY_BYTES as u64 {
                return unsafe { complete_request(irp, STATUS_INVALID_PARAMETER, 0) };
            }
            if output_len < size_of::<HvProcessMemoryIoctlOutput>() + inp.length as usize {
                return unsafe { complete_request(irp, STATUS_BUFFER_TOO_SMALL, 0) };
            }
            let header_sz = size_of::<HvProcessMemoryIoctlOutput>();
            let out_slice = unsafe {
                core::slice::from_raw_parts_mut(
                    system_buffer.add(header_sz),
                    inp.length as usize,
                )
            };
            let out = unsafe { crate::hv::stealth_session::read_process_memory_into(&inp, out_slice) };
            unsafe {
                system_buffer
                    .cast::<HvProcessMemoryIoctlOutput>()
                    .write_unaligned(out);
            }
            // 业务错误放在 `HvProcessMemoryIoctlOutput.status_code`，IRP 仍成功以便用户态读缓冲。
            unsafe {
                complete_request(
                    irp,
                    STATUS_SUCCESS,
                    header_sz + out.bytes_completed as usize,
                )
            }
        }
        IOCTL_HV_WRITE_PROCESS_MEMORY => {
            if input_len < size_of::<HvProcessMemoryIoctlInput>() {
                return unsafe { complete_request(irp, STATUS_INVALID_PARAMETER, 0) };
            }
            if output_len < size_of::<HvProcessMemoryIoctlOutput>() {
                return unsafe { complete_request(irp, STATUS_BUFFER_TOO_SMALL, 0) };
            }
            if system_buffer.is_null() {
                return unsafe { complete_request(irp, STATUS_INVALID_PARAMETER, 0) };
            }
            let inp = unsafe {
                system_buffer
                    .cast::<HvProcessMemoryIoctlInput>()
                    .read_unaligned()
            };
            if inp.struct_size < size_of::<HvProcessMemoryIoctlInput>() as u32 {
                return unsafe { complete_request(irp, STATUS_INVALID_PARAMETER, 0) };
            }
            if (inp.flags & HV_PROCESS_MEM_FLAG_WRITE) == 0 {
                return unsafe { complete_request(irp, STATUS_INVALID_PARAMETER, 0) };
            }
            if input_len < size_of::<HvProcessMemoryIoctlInput>() + inp.length as usize {
                return unsafe { complete_request(irp, STATUS_INVALID_PARAMETER, 0) };
            }
            let header_sz = size_of::<HvProcessMemoryIoctlInput>();
            let in_slice = unsafe {
                core::slice::from_raw_parts(
                    system_buffer.add(header_sz),
                    inp.length as usize,
                )
            };
            let out = unsafe { crate::hv::stealth_session::write_process_memory_from(&inp, in_slice) };
            unsafe {
                system_buffer
                    .cast::<HvProcessMemoryIoctlOutput>()
                    .write_unaligned(out);
            }
            unsafe {
                complete_request(
                    irp,
                    STATUS_SUCCESS,
                    size_of::<HvProcessMemoryIoctlOutput>(),
                )
            }
        }
        IOCTL_HV_INVOKE_HYPERCALL => {
            if input_len < size_of::<HvInvokeHypercallInput>() {
                return unsafe { complete_request(irp, STATUS_INVALID_PARAMETER, 0) };
            }
            if output_len < size_of::<HvInvokeHypercallOutput>() {
                return unsafe { complete_request(irp, STATUS_BUFFER_TOO_SMALL, 0) };
            }
            if system_buffer.is_null() {
                return unsafe { complete_request(irp, STATUS_INVALID_PARAMETER, 0) };
            }
            let inp = unsafe {
                system_buffer
                    .cast::<HvInvokeHypercallInput>()
                    .read_unaligned()
            };
            let (st, bytes) = crate::hv::hypercall::handle_invoke_proxy(&inp);
            let out = HvInvokeHypercallOutput {
                struct_size: size_of::<HvInvokeHypercallOutput>() as u32,
                status_code: st as u32,
                bytes_processed: bytes,
            };
            unsafe {
                system_buffer
                    .cast::<HvInvokeHypercallOutput>()
                    .write_unaligned(out);
            }
            unsafe { complete_request(irp, st, size_of::<HvInvokeHypercallOutput>()) }
        }
        _ => unsafe { complete_request(irp, STATUS_INVALID_DEVICE_REQUEST, 0) },
    }
}

extern "C" fn driver_unload(driver: *mut DRIVER_OBJECT) {
    println!("hv: DriverUnload -> state::shutdown()");
    crate::hv::state::shutdown();

    let mut symlink_buf = [0u16; 96];
    let symlink_used = match encode_utf16z(SYMLINK_NAME, &mut symlink_buf) {
        Some(v) => v,
        None => return,
    };
    let mut symlink = to_unicode_string(&mut symlink_buf, symlink_used);

    unsafe {
        let _ = wdk_sys::ntddk::IoDeleteSymbolicLink(&raw mut symlink);
    }

    unsafe {
        if !(*driver).DeviceObject.is_null() {
            wdk_sys::ntddk::IoDeleteDevice((*driver).DeviceObject);
        }
    }
    println!("{} unloaded", "my-wdm-sample-driver");
}

// SAFETY: Exported kernel entry point.
#[unsafe(export_name = "DriverEntry")]
pub unsafe extern "system" fn driver_entry(
    driver: &mut DRIVER_OBJECT,
    _registry_path: PCUNICODE_STRING,
) -> NTSTATUS {
    driver.DriverUnload = Some(driver_unload);
    driver.MajorFunction[IRP_MJ_CREATE_INDEX] = Some(dispatch_create_close);
    driver.MajorFunction[IRP_MJ_CLOSE_INDEX] = Some(dispatch_create_close);
    driver.MajorFunction[IRP_MJ_DEVICE_CONTROL_INDEX] = Some(dispatch_device_control);

    let mut device_name_buf = [0u16; 96];
    let device_used = match encode_utf16z(DEVICE_NAME, &mut device_name_buf) {
        Some(v) => v,
        None => return STATUS_UNSUCCESSFUL,
    };
    let mut device_name = to_unicode_string(&mut device_name_buf, device_used);

    let mut device_object: *mut DEVICE_OBJECT = core::ptr::null_mut();
    let status = unsafe {
        wdk_sys::ntddk::IoCreateDevice(
            driver,
            0,
            &raw mut device_name,
            FILE_DEVICE_UNKNOWN,
            FILE_DEVICE_SECURE_OPEN,
            0,
            &raw mut device_object,
        )
    };
    if !wdk::nt_success(status) {
        return status;
    }

    unsafe {
        (*device_object).Flags |= DO_BUFFERED_IO;
    }

    let mut symlink_buf = [0u16; 96];
    let symlink_used = match encode_utf16z(SYMLINK_NAME, &mut symlink_buf) {
        Some(v) => v,
        None => {
            unsafe {
                wdk_sys::ntddk::IoDeleteDevice(device_object);
            }
            return STATUS_UNSUCCESSFUL;
        }
    };
    let mut symlink_name = to_unicode_string(&mut symlink_buf, symlink_used);

    let status = unsafe {
        wdk_sys::ntddk::IoCreateSymbolicLink(&raw mut symlink_name, &raw mut device_name)
    };
    if !wdk::nt_success(status) {
        unsafe {
            wdk_sys::ntddk::IoDeleteDevice(device_object);
        }
        return status;
    }

    println!(
        "{} loaded ({} -> {})",
        "my-wdm-sample-driver", DEVICE_NAME, SYMLINK_NAME
    );
    crate::hv::state::init();
    STATUS_SUCCESS
}
