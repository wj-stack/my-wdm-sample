//! `hv` 子命令：hypervisor IOCTL 探针（与 `shared-contract` 对齐）。

use std::ffi::c_void;

use anyhow::Context;
use shared_contract::{
    AccessEventRecord, HV_MAX_PROCESS_MEMORY_BYTES, HV_MAX_WHITELIST_RANGES, HV_PROCESS_MEM_FLAG_READ,
    HV_PROCESS_MEM_FLAG_WRITE, HV_PROCESS_MEM_HV_INACTIVE, HV_PROCESS_MEM_MAP_FAILED, HV_PROCESS_MEM_OK,
    HV_PROCESS_MEM_TRANSLATE_FAILED, HV_QUERY_DTB_OK, HV_TRANSLATE_HV_INACTIVE, HV_TRANSLATE_INVALID_CR3,
    HV_TRANSLATE_INVALID_PROCESS, HV_TRANSLATE_INVALID_VA, HV_TRANSLATE_NOT_SUPPORTED, HV_TRANSLATE_OK,
    HV_TRANSLATE_SKIPPED, HV_TRANSLATE_WALK_FAILED,
    HvArmPageInput, HvCapabilities, HvDisarmPageInput,
    HvInvokeHypercallInput, HvInvokeHypercallOutput, HvProcessMemoryIoctlInput,
    HvProcessMemoryIoctlOutput, HvQueryProcessDtbInput, HvQueryProcessDtbOutput, HvSetWhitelistInput,
    HvStartInput, HvStartOutput, HvStopOutput, HvTraceHeader, HvTranslateVaInput,
    HvTranslateVaOutput, HvWhitelistRange, IOCTL_HV_ARM_PAGE, IOCTL_HV_DISARM_PAGE,
    IOCTL_HV_GET_TRACE, IOCTL_HV_INVOKE_HYPERCALL, IOCTL_HV_QUERY_CAPS, IOCTL_HV_QUERY_PROCESS_DTB,
    IOCTL_HV_READ_PROCESS_MEMORY, IOCTL_HV_SET_WHITELIST, IOCTL_HV_START, IOCTL_HV_STOP,
    IOCTL_HV_TRANSLATE_VA, IOCTL_HV_WRITE_PROCESS_MEMORY,
};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::IO::DeviceIoControl;

/// 接受十进制或 `0x` / `0X` 十六进制（与其它调试 CLI 一致）。
fn hex_fmt(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn hv_translate_status_name(code: u32) -> &'static str {
    match code {
        HV_TRANSLATE_OK => "HV_TRANSLATE_OK",
        HV_TRANSLATE_INVALID_PROCESS => "HV_TRANSLATE_INVALID_PROCESS",
        HV_TRANSLATE_INVALID_VA => "HV_TRANSLATE_INVALID_VA",
        HV_TRANSLATE_WALK_FAILED => "HV_TRANSLATE_WALK_FAILED",
        HV_TRANSLATE_NOT_SUPPORTED => "HV_TRANSLATE_NOT_SUPPORTED",
        HV_TRANSLATE_HV_INACTIVE => "HV_TRANSLATE_HV_INACTIVE",
        HV_TRANSLATE_INVALID_CR3 => "HV_TRANSLATE_INVALID_CR3",
        HV_TRANSLATE_SKIPPED => "HV_TRANSLATE_SKIPPED",
        _ => "HV_TRANSLATE_未知",
    }
}

fn parse_u64_hex_or_dec(s: &str) -> Result<u64, String> {
    let s = s.trim();
    if s.is_empty() {
        return Err("empty integer".into());
    }
    if let Some(rest) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        if rest.is_empty() {
            return Err("expected hex digits after 0x".into());
        }
        u64::from_str_radix(rest, 16).map_err(|e| e.to_string())
    } else {
        s.parse::<u64>().map_err(|e| e.to_string())
    }
}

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
    /// IOCTL_HV_QUERY_PROCESS_DTB：PID → DirectoryTableBase（可再用于 `--dtb`）
    QueryProcessDtb {
        #[arg(long)]
        pid: u64,
    },
    /// IOCTL_HV_TRANSLATE_VA（002：需先 `hv start`；`dtb`=DirectoryTableBase/CR3，不经 PsLookup/Attach）
    TranslateVa {
        #[arg(long, value_parser = parse_u64_hex_or_dec, help = "DirectoryTableBase (CR3)，支持 0x 前缀")]
        dtb: u64,
        #[arg(long, value_parser = parse_u64_hex_or_dec)]
        va: u64,
    },
    /// IOCTL_HV_READ_PROCESS_MEMORY（002：需 `dtb` + `hv start`）
    ReadProcessMemory {
        #[arg(long, value_parser = parse_u64_hex_or_dec)]
        dtb: u64,
        #[arg(long, value_parser = parse_u64_hex_or_dec)]
        va: u64,
        #[arg(long, default_value = "64", value_parser = parse_u64_hex_or_dec)]
        length: u64,
    },
    /// IOCTL_HV_WRITE_PROCESS_MEMORY（002：需 `dtb` + `hv start`）
    WriteProcessMemory {
        #[arg(long, value_parser = parse_u64_hex_or_dec)]
        dtb: u64,
        #[arg(long, value_parser = parse_u64_hex_or_dec)]
        va: u64,
        #[arg(long, default_value = "64", value_parser = parse_u64_hex_or_dec)]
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
        HvCommands::QueryProcessDtb { pid } => {
            let inp = HvQueryProcessDtbInput {
                struct_size: std::mem::size_of::<HvQueryProcessDtbInput>() as u32,
                flags: 0,
                process_id: pid,
            };
            let mut buffer = vec![
                0u8;
                std::mem::size_of::<HvQueryProcessDtbInput>()
                    .max(std::mem::size_of::<HvQueryProcessDtbOutput>())
            ];
            unsafe {
                std::ptr::copy_nonoverlapping(
                    (&raw const inp).cast::<u8>(),
                    buffer.as_mut_ptr(),
                    std::mem::size_of::<HvQueryProcessDtbInput>(),
                );
            }
            let mut ret = 0u32;
            unsafe {
                DeviceIoControl(
                    *h,
                    IOCTL_HV_QUERY_PROCESS_DTB,
                    Some(buffer.as_ptr().cast::<c_void>()),
                    std::mem::size_of::<HvQueryProcessDtbInput>() as u32,
                    Some(buffer.as_mut_ptr().cast::<c_void>()),
                    std::mem::size_of::<HvQueryProcessDtbOutput>() as u32,
                    Some(std::ptr::from_mut(&mut ret)),
                    None,
                )
                .context("IOCTL_HV_QUERY_PROCESS_DTB")?;
            }
            let out: HvQueryProcessDtbOutput =
                unsafe { std::ptr::read_unaligned(buffer.as_ptr().cast()) };
            println!(
                "query-process-dtb: status_code={} directory_table_base={:#x}",
                out.status_code, out.directory_table_base
            );
            if out.status_code == HV_QUERY_DTB_OK {
                println!(
                    "  hint: hv translate-va --dtb {:#x} --va <gva>",
                    out.directory_table_base
                );
            }
        }
        HvCommands::TranslateVa { dtb, va } => {
            let inp = HvTranslateVaInput {
                struct_size: std::mem::size_of::<HvTranslateVaInput>() as u32,
                flags: 0,
                process_id: 0,
                virtual_address: va,
                directory_table_base: dtb,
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
        HvCommands::ReadProcessMemory { dtb, va, length } => {
            if length == 0 || length > HV_MAX_PROCESS_MEMORY_BYTES as u64 {
                anyhow::bail!("length must be 1..={HV_MAX_PROCESS_MEMORY_BYTES}");
            }
            let inp = HvProcessMemoryIoctlInput {
                struct_size: std::mem::size_of::<HvProcessMemoryIoctlInput>() as u32,
                flags: HV_PROCESS_MEM_FLAG_READ,
                process_id: 0,
                virtual_address: va,
                length,
                directory_table_base: dtb,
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
                        "read-process-memory: out_status={:#x} bytes_completed={} translate_detail={:#x} ({})",
                        out.status_code,
                        out.bytes_completed,
                        out.translate_status_code,
                        hv_translate_status_name(out.translate_status_code),
                    );
                    if out.status_code == HV_PROCESS_MEM_HV_INACTIVE
                        || out.translate_status_code == HV_TRANSLATE_HV_INACTIVE
                    {
                        println!(
                            "  提示: 须先执行 `hv start`（VMX / EPT 未就绪，见 HV_TRANSLATE_HV_INACTIVE）。"
                        );
                    } else if out.status_code == HV_PROCESS_MEM_TRANSLATE_FAILED {
                        if out.translate_status_code == HV_TRANSLATE_WALK_FAILED {
                            println!(
                                "  提示: 页表遍历失败——该 VA 在此 dtb 下可能未映射、已换出，或 KPTI 下需 UserDirectoryTableBase；可用 `hv translate-va` 同参确认。"
                            );
                        } else if out.translate_status_code == HV_TRANSLATE_INVALID_CR3 {
                            println!("  提示: dtb 掩码后为 0 或无效。");
                        } else if out.translate_status_code == HV_TRANSLATE_INVALID_VA {
                            println!("  提示: 虚拟地址为 0。");
                        } else {
                            println!(
                                "  提示: 见 translate_detail（HV_TRANSLATE_*）；并确认已 `hv start`。"
                            );
                        }
                    } else if out.status_code == HV_PROCESS_MEM_MAP_FAILED {
                        println!(
                            "  提示: 翻译成功但 EPT 登记或 MmMapIoSpace 失败（translate_detail 应为 OK）。"
                        );
                    } else if out.status_code != HV_PROCESS_MEM_OK {
                        println!("  提示: 见 out_status / translate_detail。");
                    } else {
                        let payload_off = std::mem::size_of::<HvProcessMemoryIoctlOutput>();
                        let n = out.bytes_completed as usize;
                        if n > 0 && payload_off.saturating_add(n) <= buffer.len() {
                            let payload = &buffer[payload_off..payload_off + n];
                            println!("  payload (hex): {}", hex_fmt(payload));
                        }
                    }
                }
                Err(e) => {
                    println!("read-process-memory: DeviceIoControl 失败: {e:?}");
                    println!("  提示: 若缓冲区过小或驱动未加载会如此；业务错误应见 out_status（需驱动返回成功 IRP）。");
                }
            }
        }
        HvCommands::WriteProcessMemory { dtb, va, length } => {
            if length == 0 || length > HV_MAX_PROCESS_MEMORY_BYTES as u64 {
                anyhow::bail!("length must be 1..={HV_MAX_PROCESS_MEMORY_BYTES}");
            }
            let inp = HvProcessMemoryIoctlInput {
                struct_size: std::mem::size_of::<HvProcessMemoryIoctlInput>() as u32,
                flags: HV_PROCESS_MEM_FLAG_WRITE,
                process_id: 0,
                virtual_address: va,
                length,
                directory_table_base: dtb,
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
                        "write-process-memory: out_status={:#x} bytes_completed={} translate_detail={:#x} ({})",
                        out.status_code,
                        out.bytes_completed,
                        out.translate_status_code,
                        hv_translate_status_name(out.translate_status_code),
                    );
                    if out.status_code == HV_PROCESS_MEM_HV_INACTIVE
                        || out.translate_status_code == HV_TRANSLATE_HV_INACTIVE
                    {
                        println!("  提示: 须先执行 `hv start`。");
                    } else if out.status_code == HV_PROCESS_MEM_TRANSLATE_FAILED {
                        println!("  提示: 翻译失败，同 read-process-memory 的 translate_detail 说明。");
                    }
                }
                Err(e) => println!("write-process-memory: DeviceIoControl 失败: {e:?}"),
            }
        }
    }
    Ok(())
}
