# Quickstart：002-guest-vmexit-hypercall 实验环境

## 前置条件

与 `specs/001-vmx-ept-hypervisor/quickstart.md` 相同：**x64 Windows**、**Intel VT-x + EPT**、**WDK + Rust**、**测试签名/测试模式**；建议在 **虚拟机** 中调试。

额外注意：

- **目标进程** 为 **64 位** 用户态进程（规格假设）。
- **Hyper-V** 与其他独占虚拟化栈应已禁用，避免 `HV_FAILURE_HYPERVISOR_PRESENT`。

## 构建

仓库根目录：

```powershell
Set-Location c:\Users\Administrator\Documents\windows-rust-driver-creator\my-wdm-sample
cargo build --workspace
```

## 安装与基线

按仓库 `README.md` 安装并启动驱动；确认 **`hv caps`** / **`hv start`** / **`hv stop`** 与 001 一致仍可用。

## 002 推荐验证顺序（对齐用户故事）

1. **US2 最小 Guest**：`hv start` 后验证 **至少一次 exit reason = 18（VMCALL）**（调试输出或 trace）。
2. **US3 分发**：人为或测试桩触发 **EPT violation / MTF**，确认 **分立 handler 命中计数**。
3. **US4～5**：单页 **清读权限** → violation → **处理 + MTF** → 无无限 fault。
4. **US6**：**guest `VMCALL`** 或 **`hv invoke-hypercall`**（已有代理）对 **合法 GPA** 读写字节。
5. **US7～8**：实现并调用新 IOCTL（`IOCTL_HV_TRANSLATE_VA` → `READ_PROCESS_MEMORY`），对 **notepad 等** 做 **PID+VA** 读；观察目标进程无异常。

**CLI（用户态 `my-wdm-sample-client`）**：`hv translate-va --pid <PID> --va <VA>`；`hv read-process-memory` / `hv write-process-memory` 在 EPT 闭环完成前可能返回 `STATUS_NOT_IMPLEMENTED`（占位）。

## 安全与合规

- 仅在 **授权** 的封闭实验环境操作；本仓库用途为 **教学**，不得用于未授权访问他人数据。
- 无痕路径错误可能导致 **bug check**；请始终 **内核调试** 就绪。
