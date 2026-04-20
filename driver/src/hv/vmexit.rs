//! VM-exit 分派：EPT violation、`VMCALL`、MTF 恢复等与 `vmcs`/`ept` 协同。
//!
//! **教学合规**：本模块仅用于授权实验环境下的虚拟化教学；不得用于未授权访问他人进程或数据。
//!
//! User Story 2：`EPT_VIOLATION` 记录到 `trace`；FR-008 通过 **MTF** 单步收回拦截（占位实现见 `apply_mtf_restore`）。

use core::sync::atomic::{AtomicU32, Ordering};

use shared_contract::AccessEventRecord;

use crate::hv::hypercall;
use crate::hv::state::globals;
use crate::hv::trace::{push_milestone, trace_global};

pub const EXIT_REASON_EPT_VIOLATION: u32 = 48;
pub const EXIT_REASON_VMCALL: u32 = 18;
pub const EXIT_REASON_MTF: u32 = 37;

static DISPATCH_EPT_COUNT: AtomicU32 = AtomicU32::new(0);
static DISPATCH_VMCALL_COUNT: AtomicU32 = AtomicU32::new(0);
static DISPATCH_MTF_COUNT: AtomicU32 = AtomicU32::new(0);
static DISPATCH_OTHER_COUNT: AtomicU32 = AtomicU32::new(0);

/// 统一入口：根据 **VM-exit reason** 分派（根侧 VM-exit handler 调用）。
pub unsafe fn dispatch_exit_reason(
    exit_reason: u32,
    exit_qualification: u64,
    guest_physical_pfn: u64,
    guest_rax: u64,
) {
    match exit_reason {
        EXIT_REASON_EPT_VIOLATION => {
            DISPATCH_EPT_COUNT.fetch_add(1, Ordering::Relaxed);
            unsafe { handle_ept_violation(exit_qualification, guest_physical_pfn) };
        }
        EXIT_REASON_VMCALL => {
            DISPATCH_VMCALL_COUNT.fetch_add(1, Ordering::Relaxed);
            unsafe { handle_vmcall(guest_rax) };
        }
        EXIT_REASON_MTF => {
            DISPATCH_MTF_COUNT.fetch_add(1, Ordering::Relaxed);
            unsafe { apply_mtf_restore() };
        }
        _ => {
            DISPATCH_OTHER_COUNT.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// 将 EPT 违规写入环形缓冲（根侧 VM-exit handler 调用）。
pub unsafe fn handle_ept_violation(exit_qualification: u64, guest_physical_pfn: u64) {
    let r = AccessEventRecord {
        exit_reason: EXIT_REASON_EPT_VIOLATION,
        exit_qualification,
        guest_physical_pfn,
        timestamp: 0,
    };
    unsafe { trace_global().push(r) };
    let g = globals();
    if g.monitored_pfns.iter().any(|&p| p == guest_physical_pfn) {
        push_milestone(0x10, exit_qualification, guest_physical_pfn);
    }
}

/// `VMCALL` 出口：教学路径转交 IOCTL 代理语义（此处仅计数）。
pub unsafe fn handle_vmcall(guest_rax: u64) {
    let _ = (guest_rax, hypercall::bump_rate_counter());
}

/// MTF VM-exit：在单步边界恢复 EPT 权限（与 `monitored`/`ept` 协同扩展）。
pub unsafe fn apply_mtf_restore() {
    crate::hv::trace::push_milestone(0x20, 0, 0);
}
