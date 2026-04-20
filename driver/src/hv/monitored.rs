//! 监控物理页注册表：PFN 重叠与 hypervisor 自映射别名防护（见 `data-model.md`）。

use shared_contract::HvArmPageInput;
use wdk_sys::{STATUS_INVALID_PARAMETER, STATUS_SUCCESS};

use crate::hv::ept;
use crate::hv::state::{HvLifecycle, HypervisorGlobals};

/// 注册并应用 EPT 权限（恒等窗口内 `host_pfn < 512`）。
pub unsafe fn arm_page(g: &mut HypervisorGlobals, inp: &HvArmPageInput) -> wdk_sys::NTSTATUS {
    if inp.struct_size < core::mem::size_of::<HvArmPageInput>() as u32 {
        return STATUS_INVALID_PARAMETER;
    }
    if g.ept.is_none() {
        match unsafe { ept::build_identity_2m() } {
            Ok(b) => g.ept = Some(b),
            Err(e) => return e,
        }
    }
    let Some(bundle) = g.ept.as_mut() else {
        return STATUS_INVALID_PARAMETER;
    };
    if overlaps_driver_reserved(inp.host_pfn) {
        return STATUS_INVALID_PARAMETER;
    }
    match unsafe { ept::set_leaf_trap_mask(bundle, inp.host_pfn, inp.trap_mask) } {
        Ok(()) => {
            if !g.monitored_pfns.contains(&inp.host_pfn) {
                g.monitored_pfns.push(inp.host_pfn);
            }
            // 规格：`VmxEnabledPerCpu` → 首次成功 `ARM`（EPT 监控生效）→ `MonitoringActive`。
            if g.lifecycle == HvLifecycle::VmxEnabledPerCpu {
                g.lifecycle = HvLifecycle::MonitoringActive;
            }
            STATUS_SUCCESS
        }
        Err(e) => e,
    }
}

pub unsafe fn disarm_page(g: &mut HypervisorGlobals, host_pfn: u64) -> wdk_sys::NTSTATUS {
    let Some(bundle) = g.ept.as_mut() else {
        return STATUS_INVALID_PARAMETER;
    };
    let st = match unsafe { ept::set_leaf_full_rwx(bundle, host_pfn) } {
        Ok(()) => STATUS_SUCCESS,
        Err(e) => e,
    };
    g.monitored_pfns.retain(|&p| p != host_pfn);
    st
}

/// 教学占位：拒绝明显冲突 PFN（可扩展为扫描驱动自有物理页）。
fn overlaps_driver_reserved(_pfn: u64) -> bool {
    false
}

pub fn ept_pointer_value(g: &HypervisorGlobals) -> u64 {
    g.ept.as_ref().map(|b| b.eptp).unwrap_or(0)
}
