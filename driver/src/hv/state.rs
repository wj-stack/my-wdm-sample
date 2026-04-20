//! 全局 hypervisor 生命周期与同步原语：状态机、卸载屏障、in-flight 引用计数。
//!
//! **同步**：`KSPIN_LOCK`（`DISPATCH_LEVEL` 可持锁）；与 `research.md` R-004 卸载顺序一致。
#![allow(clippy::deref_addrof)] // `&raw mut` + `MaybeUninit` 静态初始化，避免 `static_mut_refs`

use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, Ordering};

use shared_contract::{HV_FAILURE_NONE, HV_START_FLAG_RUN_MINIMAL_GUEST};
use wdk::println;
use wdk_sys::{
    KSPIN_LOCK, NTSTATUS, PROCESSOR_NUMBER, STATUS_SUCCESS, STATUS_UNSUCCESSFUL,
    ntddk::{
        KeAcquireSpinLockRaiseToDpc, KeGetCurrentProcessorNumberEx, KeInitializeSpinLock,
        KeQueryActiveProcessorCount, KeReleaseSpinLock,
    },
};

use crate::hv::caps::probe_processor;
use crate::hv::ept::EptBundle;
use crate::hv::per_cpu::PerCpuVmxContext;
use crate::hv::smp::{
    allocate_all_contexts, free_all_contexts, rollback_partial_enable, virtualize_all_processors,
};

/// 全局生命周期（持 `lock` 时修改）。
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum HvLifecycle {
    Stopped,
    HardwareProbe,
    Starting,
    VmxEnabledPerCpu,
    MonitoringActive,
    Draining,
}

pub struct HypervisorGlobals {
    pub lock: KSPIN_LOCK,
    pub lifecycle: HvLifecycle,
    /// 已启用 VMX 的逻辑处理器数（与 `contexts` 对齐）。
    pub contexts: Vec<PerCpuVmxContext>,
    /// `IOCTL_HV_ARM_PAGE` 登记的 PFN（教学用，供 EPT violation 路径对照）。
    pub monitored_pfns: Vec<u64>,
    /// EPT 恒等映射簇（按需创建）。
    pub ept: Option<EptBundle>,
    /// 卸载或 stop 时禁止新进入 VM-exit 处理路径的屏障（与 in-flight 配合）。
    pub drain: bool,
    /// 正在处理 VM-exit / hypercall 的计数（`enter`/`leave`）。
    pub in_flight: AtomicU32,
}

static mut GLOBALS: core::mem::MaybeUninit<HypervisorGlobals> = core::mem::MaybeUninit::uninit();
static INIT: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

pub fn init() {
    if INIT.swap(true, Ordering::AcqRel) {
        return;
    }
    let mut lock = unsafe { core::mem::zeroed::<KSPIN_LOCK>() };
    unsafe { KeInitializeSpinLock(&raw mut lock) };
    let g = HypervisorGlobals {
        lock,
        lifecycle: HvLifecycle::Stopped,
        contexts: Vec::new(),
        monitored_pfns: Vec::new(),
        ept: None,
        drain: false,
        in_flight: AtomicU32::new(0),
    };
    unsafe {
        (*(&raw mut GLOBALS)).write(g);
    }
}

pub fn globals() -> &'static mut HypervisorGlobals {
    unsafe { (*(&raw mut GLOBALS)).assume_init_mut() }
}

pub fn in_flight_enter() {
    globals().in_flight.fetch_add(1, Ordering::SeqCst);
}

pub fn in_flight_leave() {
    globals().in_flight.fetch_sub(1, Ordering::SeqCst);
}

/// 启动 VMX（分配 per-CPU 上下文并在全 CPU 上 `VMXON`/`VMPTRLD`）。
pub unsafe fn try_start(start_flags: u32) -> NTSTATUS {
    init();
    let g = globals();
    if g.lifecycle != HvLifecycle::Stopped {
        return STATUS_UNSUCCESSFUL;
    }
    let p = probe_processor();
    if p.failure_reason != HV_FAILURE_NONE {
        println!(
            "hv: processor probe failed failure_reason={:#x} (see `HvCapabilities`)",
            p.failure_reason
        );
        return STATUS_UNSUCCESSFUL;
    }
    let n = unsafe { KeQueryActiveProcessorCount(core::ptr::null_mut()) } as usize;
    if n == 0 {
        return STATUS_UNSUCCESSFUL;
    }
    g.lifecycle = HvLifecycle::Starting;
    let st = unsafe { allocate_all_contexts(g, n) };
    if !wdk::nt_success(st) {
        println!("hv: allocate_all_contexts failed status={:#x}", st);
        g.lifecycle = HvLifecycle::Stopped;
        return st;
    }
    let st = unsafe { virtualize_all_processors(g) };
    if !wdk::nt_success(st) {
        unsafe { rollback_partial_enable(g) };
        unsafe { free_all_contexts(g) };
        g.lifecycle = HvLifecycle::Stopped;
        return st;
    }
    g.lifecycle = HvLifecycle::VmxEnabledPerCpu;

    if (start_flags & HV_START_FLAG_RUN_MINIMAL_GUEST) != 0 {
        let mut pn = PROCESSOR_NUMBER {
            Group: 0,
            Number: 0,
            Reserved: 0,
        };
        let idx = unsafe { KeGetCurrentProcessorNumberEx(&raw mut pn) } as usize;
        if idx < g.contexts.len() {
            let _ = unsafe { crate::hv::vmx_launch::run_minimal_guest_on_current_cpu(g, idx) };
        }
    }

    STATUS_SUCCESS
}

/// 有序关闭：IPI `VMXOFF`、释放连续物理页与 EPT。
pub unsafe fn try_stop() -> NTSTATUS {
    init();
    let g = globals();
    if g.lifecycle == HvLifecycle::Stopped && g.contexts.is_empty() {
        return STATUS_SUCCESS;
    }
    crate::hv::stealth_session::drain_on_stop();
    g.monitored_pfns.clear();
    unsafe { rollback_partial_enable(g) };
    unsafe { free_all_contexts(g) };
    if let Some(mut e) = g.ept.take() {
        unsafe { e.free_all() };
    }
    g.lifecycle = HvLifecycle::Stopped;
    STATUS_SUCCESS
}

/// 卸载入口：drain in-flight → 回滚 VMX → 释放资源。
pub fn shutdown() {
    init();
    let g = globals();
    let irql = unsafe { KeAcquireSpinLockRaiseToDpc(&raw mut g.lock) };
    g.drain = true;
    g.lifecycle = HvLifecycle::Draining;
    unsafe {
        KeReleaseSpinLock(&raw mut g.lock, irql);
    }

    while g.in_flight.load(Ordering::SeqCst) != 0 {
        core::hint::spin_loop();
    }

    crate::hv::stealth_session::drain_on_stop();
    g.monitored_pfns.clear();
    unsafe { rollback_partial_enable(g) };
    unsafe { free_all_contexts(g) };
    if let Some(mut e) = g.ept.take() {
        unsafe { e.free_all() };
    }

    let irql = unsafe { KeAcquireSpinLockRaiseToDpc(&raw mut g.lock) };
    g.lifecycle = HvLifecycle::Stopped;
    g.drain = false;
    unsafe {
        KeReleaseSpinLock(&raw mut g.lock, irql);
    }
}
