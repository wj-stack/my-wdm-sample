//! Shared IOCTL codes and buffer limits for the minimal driver/client template.
//! Must stay `no_std` so the kernel driver can depend on this crate.
//!
//! Hypervisor IOCTLs align with `specs/001-vmx-ept-hypervisor/contracts/README.md`.
//! CONTRACT_VERSION bumped (T041): hypervisor IOCTL layout + structs for 001-vmx-ept-hypervisor.

#![no_std]

/// Logical contract version (bump when IOCTL shapes change).
pub const CONTRACT_VERSION: &str = "0.2.0";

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

/// IOCTL_HV_START input.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct HvStartInput {
    pub struct_size: u32,
    /// Bit 0: self-test only (no guest entry). Other bits reserved.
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
