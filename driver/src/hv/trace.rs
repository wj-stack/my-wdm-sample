//! `AccessEventRecord` 环形缓冲：由 VM-exit 路径写入，经 IOCTL 导出快照。
#![allow(clippy::deref_addrof)]

use shared_contract::AccessEventRecord;
use wdk_sys::{
    KSPIN_LOCK,
    ntddk::{
        KeAcquireSpinLockRaiseToDpc, KeInitializeSpinLock, KeQueryUnbiasedInterruptTime,
        KeReleaseSpinLock,
    },
};

const TRACE_CAP: usize = 256;

const ZERO: AccessEventRecord = AccessEventRecord {
    exit_reason: 0,
    exit_qualification: 0,
    guest_physical_pfn: 0,
    timestamp: 0,
};

pub struct TraceRing {
    lock: KSPIN_LOCK,
    buf: [AccessEventRecord; TRACE_CAP],
    head: usize,
    len: usize,
    dropped: u32,
}

impl TraceRing {
    pub fn new_uninit_lock() -> Self {
        Self {
            lock: unsafe { core::mem::zeroed() },
            buf: [ZERO; TRACE_CAP],
            head: 0,
            len: 0,
            dropped: 0,
        }
    }

    pub unsafe fn init_lock(&mut self) {
        unsafe { KeInitializeSpinLock(&raw mut self.lock) };
    }

    pub unsafe fn push(&mut self, mut r: AccessEventRecord) {
        let irql = unsafe { KeAcquireSpinLockRaiseToDpc(&raw mut self.lock) };
        r.timestamp = unsafe { KeQueryUnbiasedInterruptTime() };
        let tail = (self.head + self.len) % TRACE_CAP;
        if self.len < TRACE_CAP {
            self.buf[tail] = r;
            self.len += 1;
        } else {
            self.buf[self.head] = r;
            self.head = (self.head + 1) % TRACE_CAP;
            self.dropped = self.dropped.saturating_add(1);
        }
        unsafe { KeReleaseSpinLock(&raw mut self.lock, irql) };
    }

    /// 复制最近 `min(len, out.len())` 条（从旧到新）。
    pub unsafe fn copy_out(&mut self, out: &mut [AccessEventRecord]) -> (usize, u32) {
        let irql = unsafe { KeAcquireSpinLockRaiseToDpc(&raw mut self.lock) };
        let n = self.len.min(out.len());
        let start = (self.head + self.len + TRACE_CAP - n) % TRACE_CAP;
        for (i, slot) in out.iter_mut().enumerate().take(n) {
            *slot = self.buf[(start + i) % TRACE_CAP];
        }
        let dropped = self.dropped;
        unsafe { KeReleaseSpinLock(&raw mut self.lock, irql) };
        (n, dropped)
    }
}

static mut TRACE: core::mem::MaybeUninit<TraceRing> = core::mem::MaybeUninit::uninit();
static TRACE_INIT: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// 里程碑：`exit_reason` 高字节 `0xFF` 表示非硬件 VM-exit 的诊断记录（VA/EPT/MTF 等）。
pub fn push_milestone(kind: u32, detail: u64, guest_pfn: u64) {
    let r = AccessEventRecord {
        exit_reason: 0xFF00_0000 | (kind & 0xFFFF),
        exit_qualification: detail,
        guest_physical_pfn: guest_pfn,
        timestamp: 0,
    };
    unsafe { trace_global().push(r) };
}

pub fn trace_global() -> &'static mut TraceRing {
    unsafe {
        if !TRACE_INIT.load(core::sync::atomic::Ordering::Acquire) {
            let mut t = TraceRing::new_uninit_lock();
            t.init_lock();
            (*(&raw mut TRACE)).write(t);
            TRACE_INIT.store(true, core::sync::atomic::Ordering::Release);
        }
        (*(&raw mut TRACE)).assume_init_mut()
    }
}
