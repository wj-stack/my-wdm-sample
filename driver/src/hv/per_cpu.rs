//! 每逻辑处理器 VMX 上下文：`VMXON`/`VMCS` 区域、宿主栈与就绪标志的分配与释放。

use wdk_sys::{
    LARGE_INTEGER, PVOID, SIZE_T,
    ntddk::{MmAllocateContiguousMemory, MmFreeContiguousMemory, MmGetPhysicalAddress},
};

use crate::hv::caps::vmx_basic_revision;

const PAGE_SIZE: usize = 4096;
const HOST_STACK_SIZE: usize = 16 * 1024;

/// 单逻辑处理器的 VMX 资源（4KiB 对齐连续物理页）。
pub struct PerCpuVmxContext {
    pub vmxon_va: *mut u8,
    pub vmxon_pa: u64,
    pub vmcs_va: *mut u8,
    pub vmcs_pa: u64,
    pub host_stack_va: *mut u8,
    pub host_stack_top: u64,
    pub vmxon_ok: bool,
    pub vmcs_loaded: bool,
}

impl PerCpuVmxContext {
    pub const fn empty() -> Self {
        Self {
            vmxon_va: core::ptr::null_mut(),
            vmxon_pa: 0,
            vmcs_va: core::ptr::null_mut(),
            vmcs_pa: 0,
            host_stack_va: core::ptr::null_mut(),
            host_stack_top: 0,
            vmxon_ok: false,
            vmcs_loaded: false,
        }
    }
}

fn highest_address_any() -> LARGE_INTEGER {
    LARGE_INTEGER { QuadPart: -1 }
}

/// 分配并写入 VMXON/VMCS 修订字段；失败时返回 `STATUS_INSUFFICIENT_RESOURCES` 等。
pub unsafe fn allocate_context() -> Result<PerCpuVmxContext, wdk_sys::NTSTATUS> {
    use wdk_sys::STATUS_INSUFFICIENT_RESOURCES;

    let mut high = highest_address_any();
    let vmxon_va = unsafe { MmAllocateContiguousMemory(PAGE_SIZE as SIZE_T, high).cast::<u8>() };
    if vmxon_va.is_null() {
        return Err(STATUS_INSUFFICIENT_RESOURCES);
    }
    high = highest_address_any();
    let vmcs_va = unsafe { MmAllocateContiguousMemory(PAGE_SIZE as SIZE_T, high).cast::<u8>() };
    if vmcs_va.is_null() {
        unsafe { MmFreeContiguousMemory(vmxon_va.cast()) };
        return Err(STATUS_INSUFFICIENT_RESOURCES);
    }
    high = highest_address_any();
    let host_stack_va =
        unsafe { MmAllocateContiguousMemory(HOST_STACK_SIZE as SIZE_T, high).cast::<u8>() };
    if host_stack_va.is_null() {
        unsafe {
            MmFreeContiguousMemory(vmxon_va.cast());
            MmFreeContiguousMemory(vmcs_va.cast());
        }
        return Err(STATUS_INSUFFICIENT_RESOURCES);
    }

    let rev = vmx_basic_revision();
    unsafe {
        vmxon_va.cast::<u32>().write(rev);
        vmcs_va.cast::<u32>().write(rev);
        core::ptr::write_bytes(vmxon_va.add(4), 0, PAGE_SIZE - 4);
        core::ptr::write_bytes(vmcs_va.add(4), 0, PAGE_SIZE - 4);
    }

    let vmxon_pa = physical_address(vmxon_va.cast());
    let vmcs_pa = physical_address(vmcs_va.cast());
    let host_stack_top = unsafe { host_stack_va.add(HOST_STACK_SIZE) } as u64;

    Ok(PerCpuVmxContext {
        vmxon_va,
        vmxon_pa,
        vmcs_va,
        vmcs_pa,
        host_stack_va,
        host_stack_top,
        vmxon_ok: false,
        vmcs_loaded: false,
    })
}

pub unsafe fn free_context(ctx: &mut PerCpuVmxContext) {
    if !ctx.host_stack_va.is_null() {
        unsafe { MmFreeContiguousMemory(ctx.host_stack_va.cast()) };
        ctx.host_stack_va = core::ptr::null_mut();
    }
    if !ctx.vmcs_va.is_null() {
        unsafe { MmFreeContiguousMemory(ctx.vmcs_va.cast()) };
        ctx.vmcs_va = core::ptr::null_mut();
    }
    if !ctx.vmxon_va.is_null() {
        unsafe { MmFreeContiguousMemory(ctx.vmxon_va.cast()) };
        ctx.vmxon_va = core::ptr::null_mut();
    }
    ctx.vmxon_pa = 0;
    ctx.vmcs_pa = 0;
    ctx.host_stack_top = 0;
    ctx.vmxon_ok = false;
    ctx.vmcs_loaded = false;
}

fn physical_address(va: PVOID) -> u64 {
    let pa = unsafe { MmGetPhysicalAddress(va) };
    unsafe { pa.QuadPart as u64 }
}
