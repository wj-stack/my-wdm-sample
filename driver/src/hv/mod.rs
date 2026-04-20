//! VT-x / VMX 子系统：能力探测、每 CPU 上下文、VMCS/EPT 与 VM-exit 处理。
//!
//! **US1（MVP）**：`IOCTL_HV_QUERY_CAPS` / `START` / `STOP` 驱动 `VMXON`→`VMCLEAR`→`VMPTRLD` 闭环；验收见 `specs/001-vmx-ept-hypervisor/spec.md` User Story 1。
//! **US2**：EPT 恒等 2MiB 窗口、`ARM`/`DISARM`、`GET_TRACE`；`vmexit` 记录 EPT violation 样例。
//! **US3**：白名单 + IOCTL 代理 hypercall（`IOCTL_HV_INVOKE_HYPERCALL`）。

#![allow(dead_code)]

pub mod caps;
pub mod ept;
pub mod guest_image;
pub mod hypercall;
pub mod monitored;
pub mod per_cpu;
pub mod process_dtb;
pub mod smp;
pub mod state;
pub mod stealth_session;
pub mod trace;
pub mod va_to_gpa;
pub mod vmcs;
pub mod vmexit;
pub mod vmx;
pub mod vmx_launch;
pub mod whitelist;

/// 当前在线逻辑处理器数（用于 `HvStartOutput`）。
pub fn globals_processor_count() -> u16 {
    (unsafe { wdk_sys::ntddk::KeQueryActiveProcessorCount(core::ptr::null_mut()) }) as u16
}
