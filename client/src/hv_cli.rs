//! `hv` 子命令：hypervisor IOCTL 探针（与 `shared-contract` 对齐）。

use std::ffi::c_void;

use anyhow::Context;
use shared_contract::{
    AccessEventRecord, HV_MAX_PROCESS_MEMORY_BYTES, HV_MAX_WHITELIST_RANGES, HV_PROCESS_MEM_FLAG_READ,
    HV_PROCESS_MEM_FLAG_WRITE, HvArmPageInput, HvCapabilities, HvDisarmPageInput,
    HvInvokeHypercallInput, HvInvokeHypercallOutput, HvProcessMemoryIoctlInput,
    HvProcessMemoryIoctlOutput, HvSetWhitelistInput, HvStartInput, HvStartOutput, HvStopOutput,
    HvTraceHeader, HvTranslateVaInput, HvTranslateVaOutput, HvWhitelistRange, IOCTL_HV_ARM_PAGE,
    IOCTL_HV_DISARM_PAGE, IOCTL_HV_GET_TRACE, IOCTL_HV_INVOKE_HYPERCALL, IOCTL_HV_QUERY_CAPS,
    IOCTL_HV_READ_PROCESS_MEMORY, IOCTL_HV_SET_WHITELIST, IOCTL_HV_START, IOCTL_HV_STOP,
    IOCTL_HV_TRANSLATE_VA, IOCTL_HV_WRITE_PROCESS_MEMORY,
};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::IO::DeviceIoControl;

#[derive(clap::Subcommand)]
pub enum HvCommands {
    /// IOCTL_HV_QUERY_CAPS
    Caps,
    /// IOCTL_HV_START
    Start,
    /// IOCTL_HV_STOP
    Stop,
    /// IOCTL_HV_ARM_PAGE（恒等窗口 host_pfn < 512）
    ArmPage {
        #[arg(long)]
        host_pfn: u64,
        #[arg(long, default_value = "0")]
        guest_pfn: u64,
        #[arg(long, default_value = "7")]
        trap_mask: u32,
        #[arg(long, default_value = "0")]
        use_shadow: u32,
    },
    /// IOCTL_HV_DISARM_PAGE
    Disarm {
        #[arg(long)]
        host_pfn: u64,
    },
    /// IOCTL_HV_GET_TRACE
    Trace,
    /// IOCTL_HV_SET_WHITELIST（base/len 对，逗号分隔，最多 16 段）
    Whitelist {
        #[arg(long, value_delimiter = ',')]
        ranges: Vec<u64>,
    },
    /// IOCTL_HV_INVOKE_HYPERCALL（教学代理）
    HypercallProxy {
        #[arg(long, default_value = "1")]
        opcode: u32,
        #[arg(long, default_value = "0")]
        gpa: u64,
        #[arg(long, default_value = "4096")]
        length: u64,
        #[arg(long, default_value = "0")]
        cookie: u64,
    },
    /// IOCTL_HV_TRANSLATE_VA（002：PID + 用户 VA → GPA）
    TranslateVa {
        #[arg(long)]
        pid: u64,
        #[arg(long)]
        va: u64,
    },
    /// IOCTL_HV_READ_PROCESS_MEMORY（002：当前为占位，返回 `STATUS_NOT_IMPLEMENTED`）
    ReadProcessMemory {
        #[arg(long)]
        pid: u64,
        #[arg(long)]
        va: u64,
        #[arg(long, default_value = "64")]
        length: u64,
    },
    /// IOCTL_HV_WRITE_PROCESS_MEMORY（002：占位）
    WriteProcessMemory {
        #[arg(long)]
        pid: u64,
        #[arg(long)]
        va: u64,
        #[arg(long, default_value = "64")]
        length: u64,
    },
}

pub fn run_hv(h: &HANDLE, cmd: HvCommands) -> anyhow::Result<()> {
    match cmd {
        HvCommands::Caps => {
            let mut out = [0u8; std::mem::size_of::<HvCapabilities>()];
            let mut ret = 0u32;
            unsafe {
                DeviceIoControl(
                    *h,
                    IOCTL_HV_QUERY_CAPS,
                    None,
                    0,
                    Some(out.as_mut_ptr().cast::<c_void>()),
                    out.len() as u32,
                    Some(std::ptr::from_mut(&mut ret)),
                    None,
                )
                .context("IOCTL_HV_QUERY_CAPS")?;
            }
            let caps: HvCapabilities = unsafe { std::ptr::read_unaligned(out.as_ptr().cast()) };
            println!(
                "HvCapabilities: struct_size={} feature_bits={:#x} failure_reason={} processors={}",
                caps.struct_size, caps.feature_bits, caps.failure_reason, caps.processor_count
            );
        }
        HvCommands::Start => {
            let inp = HvStartInput {
                struct_size: std::mem::size_of::<HvStartInput>() as u32,
                flags: 0,
            };
            let mut buffer = vec![
                0u8;
                std::mem::size_of::<HvStartInput>()
                    .max(std::mem::size_of::<HvStartOutput>())
            ];
            let in_slice = unsafe {
                std::slice::from_raw_parts(
                    (&raw const inp).cast::<u8>(),
                    std::mem::size_of::<HvStartInput>(),
                )
            };
            buffer[..in_slice.len()].copy_from_slice(in_slice);
            let mut ret = 0u32;
            unsafe {
                DeviceIoControl(
                    *h,
                    IOCTL_HV_START,
                    Some(buffer.as_ptr().cast::<c_void>()),
                    std::mem::size_of::<HvStartInput>() as u32,
                    Some(buffer.as_mut_ptr().cast::<c_void>()),
                    std::mem::size_of::<HvStartOutput>() as u32,
                    Some(std::ptr::from_mut(&mut ret)),
                    None,
                )
                .context("IOCTL_HV_START")?;
            }
            let out: HvStartOutput = unsafe { std::ptr::read_unaligned(buffer.as_ptr().cast()) };
            println!(
                "HvStart: status_code={:#x} processors_initialized={}",
                out.status_code, out.processors_initialized
            );
        }
        HvCommands::Stop => {
            let mut buffer = [0u8; std::mem::size_of::<HvStopOutput>()];
            let mut ret = 0u32;
            unsafe {
                DeviceIoControl(
                    *h,
                    IOCTL_HV_STOP,
                    None,
                    0,
                    Some(buffer.as_mut_ptr().cast::<c_void>()),
                    buffer.len() as u32,
                    Some(std::ptr::from_mut(&mut ret)),
                    None,
                )
                .context("IOCTL_HV_STOP")?;
            }
            let out: HvStopOutput = unsafe { std::ptr::read_unaligned(buffer.as_ptr().cast()) };
            println!("HvStop: status_code={:#x}", out.status_code);
        }
        HvCommands::ArmPage {
            host_pfn,
            guest_pfn,
            trap_mask,
            use_shadow,
        } => {
            let inp = HvArmPageInput {
                struct_size: std::mem::size_of::<HvArmPageInput>() as u32,
                host_pfn,
                guest_pfn,
                trap_mask,
                use_shadow,
            };
            let mut buf = [0u8; std::mem::size_of::<HvArmPageInput>()];
            unsafe {
                std::ptr::copy_nonoverlapping(
                    (&raw const inp).cast::<u8>(),
                    buf.as_mut_ptr(),
                    buf.len(),
                );
            }
            let mut ret = 0u32;
            unsafe {
                DeviceIoControl(
                    *h,
                    IOCTL_HV_ARM_PAGE,
                    Some(buf.as_ptr().cast::<c_void>()),
                    buf.len() as u32,
                    None,
                    0,
                    Some(std::ptr::from_mut(&mut ret)),
                    None,
                )
                .context("IOCTL_HV_ARM_PAGE")?;
            }
            println!("arm-page ok");
        }
        HvCommands::Disarm { host_pfn } => {
            let inp = HvDisarmPageInput {
                struct_size: std::mem::size_of::<HvDisarmPageInput>() as u32,
                host_pfn,
            };
            let mut buf = [0u8; std::mem::size_of::<HvDisarmPageInput>()];
            unsafe {
                std::ptr::copy_nonoverlapping(
                    (&raw const inp).cast::<u8>(),
                    buf.as_mut_ptr(),
                    buf.len(),
                );
            }
            let mut ret = 0u32;
            unsafe {
                DeviceIoControl(
                    *h,
                    IOCTL_HV_DISARM_PAGE,
                    Some(buf.as_ptr().cast::<c_void>()),
                    buf.len() as u32,
                    None,
                    0,
                    Some(std::ptr::from_mut(&mut ret)),
                    None,
                )
                .context("IOCTL_HV_DISARM_PAGE")?;
            }
            println!("disarm ok");
        }
        HvCommands::Trace => {
            let mut buf = vec![
                0u8;
                std::mem::size_of::<HvTraceHeader>()
                    + 64 * std::mem::size_of::<AccessEventRecord>()
            ];
            let mut ret = 0u32;
            unsafe {
                DeviceIoControl(
                    *h,
                    IOCTL_HV_GET_TRACE,
                    None,
                    0,
                    Some(buf.as_mut_ptr().cast::<c_void>()),
                    buf.len() as u32,
                    Some(std::ptr::from_mut(&mut ret)),
                    None,
                )
                .context("IOCTL_HV_GET_TRACE")?;
            }
            let hdr: HvTraceHeader = unsafe { std::ptr::read_unaligned(buf.as_ptr().cast()) };
            println!(
                "trace: records={} dropped={}",
                hdr.record_count, hdr.dropped
            );
            let base = std::mem::size_of::<HvTraceHeader>();
            for i in 0..hdr.record_count.min(64) {
                let off = base + i as usize * std::mem::size_of::<AccessEventRecord>();
                let r: AccessEventRecord =
                    unsafe { std::ptr::read_unaligned(buf.as_ptr().add(off).cast()) };
                println!(
                    "  [{i}] reason={} qual={:#x} gpa_pfn={:#x} t={}",
                    r.exit_reason, r.exit_qualification, r.guest_physical_pfn, r.timestamp
                );
            }
        }
        HvCommands::Whitelist { ranges } => {
            if ranges.len() % 2 != 0 {
                anyhow::bail!("whitelist ranges need base,len pairs (even number of u64)");
            }
            let mut rs = [HvWhitelistRange {
                base_gpa: 0,
                length_bytes: 0,
            }; HV_MAX_WHITELIST_RANGES];
            let pairs = ranges.len() / 2;
            if pairs > HV_MAX_WHITELIST_RANGES {
                anyhow::bail!("at most {HV_MAX_WHITELIST_RANGES} ranges");
            }
            for i in 0..pairs {
                rs[i] = HvWhitelistRange {
                    base_gpa: ranges[i * 2],
                    length_bytes: ranges[i * 2 + 1],
                };
            }
            let inp = HvSetWhitelistInput {
                struct_size: std::mem::size_of::<HvSetWhitelistInput>() as u32,
                range_count: pairs as u32,
                ranges: rs,
            };
            let mut buf = vec![0u8; std::mem::size_of::<HvSetWhitelistInput>()];
            unsafe {
                std::ptr::copy_nonoverlapping(
                    (&raw const inp).cast::<u8>(),
                    buf.as_mut_ptr(),
                    buf.len(),
                );
            }
            let mut ret = 0u32;
            unsafe {
                DeviceIoControl(
                    *h,
                    IOCTL_HV_SET_WHITELIST,
                    Some(buf.as_ptr().cast::<c_void>()),
                    buf.len() as u32,
                    None,
                    0,
                    Some(std::ptr::from_mut(&mut ret)),
                    None,
                )
                .context("IOCTL_HV_SET_WHITELIST")?;
            }
            println!("whitelist set: {pairs} ranges");
        }
        HvCommands::HypercallProxy {
            opcode,
            gpa,
            length,
            cookie,
        } => {
            let inp = HvInvokeHypercallInput {
                struct_size: std::mem::size_of::<HvInvokeHypercallInput>() as u32,
                opcode,
                gpa,
                length,
                cookie,
            };
            let mut buffer = vec![
                0u8;
                std::mem::size_of::<HvInvokeHypercallInput>()
                    .max(std::mem::size_of::<HvInvokeHypercallOutput>())
            ];
            unsafe {
                std::ptr::copy_nonoverlapping(
                    (&raw const inp).cast::<u8>(),
                    buffer.as_mut_ptr(),
                    std::mem::size_of::<HvInvokeHypercallInput>(),
                );
            }
            let mut ret = 0u32;
            unsafe {
                DeviceIoControl(
                    *h,
                    IOCTL_HV_INVOKE_HYPERCALL,
                    Some(buffer.as_ptr().cast::<c_void>()),
                    std::mem::size_of::<HvInvokeHypercallInput>() as u32,
                    Some(buffer.as_mut_ptr().cast::<c_void>()),
                    std::mem::size_of::<HvInvokeHypercallOutput>() as u32,
                    Some(std::ptr::from_mut(&mut ret)),
                    None,
                )
                .context("IOCTL_HV_INVOKE_HYPERCALL")?;
            }
            let out: HvInvokeHypercallOutput =
                unsafe { std::ptr::read_unaligned(buffer.as_ptr().cast()) };
            println!(
                "hypercall: status={:#x} bytes={}",
                out.status_code, out.bytes_processed
            );
        }
        HvCommands::TranslateVa { pid, va } => {
            let inp = HvTranslateVaInput {
                struct_size: std::mem::size_of::<HvTranslateVaInput>() as u32,
                flags: 0,
                process_id: pid,
                virtual_address: va,
            };
            let mut buffer = vec![
                0u8;
                std::mem::size_of::<HvTranslateVaInput>()
                    .max(std::mem::size_of::<HvTranslateVaOutput>())
            ];
            unsafe {
                std::ptr::copy_nonoverlapping(
                    (&raw const inp).cast::<u8>(),
                    buffer.as_mut_ptr(),
                    std::mem::size_of::<HvTranslateVaInput>(),
                );
            }
            let mut ret = 0u32;
            unsafe {
                DeviceIoControl(
                    *h,
                    IOCTL_HV_TRANSLATE_VA,
                    Some(buffer.as_ptr().cast::<c_void>()),
                    std::mem::size_of::<HvTranslateVaInput>() as u32,
                    Some(buffer.as_mut_ptr().cast::<c_void>()),
                    std::mem::size_of::<HvTranslateVaOutput>() as u32,
                    Some(std::ptr::from_mut(&mut ret)),
                    None,
                )
                .context("IOCTL_HV_TRANSLATE_VA")?;
            }
            let out: HvTranslateVaOutput =
                unsafe { std::ptr::read_unaligned(buffer.as_ptr().cast()) };
            println!(
                "translate-va: status_code={} gpa_page={:#x} offset_in_page={} page_kind={}",
                out.status_code, out.gpa_page, out.offset_in_page, out.page_kind
            );
        }
        HvCommands::ReadProcessMemory { pid, va, length } => {
            if length == 0 || length > HV_MAX_PROCESS_MEMORY_BYTES as u64 {
                anyhow::bail!("length must be 1..={HV_MAX_PROCESS_MEMORY_BYTES}");
            }
            let inp = HvProcessMemoryIoctlInput {
                struct_size: std::mem::size_of::<HvProcessMemoryIoctlInput>() as u32,
                flags: HV_PROCESS_MEM_FLAG_READ,
                process_id: pid,
                virtual_address: va,
                length,
            };
            let out_sz = std::mem::size_of::<HvProcessMemoryIoctlOutput>() + length as usize;
            let mut buffer = vec![0u8; std::mem::size_of::<HvProcessMemoryIoctlInput>().max(out_sz)];
            unsafe {
                std::ptr::copy_nonoverlapping(
                    (&raw const inp).cast::<u8>(),
                    buffer.as_mut_ptr(),
                    std::mem::size_of::<HvProcessMemoryIoctlInput>(),
                );
            }
            let mut ret = 0u32;
            let r = unsafe {
                DeviceIoControl(
                    *h,
                    IOCTL_HV_READ_PROCESS_MEMORY,
                    Some(buffer.as_ptr().cast::<c_void>()),
                    std::mem::size_of::<HvProcessMemoryIoctlInput>() as u32,
                    Some(buffer.as_mut_ptr().cast::<c_void>()),
                    out_sz as u32,
                    Some(std::ptr::from_mut(&mut ret)),
                    None,
                )
            };
            match r {
                Ok(()) => {
                    let out: HvProcessMemoryIoctlOutput =
                        unsafe { std::ptr::read_unaligned(buffer.as_ptr().cast()) };
                    println!(
                        "read-process-memory: ioctl_status ok, out_status={} bytes_completed={}",
                        out.status_code, out.bytes_completed
                    );
                }
                Err(e) => {
                    println!("read-process-memory: {e:?} (expected until EPT 闭环实现)");
                }
            }
        }
        HvCommands::WriteProcessMemory { pid, va, length } => {
            if length == 0 || length > HV_MAX_PROCESS_MEMORY_BYTES as u64 {
                anyhow::bail!("length must be 1..={HV_MAX_PROCESS_MEMORY_BYTES}");
            }
            let inp = HvProcessMemoryIoctlInput {
                struct_size: std::mem::size_of::<HvProcessMemoryIoctlInput>() as u32,
                flags: HV_PROCESS_MEM_FLAG_WRITE,
                process_id: pid,
                virtual_address: va,
                length,
            };
            let mut buffer = vec![0u8; std::mem::size_of::<HvProcessMemoryIoctlInput>()];
            unsafe {
                std::ptr::copy_nonoverlapping(
                    (&raw const inp).cast::<u8>(),
                    buffer.as_mut_ptr(),
                    buffer.len(),
                );
            }
            let mut ret = 0u32;
            let r = unsafe {
                DeviceIoControl(
                    *h,
                    IOCTL_HV_WRITE_PROCESS_MEMORY,
                    Some(buffer.as_ptr().cast::<c_void>()),
                    buffer.len() as u32,
                    Some(buffer.as_mut_ptr().cast::<c_void>()),
                    std::mem::size_of::<HvProcessMemoryIoctlOutput>() as u32,
                    Some(std::ptr::from_mut(&mut ret)),
                    None,
                )
            };
            match r {
                Ok(()) => {
                    let out: HvProcessMemoryIoctlOutput =
                        unsafe { std::ptr::read_unaligned(buffer.as_ptr().cast()) };
                    println!(
                        "write-process-memory: out_status={} bytes_completed={}",
                        out.status_code, out.bytes_completed
                    );
                }
                Err(e) => println!("write-process-memory: {e:?} (占位)"),
            }
        }
    }
    Ok(())
}
