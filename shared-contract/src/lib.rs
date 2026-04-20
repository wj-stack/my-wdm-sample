//! Shared IOCTL codes and buffer limits for the minimal driver/client template.
//! Must stay `no_std` so the kernel driver can depend on this crate.
//!
//! Hypervisor IOCTLs align with `specs/001-vmx-ept-hypervisor/contracts/README.md`.
//! 002 增量：`specs/002-guest-vmexit-hypercall/contracts/README.md`（PID/VA IOCTL）。

#![no_std]

/// Logical contract version (bump when IOCTL shapes change).
pub const CONTRACT_VERSION: &str = "0.4.2";

pub const FILE_DEVICE_UNKNOWN: u32 = 0x0000_0022;
pub const FILE_ANY_ACCESS: u32 = 0;
pub const METHOD_BUFFERED: u32 = 0;

/// `CTL_CODE` equivalent (matches Windows `CTL_CODE` macro layout).
pub const fn ctl_code(device_type: u32, function: u32, method: u32, access: u32) -> u32 {
    (device_type << 16) | (access << 14) | (function << 2) | method
}

/// Ping: minimal buffer; driver returns 4-byte magic in output buffer.
pub const IOCTL_PING: u32 = ctl_code(FILE_DEVICE_UNKNOWN, 0x900, METHOD_BUFFERED, FILE_ANY_ACCESS);

/// Echo: copy up to `ECHO_MAX_LEN` bytes input to output (METHOD_BUFFERED).
pub const IOCTL_ECHO: u32 = ctl_code(FILE_DEVICE_UNKNOWN, 0x901, METHOD_BUFFERED, FILE_ANY_ACCESS);

pub const ECHO_MAX_LEN: usize = 1024;

/// Fixed response for ping (ASCII "PNG\x00" style marker as LE u32).
pub const PING_RESPONSE_U32: u32 = 0x0047_4E50; // 'PNG\0' little-endian-ish marker

/// Default basename for `\\Device\\{basename}` / `\\DosDevices\\{basename}` / `\\.\{basename}`.
pub const DEVICE_BASENAME: &str = "MyWdmSampleTpl";

/// User-mode path (UTF-8) — pass to `CreateFileW` after UTF-16 conversion.
pub const USER_DEVICE_PATH: &str = r"\\.\MyWdmSampleTpl";

// --- Hypervisor IOCTLs (function 0x902+) ---

pub const IOCTL_HV_QUERY_CAPS: u32 =
    ctl_code(FILE_DEVICE_UNKNOWN, 0x902, METHOD_BUFFERED, FILE_ANY_ACCESS);

pub const IOCTL_HV_START: u32 =
    ctl_code(FILE_DEVICE_UNKNOWN, 0x903, METHOD_BUFFERED, FILE_ANY_ACCESS);

pub const IOCTL_HV_STOP: u32 =
    ctl_code(FILE_DEVICE_UNKNOWN, 0x904, METHOD_BUFFERED, FILE_ANY_ACCESS);

pub const IOCTL_HV_ARM_PAGE: u32 =
    ctl_code(FILE_DEVICE_UNKNOWN, 0x905, METHOD_BUFFERED, FILE_ANY_ACCESS);

pub const IOCTL_HV_DISARM_PAGE: u32 =
    ctl_code(FILE_DEVICE_UNKNOWN, 0x906, METHOD_BUFFERED, FILE_ANY_ACCESS);

pub const IOCTL_HV_GET_TRACE: u32 =
    ctl_code(FILE_DEVICE_UNKNOWN, 0x907, METHOD_BUFFERED, FILE_ANY_ACCESS);

pub const IOCTL_HV_SET_WHITELIST: u32 =
    ctl_code(FILE_DEVICE_UNKNOWN, 0x908, METHOD_BUFFERED, FILE_ANY_ACCESS);

/// Optional user-mode proxy for guest hypercall semantics (single teaching path; see contracts).
pub const IOCTL_HV_INVOKE_HYPERCALL: u32 =
    ctl_code(FILE_DEVICE_UNKNOWN, 0x909, METHOD_BUFFERED, FILE_ANY_ACCESS);

/// 002: PID + VA → GPA 页基址 + 页内偏移（调试 / 分步验证）。
pub const IOCTL_HV_TRANSLATE_VA: u32 =
    ctl_code(FILE_DEVICE_UNKNOWN, 0x90A, METHOD_BUFFERED, FILE_ANY_ACCESS);

/// 002: 教学用无痕读（METHOD_BUFFERED：输出缓冲含固定头 + 变长载荷）。
pub const IOCTL_HV_READ_PROCESS_MEMORY: u32 =
    ctl_code(FILE_DEVICE_UNKNOWN, 0x90B, METHOD_BUFFERED, FILE_ANY_ACCESS);

/// 002: 教学用无痕写（可选启用；见 `flags`）。
pub const IOCTL_HV_WRITE_PROCESS_MEMORY: u32 =
    ctl_code(FILE_DEVICE_UNKNOWN, 0x90C, METHOD_BUFFERED, FILE_ANY_ACCESS);

/// PID → `DirectoryTableBase`（内核读 `EPROCESS`；供用户态填 `translate-va` / 无痕读写的 `dtb`）。
pub const IOCTL_HV_QUERY_PROCESS_DTB: u32 =
    ctl_code(FILE_DEVICE_UNKNOWN, 0x90D, METHOD_BUFFERED, FILE_ANY_ACCESS);

// --- Capability feature bits (`HvCapabilities::feature_bits`) ---

pub const HV_FEATURE_VMX: u32 = 1 << 0;
pub const HV_FEATURE_EPT: u32 = 1 << 1;
pub const HV_FEATURE_VPID: u32 = 1 << 2;
pub const HV_FEATURE_UNRESTRICTED_GUEST: u32 = 1 << 3;

// --- Failure / probe reason codes (`HvCapabilities::failure_reason`, start/stop status) ---

pub const HV_FAILURE_NONE: u32 = 0;
pub const HV_FAILURE_NOT_SUPPORTED: u32 = 1;
pub const HV_FAILURE_VMX_DISABLED_IN_BIOS: u32 = 2;
pub const HV_FAILURE_FEATURE_CONTROL_LOCKED: u32 = 3;
pub const HV_FAILURE_HYPERVISOR_PRESENT: u32 = 4;
pub const HV_FAILURE_NESTED_NOT_AVAILABLE: u32 = 5;
pub const HV_FAILURE_EPT_NOT_SUPPORTED: u32 = 6;

// --- 002: VA→GPA 与无痕 IOCTL 状态码（驱动自定义；非完整 NTSTATUS 枚举）---

pub const HV_TRANSLATE_OK: u32 = 0;
pub const HV_TRANSLATE_INVALID_PROCESS: u32 = 1;
pub const HV_TRANSLATE_INVALID_VA: u32 = 2;
pub const HV_TRANSLATE_WALK_FAILED: u32 = 3;
pub const HV_TRANSLATE_NOT_SUPPORTED: u32 = 4;
/// 未 `IOCTL_HV_START`：VA→GPA 页表遍历依赖 EPT 恒等登记，与无痕读/写一致。
pub const HV_TRANSLATE_HV_INACTIVE: u32 = 5;
/// `directory_table_base` 无效（全 0 或低 12 位无法形成 CR3 页基址）。
pub const HV_TRANSLATE_INVALID_CR3: u32 = 6;
/// 未调用页表翻译（如无痕 IOCTL 输入长度非法）；勿与 `HV_TRANSLATE_OK`（0）混淆。
pub const HV_TRANSLATE_SKIPPED: u32 = 0xFFFF_FFFB;

/// `HvTranslateVaOutput.page_kind` / `HvProcessMemoryIoctlOutput` 辅助常量。
pub const HV_PAGE_KIND_4K: u32 = 0;
pub const HV_PAGE_KIND_2M: u32 = 1;
pub const HV_PAGE_KIND_1G: u32 = 2;

/// 无痕读/写 `flags`：bit0 读，bit1 写（互斥；实现可拒绝非法组合）。
pub const HV_PROCESS_MEM_FLAG_READ: u32 = 1 << 0;
pub const HV_PROCESS_MEM_FLAG_WRITE: u32 = 1 << 1;

/// 单次 IOCTL 允许的最大用户缓冲字节（含跨页裁剪）。
pub const HV_MAX_PROCESS_MEMORY_BYTES: usize = 4096;

pub const HV_PROCESS_MEM_NOT_IMPLEMENTED: u32 = 0xFFFF_0001;
pub const HV_PROCESS_MEM_OK: u32 = 0;
pub const HV_PROCESS_MEM_TRANSLATE_FAILED: u32 = 0xFFFF_0002;
pub const HV_PROCESS_MEM_MAP_FAILED: u32 = 0xFFFF_0003;
/// 未先 `IOCTL_HV_START`（VMX 未就绪）时拒绝无痕读/写。
pub const HV_PROCESS_MEM_HV_INACTIVE: u32 = 0xFFFF_0004;

/// `IOCTL_HV_QUERY_PROCESS_DTB` 状态（`HvQueryProcessDtbOutput.status_code`）。
pub const HV_QUERY_DTB_OK: u32 = 0;
pub const HV_QUERY_DTB_INVALID_PROCESS: u32 = 1;

/// IOCTL_HV_QUERY_PROCESS_DTB 输入。
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct HvQueryProcessDtbInput {
    pub struct_size: u32,
    pub flags: u32,
    pub process_id: u64,
}

/// IOCTL_HV_QUERY_PROCESS_DTB 输出。
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct HvQueryProcessDtbOutput {
    pub struct_size: u32,
    pub status_code: u32,
    /// 与 WinDbg `!process` 的 DirBase 同语义（`EPROCESS.DirectoryTableBase`）。
    pub directory_table_base: u64,
    pub reserved: u64,
}

/// IOCTL_HV_QUERY_CAPS output (METHOD_BUFFERED).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct HvCapabilities {
    pub struct_size: u32,
    pub feature_bits: u32,
    pub failure_reason: u32,
    pub processor_count: u16,
    pub reserved: u16,
}

/// `IOCTL_HV_START`：`flags` 位域。
pub const HV_START_FLAG_SELF_TEST_ONLY: u32 = 1 << 0;
/// 在 VMX 就绪后于当前 CPU 尝试最小 `VMLAUNCH`/`VMCALL` 演示（实验室/授权环境）。
pub const HV_START_FLAG_RUN_MINIMAL_GUEST: u32 = 1 << 1;

/// IOCTL_HV_START input.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct HvStartInput {
    pub struct_size: u32,
    /// Bit 0: self-test only (no guest entry). Bit 1: 最小 guest 演示（见 `HV_START_FLAG_*`）。
    pub flags: u32,
}

/// IOCTL_HV_START output (optional status).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct HvStartOutput {
    pub struct_size: u32,
    pub status_code: u32,
    pub processors_initialized: u16,
    pub reserved: u16,
}

/// IOCTL_HV_STOP output.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct HvStopOutput {
    pub struct_size: u32,
    pub status_code: u32,
}

/// IOCTL_HV_ARM_PAGE input (US2).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct HvArmPageInput {
    pub struct_size: u32,
    pub host_pfn: u64,
    pub guest_pfn: u64,
    pub trap_mask: u32,
    pub use_shadow: u32,
}

/// IOCTL_HV_DISARM_PAGE input (US2).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct HvDisarmPageInput {
    pub struct_size: u32,
    pub host_pfn: u64,
}

/// IOCTL_HV_GET_TRACE output header + variable-length records (US2).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct HvTraceHeader {
    pub struct_size: u32,
    pub record_count: u32,
    pub dropped: u32,
}

/// One trace record (packed layout for lab consumption).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct AccessEventRecord {
    pub exit_reason: u32,
    pub exit_qualification: u64,
    pub guest_physical_pfn: u64,
    pub timestamp: u64,
}

/// Whitelist GPA range (US3).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct HvWhitelistRange {
    pub base_gpa: u64,
    pub length_bytes: u64,
}

pub const HV_MAX_WHITELIST_RANGES: usize = 16;

/// IOCTL_HV_SET_WHITELIST input.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct HvSetWhitelistInput {
    pub struct_size: u32,
    pub range_count: u32,
    pub ranges: [HvWhitelistRange; HV_MAX_WHITELIST_RANGES],
}

/// IOCTL_HV_INVOKE_HYPERCALL proxy (US3 teaching path).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct HvInvokeHypercallInput {
    pub struct_size: u32,
    pub opcode: u32,
    pub gpa: u64,
    pub length: u64,
    pub cookie: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct HvInvokeHypercallOutput {
    pub struct_size: u32,
    pub status_code: u32,
    pub bytes_processed: u64,
}

/// IOCTL_HV_TRANSLATE_VA 输入（METHOD_BUFFERED）。
///
/// VM root 路径：**仅**使用 `directory_table_base`（`EPROCESS.DirectoryTableBase` / CR3 页物理基，与内核一致时低 12 位可非零，驱动会掩掉）。
/// `process_id` 保留字段，驱动不解析。
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct HvTranslateVaInput {
    pub struct_size: u32,
    pub flags: u32,
    pub process_id: u64,
    pub virtual_address: u64,
    pub directory_table_base: u64,
}

/// IOCTL_HV_TRANSLATE_VA 输出。
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct HvTranslateVaOutput {
    pub struct_size: u32,
    pub status_code: u32,
    /// 4KiB 对齐的 GPA（或恒等监视 PFN 语义，与驱动 EPT 策略一致）。
    pub gpa_page: u64,
    pub offset_in_page: u32,
    pub page_kind: u32,
}

/// IOCTL_HV_READ_PROCESS_MEMORY / IOCTL_HV_WRITE_PROCESS_MEMORY 共享输入前缀。
///
/// 与 `HvTranslateVaInput` 相同：由调用方提供 **`directory_table_base`**，驱动不在此 IOCTL 内 `PsLookupProcess` / `KeStackAttachProcess`。
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct HvProcessMemoryIoctlInput {
    pub struct_size: u32,
    pub flags: u32,
    pub process_id: u64,
    pub virtual_address: u64,
    pub length: u64,
    pub directory_table_base: u64,
}

/// 输出固定头；**变长数据**紧随其后（从 `core::mem::size_of::<HvProcessMemoryIoctlOutput>()` 起）。
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct HvProcessMemoryIoctlOutput {
    pub struct_size: u32,
    pub status_code: u32,
    pub bytes_completed: u64,
    /// 最近一次 `translate_gva_to_gpa` 的 **`HV_TRANSLATE_*`**；未调用翻译时为 **`HV_TRANSLATE_SKIPPED`**。
    pub translate_status_code: u32,
    pub reserved: u32,
}
