//! VM-exit 分派：EPT violation、`VMCALL`、MTF 恢复等与 `vmcs`/`ept` 协同。
//!
//! User Story 2：`EPT_VIOLATION` 记录到 `trace`；FR-008 通过 **MTF** 单步收回拦截（占位实现见 `apply_mtf_restore`）。

use shared_contract::AccessEventRecord;

use crate::hv::hypercall;
use crate::hv::trace::trace_global;

pub const EXIT_REASON_EPT_VIOLATION: u32 = 48;
pub const EXIT_REASON_VMCALL: u32 = 18;
pub const EXIT_REASON_MTF: u32 = 37;

/// 将 EPT 违规写入环形缓冲（根侧 VM-exit handler 调用）。
pub unsafe fn handle_ept_violation(exit_qualification: u64, guest_physical_pfn: u64) {
    let r = AccessEventRecord {
        exit_reason: EXIT_REASON_EPT_VIOLATION,
        exit_qualification,
        guest_physical_pfn,
        timestamp: 0,
    };
    unsafe { trace_global().push(r) };
}

/// `VMCALL` 出口：教学路径转交 IOCTL 代理语义（此处仅计数）。
pub unsafe fn handle_vmcall(_guest_rax: u64) {
    let _ = hypercall::bump_rate_counter();
}

/// MTF VM-exit：在单步边界恢复 EPT 权限（占位，真实路径需结合 `monitored` 状态机）。
pub unsafe fn apply_mtf_restore() {
    // 教学占位：与 `ept::set_leaf_full_rwx` / armed 页表联动在后续迭代补全。
}
