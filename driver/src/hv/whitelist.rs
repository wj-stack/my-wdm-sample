//! Hypercall 可访问 GPA 白名单范围存储与查找。
#![allow(clippy::deref_addrof)]

use shared_contract::{HV_MAX_WHITELIST_RANGES, HvWhitelistRange};
use wdk_sys::{
    KSPIN_LOCK,
    ntddk::{KeAcquireSpinLockRaiseToDpc, KeInitializeSpinLock, KeReleaseSpinLock},
};

pub struct Whitelist {
    lock: KSPIN_LOCK,
    ranges: [HvWhitelistRange; HV_MAX_WHITELIST_RANGES],
    count: usize,
}

impl Whitelist {
    pub fn new_uninit() -> Self {
        Self {
            lock: unsafe { core::mem::zeroed() },
            ranges: [HvWhitelistRange {
                base_gpa: 0,
                length_bytes: 0,
            }; HV_MAX_WHITELIST_RANGES],
            count: 0,
        }
    }

    pub unsafe fn init_lock(&mut self) {
        unsafe { KeInitializeSpinLock(&raw mut self.lock) };
    }

    pub unsafe fn replace(&mut self, ranges: &[HvWhitelistRange], count: usize) {
        let irql = unsafe { KeAcquireSpinLockRaiseToDpc(&raw mut self.lock) };
        self.count = count.min(HV_MAX_WHITELIST_RANGES);
        self.ranges[..self.count].copy_from_slice(&ranges[..self.count]);
        unsafe { KeReleaseSpinLock(&raw mut self.lock, irql) };
    }

    pub unsafe fn contains_range(&mut self, gpa: u64, len: u64) -> bool {
        let irql = unsafe { KeAcquireSpinLockRaiseToDpc(&raw mut self.lock) };
        let ok = (0..self.count).any(|i| {
            let r = &self.ranges[i];
            let end = r.base_gpa.saturating_add(r.length_bytes);
            gpa >= r.base_gpa && gpa.saturating_add(len) <= end
        });
        unsafe { KeReleaseSpinLock(&raw mut self.lock, irql) };
        ok
    }
}

static mut WL: core::mem::MaybeUninit<Whitelist> = core::mem::MaybeUninit::uninit();
static WL_INIT: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

pub fn whitelist_global() -> &'static mut Whitelist {
    unsafe {
        if !WL_INIT.load(core::sync::atomic::Ordering::Acquire) {
            let mut w = Whitelist::new_uninit();
            w.init_lock();
            (*(&raw mut WL)).write(w);
            WL_INIT.store(true, core::sync::atomic::Ordering::Release);
        }
        (*(&raw mut WL)).assume_init_mut()
    }
}
