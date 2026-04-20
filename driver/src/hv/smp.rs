//! 跨 CPU 工作编排：IPI/`KeIpiGenericCall` 等路径上按处理器启用或回滚 VMX。

use alloc::vec::Vec;
use core::sync::atomic::{AtomicI32, Ordering};

use wdk_sys::{
    NTSTATUS, PROCESSOR_NUMBER, STATUS_SUCCESS, STATUS_UNSUCCESSFUL, ULONG_PTR,
    ntddk::{KeGetCurrentProcessorNumberEx, KeIpiGenericCall},
};

use crate::hv::caps::{VmxInitPartialStage, log_partial_init_failure};
use crate::hv::per_cpu::{PerCpuVmxContext, allocate_context, free_context};
use crate::hv::state::HypervisorGlobals;
use crate::hv::vmcs::{vmclear, vmptrld};
use crate::hv::vmx::{adjust_cr0_cr4_for_vmx, clear_vmx_in_cr4, vmxoff, vmxon};

struct EnableWork {
    contexts: *mut PerCpuVmxContext,
    count: usize,
    first_status: AtomicI32,
}

struct RollbackWork {
    contexts: *mut PerCpuVmxContext,
    count: usize,
}

unsafe extern "C" fn enable_on_cpu(arg: ULONG_PTR) -> ULONG_PTR {
    let work = match unsafe { (arg as *mut EnableWork).as_mut() } {
        Some(w) => w,
        None => return 0,
    };
    if work.first_status.load(Ordering::SeqCst) != STATUS_SUCCESS {
        return 0;
    }

    let mut pn = PROCESSOR_NUMBER {
        Group: 0,
        Number: 0,
        Reserved: 0,
    };
    let idx = unsafe { KeGetCurrentProcessorNumberEx(&raw mut pn) } as usize;
    if idx >= work.count {
        work.first_status
            .store(STATUS_UNSUCCESSFUL, Ordering::SeqCst);
        return 0;
    }

    let slice = unsafe { core::slice::from_raw_parts_mut(work.contexts, work.count) };
    let Some(ctx) = slice.get_mut(idx) else {
        work.first_status
            .store(STATUS_UNSUCCESSFUL, Ordering::SeqCst);
        return 0;
    };

    unsafe { adjust_cr0_cr4_for_vmx() };

    match unsafe { vmxon(ctx.vmxon_pa) } {
        Ok(()) => {
            ctx.vmxon_ok = true;
        }
        Err(()) => {
            log_partial_init_failure(VmxInitPartialStage::Vmxon, idx);
            work.first_status
                .store(STATUS_UNSUCCESSFUL, Ordering::SeqCst);
            unsafe { clear_vmx_in_cr4() };
            return 0;
        }
    }

    if unsafe { vmclear(ctx.vmcs_pa).is_err() } {
        log_partial_init_failure(VmxInitPartialStage::Vmclear, idx);
        let _ = unsafe { vmxoff() };
        ctx.vmxon_ok = false;
        unsafe { clear_vmx_in_cr4() };
        work.first_status
            .store(STATUS_UNSUCCESSFUL, Ordering::SeqCst);
        return 0;
    }

    if unsafe { vmptrld(ctx.vmcs_pa).is_err() } {
        log_partial_init_failure(VmxInitPartialStage::Vmptrld, idx);
        let _ = unsafe { vmxoff() };
        ctx.vmxon_ok = false;
        ctx.vmcs_loaded = false;
        unsafe { clear_vmx_in_cr4() };
        work.first_status
            .store(STATUS_UNSUCCESSFUL, Ordering::SeqCst);
        return 0;
    }

    ctx.vmcs_loaded = true;
    0
}

unsafe extern "C" fn disable_on_cpu(arg: ULONG_PTR) -> ULONG_PTR {
    let work = match unsafe { (arg as *mut RollbackWork).as_mut() } {
        Some(w) => w,
        None => return 0,
    };
    let mut pn = PROCESSOR_NUMBER {
        Group: 0,
        Number: 0,
        Reserved: 0,
    };
    let idx = unsafe { KeGetCurrentProcessorNumberEx(&raw mut pn) } as usize;
    if idx >= work.count {
        return 0;
    }
    let slice = unsafe { core::slice::from_raw_parts_mut(work.contexts, work.count) };
    let Some(ctx) = slice.get_mut(idx) else {
        return 0;
    };
    if ctx.vmcs_loaded {
        let _ = unsafe { vmclear(ctx.vmcs_pa) };
        ctx.vmcs_loaded = false;
    }
    if ctx.vmxon_ok {
        let _ = unsafe { vmxoff() };
        ctx.vmxon_ok = false;
        unsafe { clear_vmx_in_cr4() };
    }
    0
}

/// 在所有逻辑处理器上执行 VMXON → VMCLEAR → VMPTRLD（占位 VMCS，不 `VMLAUNCH`）。
pub unsafe fn virtualize_all_processors(g: &mut HypervisorGlobals) -> NTSTATUS {
    let count = g.contexts.len();
    if count == 0 {
        return STATUS_UNSUCCESSFUL;
    }

    let mut work = EnableWork {
        contexts: g.contexts.as_mut_ptr(),
        count,
        first_status: AtomicI32::new(STATUS_SUCCESS),
    };

    let _ = unsafe { KeIpiGenericCall(Some(enable_on_cpu), &raw mut work as usize as ULONG_PTR) };

    work.first_status.load(Ordering::SeqCst)
}

/// 分配 `count` 个 per-CPU 上下文并挂到 `g`。
pub unsafe fn allocate_all_contexts(g: &mut HypervisorGlobals, count: usize) -> NTSTATUS {
    let mut v = Vec::new();
    for _ in 0..count {
        match unsafe { allocate_context() } {
            Ok(c) => v.push(c),
            Err(e) => {
                for mut x in v {
                    unsafe { free_context(&mut x) };
                }
                return e;
            }
        }
    }
    g.contexts = v;
    STATUS_SUCCESS
}

/// 释放所有 per-CPU 内存（调用前应在每 CPU 上 `VMXOFF`）。
pub unsafe fn free_all_contexts(g: &mut HypervisorGlobals) {
    for ctx in &mut g.contexts {
        unsafe { free_context(ctx) };
    }
    g.contexts.clear();
}

/// 通过 IPI 在各 CPU 上回滚 VMX（`VMCLEAR`/`VMXOFF`）。
pub unsafe fn rollback_partial_enable(g: &mut HypervisorGlobals) {
    let mut work = RollbackWork {
        contexts: g.contexts.as_mut_ptr(),
        count: g.contexts.len(),
    };
    let _ = unsafe { KeIpiGenericCall(Some(disable_on_cpu), &raw mut work as usize as ULONG_PTR) };
}
