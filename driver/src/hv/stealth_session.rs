//! 无痕内存 IOCTL 会话状态机（教学名 `StealthMemorySession`）。
//!
//! 闭环组合：VA→GPA（`va_to_gpa`）→ 恒等 GPA 视作 HPA 映射读/写（`MmMapIoSpace`）；EPT/MTF 路径在 `vmexit`/`monitored` 中扩展。

use shared_contract::{
    HV_TRANSLATE_OK, HV_PROCESS_MEM_MAP_FAILED, HV_PROCESS_MEM_OK, HV_PROCESS_MEM_TRANSLATE_FAILED,
    HvProcessMemoryIoctlInput, HvProcessMemoryIoctlOutput, HvTranslateVaOutput,
};
use wdk_sys::{PHYSICAL_ADDRESS, SIZE_T};
use wdk_sys::ntddk::{MmMapIoSpace, MmUnmapIoSpace};

use crate::hv::va_to_gpa;

const PAGE_SIZE: u64 = 4096;
const PAGE_MASK: u64 = !(PAGE_SIZE - 1);

unsafe fn map_phys_page(pa: u64) -> Option<*mut u8> {
    let aligned = pa & PAGE_MASK;
    let phys = PHYSICAL_ADDRESS {
        QuadPart: aligned as i64,
    };
    let va = unsafe { MmMapIoSpace(phys, PAGE_SIZE as SIZE_T, 0) };
    if va.is_null() {
        None
    } else {
        Some(va.cast::<u8>())
    }
}

unsafe fn unmap_phys(va: *mut u8) {
    if !va.is_null() {
        unsafe { MmUnmapIoSpace(va.cast(), PAGE_SIZE as SIZE_T) };
    }
}

/// `data-model.md` 状态。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StealthSessionState {
    Idle,
    Armed,
    AwaitingFault,
    InHandler,
    MtfPending,
    Completed,
    Error,
}

/// 单次 IOCTL 对应的会话（实现阶段可序列化为单全局会话）。
#[derive(Clone, Copy, Debug)]
pub struct StealthMemorySession {
    pub request: HvProcessMemoryIoctlInput,
    pub gpa_page: u64,
    pub state: StealthSessionState,
}

impl StealthMemorySession {
    pub const fn new(req: HvProcessMemoryIoctlInput) -> Self {
        Self {
            request: req,
            gpa_page: 0,
            state: StealthSessionState::Idle,
        }
    }

    pub fn reset(&mut self) {
        self.gpa_page = 0;
        self.state = StealthSessionState::Idle;
    }
}

/// 教学路径：翻译后对 **GPA 恒等对应的物理页** 映射读入 `out_payload`（不含 IOCTL 固定头）。
pub unsafe fn read_process_memory_into(
    inp: &HvProcessMemoryIoctlInput,
    out_payload: &mut [u8],
) -> HvProcessMemoryIoctlOutput {
    if inp.length == 0 || inp.length > out_payload.len() as u64 {
        return HvProcessMemoryIoctlOutput {
            struct_size: core::mem::size_of::<HvProcessMemoryIoctlOutput>() as u32,
            status_code: HV_PROCESS_MEM_TRANSLATE_FAILED,
            bytes_completed: 0,
        };
    }
    let tr: HvTranslateVaOutput = unsafe {
        va_to_gpa::translate_user_va_to_gpa(inp.process_id, inp.virtual_address)
    };
    if tr.status_code != HV_TRANSLATE_OK {
        return HvProcessMemoryIoctlOutput {
            struct_size: core::mem::size_of::<HvProcessMemoryIoctlOutput>() as u32,
            status_code: HV_PROCESS_MEM_TRANSLATE_FAILED,
            bytes_completed: 0,
        };
    }
    let first_pa = tr.gpa_page + tr.offset_in_page as u64;
    let mut done: u64 = 0;
    while done < inp.length {
        let page_base = (first_pa + done) & PAGE_MASK;
        let off_in_page = ((first_pa + done) - page_base) as usize;
        let chunk = ((PAGE_SIZE as usize) - off_in_page).min((inp.length - done) as usize);
        let Some(m) = (unsafe { map_phys_page(page_base) }) else {
            return HvProcessMemoryIoctlOutput {
                struct_size: core::mem::size_of::<HvProcessMemoryIoctlOutput>() as u32,
                status_code: HV_PROCESS_MEM_MAP_FAILED,
                bytes_completed: done,
            };
        };
        unsafe {
            core::ptr::copy_nonoverlapping(
                m.add(off_in_page),
                out_payload.as_mut_ptr().add(done as usize),
                chunk,
            );
        }
        unsafe { unmap_phys(m) };
        done += chunk as u64;
    }
    HvProcessMemoryIoctlOutput {
        struct_size: core::mem::size_of::<HvProcessMemoryIoctlOutput>() as u32,
        status_code: HV_PROCESS_MEM_OK,
        bytes_completed: inp.length,
    }
}

/// 教学路径：翻译后对物理页映射写入（输入缓冲在固定头之后）。
pub unsafe fn write_process_memory_from(
    inp: &HvProcessMemoryIoctlInput,
    in_payload: &[u8],
) -> HvProcessMemoryIoctlOutput {
    if inp.length == 0 || inp.length > in_payload.len() as u64 {
        return HvProcessMemoryIoctlOutput {
            struct_size: core::mem::size_of::<HvProcessMemoryIoctlOutput>() as u32,
            status_code: HV_PROCESS_MEM_TRANSLATE_FAILED,
            bytes_completed: 0,
        };
    }
    let tr = unsafe { va_to_gpa::translate_user_va_to_gpa(inp.process_id, inp.virtual_address) };
    if tr.status_code != HV_TRANSLATE_OK {
        return HvProcessMemoryIoctlOutput {
            struct_size: core::mem::size_of::<HvProcessMemoryIoctlOutput>() as u32,
            status_code: HV_PROCESS_MEM_TRANSLATE_FAILED,
            bytes_completed: 0,
        };
    }
    let first_pa = tr.gpa_page + tr.offset_in_page as u64;
    let mut done: u64 = 0;
    while done < inp.length {
        let page_base = (first_pa + done) & PAGE_MASK;
        let off_in_page = ((first_pa + done) - page_base) as usize;
        let chunk = ((PAGE_SIZE as usize) - off_in_page).min((inp.length - done) as usize);
        let Some(m) = (unsafe { map_phys_page(page_base) }) else {
            return HvProcessMemoryIoctlOutput {
                struct_size: core::mem::size_of::<HvProcessMemoryIoctlOutput>() as u32,
                status_code: HV_PROCESS_MEM_MAP_FAILED,
                bytes_completed: done,
            };
        };
        unsafe {
            core::ptr::copy_nonoverlapping(
                in_payload.as_ptr().add(done as usize),
                m.add(off_in_page),
                chunk,
            );
        }
        unsafe { unmap_phys(m) };
        done += chunk as u64;
    }
    HvProcessMemoryIoctlOutput {
        struct_size: core::mem::size_of::<HvProcessMemoryIoctlOutput>() as u32,
        status_code: HV_PROCESS_MEM_OK,
        bytes_completed: inp.length,
    }
}

/// 组合会话：从 Idle 进入 Completed（单 IOCTL 快照）。
pub fn run_session_read(
    inp: &HvProcessMemoryIoctlInput,
    out_payload: &mut [u8],
) -> (StealthMemorySession, HvProcessMemoryIoctlOutput) {
    let mut s = StealthMemorySession::new(*inp);
    let out = unsafe { read_process_memory_into(inp, out_payload) };
    s.state = StealthSessionState::Completed;
    s.gpa_page = 0;
    (s, out)
}

/// `IOCTL_HV_STOP` 屏障：释放无痕会话占位（完整 EPT 恢复与 `monitored` 联动在后续任务接线）。
pub fn drain_on_stop() {}
