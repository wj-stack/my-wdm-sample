//! 根侧类 VMCALL 语义：opcode 处理、边界校验、可选速率限制与 `NTSTATUS` 映射（对齐 SC-003）。
//!
//! 用户态通过 `IOCTL_HV_INVOKE_HYPERCALL` 代理；guest `VMCALL` 出口在 `vmexit` 中分派至此。

use core::sync::atomic::{AtomicU32, Ordering};

use shared_contract::HvInvokeHypercallInput;
use wdk_sys::{
    STATUS_ACCESS_DENIED, STATUS_INVALID_PARAMETER, STATUS_NOT_IMPLEMENTED, STATUS_SUCCESS,
};

use crate::hv::whitelist::whitelist_global;

const HYPERCALL_READ: u32 = 1;
const HYPERCALL_WRITE: u32 = 2;
const HYPERCALL_PROBE: u32 = 3;

static RATE_COUNT: AtomicU32 = AtomicU32::new(0);

pub fn reset_rate_for_tests() {
    RATE_COUNT.store(0, Ordering::SeqCst);
}

/// 简单饱和计数：用于 SC-003 压测可观测性（教学）。
pub fn bump_rate_counter() -> u32 {
    RATE_COUNT.fetch_add(1, Ordering::Relaxed)
}

/// IOCTL 代理：校验白名单与对齐后返回占位成功码。
pub fn handle_invoke_proxy(inp: &HvInvokeHypercallInput) -> (wdk_sys::NTSTATUS, u64) {
    if inp.struct_size < core::mem::size_of::<HvInvokeHypercallInput>() as u32 {
        return (STATUS_INVALID_PARAMETER, 0);
    }
    if inp.length == 0 || (inp.length & 0xFFF) != 0 {
        return (STATUS_INVALID_PARAMETER, 0);
    }
    let _ = bump_rate_counter();
    let allowed = unsafe { whitelist_global().contains_range(inp.gpa, inp.length) };
    if !allowed {
        return (STATUS_ACCESS_DENIED, 0);
    }
    match inp.opcode {
        HYPERCALL_READ | HYPERCALL_PROBE => (STATUS_SUCCESS, inp.length),
        HYPERCALL_WRITE => (STATUS_SUCCESS, inp.length),
        _ => (STATUS_NOT_IMPLEMENTED, 0),
    }
}
