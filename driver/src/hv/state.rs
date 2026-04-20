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

fn lifecycle_name(l: HvLifecycle) -> &'static str {
    match l {
        HvLifecycle::Stopped => "Stopped",
        HvLifecycle::HardwareProbe => "HardwareProbe",
        HvLifecycle::Starting => "Starting",
        HvLifecycle::VmxEnabledPerCpu => "VmxEnabledPerCpu",
        HvLifecycle::MonitoringActive => "MonitoringActive",
        HvLifecycle::Draining => "Draining",
    }
}

/// 全局生命周期（持 `lock` 时修改）。
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum HvLifecycle {
    Stopped,
    HardwareProbe,
    Starting,
    VmxEnabledPerCpu,
    /// 至少一次成功 `IOCTL_HV_ARM_PAGE` 后由 `monitored::arm_page` 设置（见 `data-model.md`）。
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
    println!(
        "hv: try_start begin flags={:#x} current_lifecycle={}",
        start_flags,
        lifecycle_name(g.lifecycle)
    );
    if g.lifecycle != HvLifecycle::Stopped {
        println!(
            "hv: try_start abort: expected Stopped, got {}",
            lifecycle_name(g.lifecycle)
        );
        return STATUS_UNSUCCESSFUL;
    }
    let p = probe_processor();
    if p.failure_reason != HV_FAILURE_NONE {
        println!(
            "hv: processor probe failed failure_reason={:#x} feature_bits={:#x} (see `HvCapabilities`)",
            p.failure_reason, p.feature_bits
        );
        return STATUS_UNSUCCESSFUL;
    }
    println!("hv: processor probe ok feature_bits={:#x}", p.feature_bits);
    let n = unsafe { KeQueryActiveProcessorCount(core::ptr::null_mut()) } as usize;
    if n == 0 {
        println!("hv: try_start abort: KeQueryActiveProcessorCount returned 0");
        return STATUS_UNSUCCESSFUL;
    }
    println!("hv: allocating per-CPU contexts count={}", n);
    g.lifecycle = HvLifecycle::Starting;
    let st = unsafe { allocate_all_contexts(g, n) };
    if !wdk::nt_success(st) {
        println!("hv: allocate_all_contexts failed status={:#x}", st);
        g.lifecycle = HvLifecycle::Stopped;
        return st;
    }
    println!("hv: VMXON/VMPTRLD on all processors (IPI)...");
    let st = unsafe { virtualize_all_processors(g) };
    if !wdk::nt_success(st) {
        println!("hv: virtualize_all_processors failed status={:#x}, rolling back", st);
        unsafe { rollback_partial_enable(g) };
        unsafe { free_all_contexts(g) };
        g.lifecycle = HvLifecycle::Stopped;
        return st;
    }
    g.lifecycle = HvLifecycle::VmxEnabledPerCpu;
    println!(
        "hv: try_start VMX enabled per-CPU contexts={} lifecycle={}",
        g.contexts.len(),
        lifecycle_name(g.lifecycle)
    );

    if (start_flags & HV_START_FLAG_RUN_MINIMAL_GUEST) != 0 {
        let mut pn = PROCESSOR_NUMBER {
            Group: 0,
            Number: 0,
            Reserved: 0,
        };
        let idx = unsafe { KeGetCurrentProcessorNumberEx(&raw mut pn) } as usize;
        println!(
            "hv: HV_START_FLAG_RUN_MINIMAL_GUEST set, current_cpu_idx={} (of {})",
            idx,
            g.contexts.len()
        );
        if idx < g.contexts.len() {
            match unsafe { crate::hv::vmx_launch::run_minimal_guest_on_current_cpu(g, idx) } {
                Ok(()) => println!("hv: run_minimal_guest_on_current_cpu -> Ok"),
                Err(()) => println!("hv: run_minimal_guest_on_current_cpu -> Err"),
            }
        } else {
            println!("hv: skip minimal guest: cpu index out of range");
        }
    }

    println!("hv: try_start complete -> STATUS_SUCCESS");
    STATUS_SUCCESS
}

/// 有序关闭：IPI `VMXOFF`、释放连续物理页与 EPT。
pub unsafe fn try_stop() -> NTSTATUS {
    init();
    let g = globals();
    println!(
        "hv: try_stop begin lifecycle={} contexts={} monitored_pfns={} ept={} in_flight={}",
        lifecycle_name(g.lifecycle),
        g.contexts.len(),
        g.monitored_pfns.len(),
        if g.ept.is_some() { "yes" } else { "no" },
        g.in_flight.load(Ordering::SeqCst)
    );
    if g.lifecycle == HvLifecycle::Stopped && g.contexts.is_empty() {
        println!("hv: try_stop noop (already Stopped, no contexts)");
        return STATUS_SUCCESS;
    }
    println!("hv: try_stop drain stealth_session / clear monitored PFNs");
    crate::hv::stealth_session::drain_on_stop();
    g.monitored_pfns.clear();
    println!("hv: try_stop VMXOFF + free per-CPU contexts (IPI)");
    unsafe { rollback_partial_enable(g) };
    unsafe { free_all_contexts(g) };
    if let Some(mut e) = g.ept.take() {
        println!("hv: try_stop free EPT bundle");
        unsafe { e.free_all() };
    } else {
        println!("hv: try_stop no EPT bundle to free");
    }
    g.lifecycle = HvLifecycle::Stopped;
    println!("hv: try_stop complete -> STATUS_SUCCESS");
    STATUS_SUCCESS
}

/// 卸载入口：drain in-flight → 回滚 VMX → 释放资源。
pub fn shutdown() {
    init();
    let g = globals();
    println!(
        "hv: shutdown begin lifecycle={} in_flight={}",
        lifecycle_name(g.lifecycle),
        g.in_flight.load(Ordering::SeqCst)
    );
    let irql = unsafe { KeAcquireSpinLockRaiseToDpc(&raw mut g.lock) };
    g.drain = true;
    g.lifecycle = HvLifecycle::Draining;
    unsafe {
        KeReleaseSpinLock(&raw mut g.lock, irql);
    }

    let mut spins: u32 = 0;
    while g.in_flight.load(Ordering::SeqCst) != 0 {
        core::hint::spin_loop();
        spins = spins.wrapping_add(1);
        if (spins & 0xFF_FFFF) == 0 {
            println!(
                "hv: shutdown waiting in_flight={}",
                g.in_flight.load(Ordering::SeqCst)
            );
        }
    }

    println!(
        "hv: shutdown teardown VMX contexts={} monitored_pfns={}",
        g.contexts.len(),
        g.monitored_pfns.len()
    );
    crate::hv::stealth_session::drain_on_stop();
    g.monitored_pfns.clear();
    unsafe { rollback_partial_enable(g) };
    unsafe { free_all_contexts(g) };
    if let Some(mut e) = g.ept.take() {
        println!("hv: shutdown free EPT");
        unsafe { e.free_all() };
    }

    let irql = unsafe { KeAcquireSpinLockRaiseToDpc(&raw mut g.lock) };
    g.lifecycle = HvLifecycle::Stopped;
    g.drain = false;
    unsafe {
        KeReleaseSpinLock(&raw mut g.lock, irql);
    }
    println!("hv: shutdown complete lifecycle=Stopped drain=false");
}

/// `IOCTL_HV_TRANSLATE_VA` / 无痕读写在走物理映射前的共同前提（VMX 已启用）。
pub fn hv_guest_memory_ops_ready() -> bool {
    let g = globals();
    matches!(
        g.lifecycle,
        HvLifecycle::VmxEnabledPerCpu | HvLifecycle::MonitoringActive
    ) && !g.contexts.is_empty()
}

/// 在全局 EPT 中为 **HPA PFN** 立恒等 GPA 叶（与 `stealth_session` / 页表遍历读物理一致）。
pub unsafe fn hv_ensure_ept_identity_pfn(pfn: u64) -> Result<(), ()> {
    let g = globals();
    if g.ept.is_none() {
        let b = match unsafe { crate::hv::ept::build_identity_2m() } {
            Ok(x) => x,
            Err(_) => return Err(()),
        };
        g.ept = Some(b);
    }
    let Some(bundle) = g.ept.as_mut() else {
        return Err(());
    };
    unsafe { crate::hv::ept::ensure_identity_pfn_rwx(bundle, pfn).map_err(|_| ()) }
}
