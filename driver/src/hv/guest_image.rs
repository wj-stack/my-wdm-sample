//! 最小访客映像：至少包含一条 `VMCALL`（exit reason **18**）。
//!
//! 字节序列与 `specs/002-guest-vmexit-hypercall/data-model.md` 对齐；完整 `VMLAUNCH` 路径在 `vmx`/`vmcs` 中接线。

/// 首次 `VMCALL` 对应的 VM-exit reason（Intel SDM）。
pub const EXPECTED_VMCALL_EXIT_REASON: u32 = 18;

/// x64：`VMCALL`（`0F 01 C1`），后跟 `HLT`（`F4`）作为占位停机。
pub const MINIMAL_GUEST_BYTES: &[u8] = &[0x0F, 0x01, 0xC1, 0xF4];

/// 相对映像基址的入口（单段）。
pub const ENTRY_RIP_OFFSET: u64 = 0;
