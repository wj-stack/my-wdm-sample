# Quickstart：001-vmx-ept-hypervisor 实验环境

## 前置条件

- **主机**：64 位 Windows（实验室 VM 或物理机），BIOS 中启用 **Intel VT-x**；目标 CPU 支持 **EPT**（Nehalem 及以后常见）。
- **工具链**：已安装 **Visual Studio Build Tools**、**Windows 11/10 SDK**、**WDK**，以及仓库 README 要求的 **Rust stable** 与 `cargo`。
- **签名**：测试环境使用 **测试模式** 或 **测试证书签名** 驱动包；勿在生产机启用未审计 hypervisor 实验。
- **调试**：建议 **虚拟机 + 内核调试（WinDbg / KDNET）**，以便 VM-exit 风暴或早期 bug 时仍可中断。

## 构建

在仓库根目录：

```powershell
cargo build --workspace
```

驱动产物路径随 `wdk-build` 配置变化，常见为 `target\debug\my_wdm_sample_driver.sys`（以实际 `cargo build -p my-wdm-sample-driver` 输出为准）。

## 安装与 smoke

1. 以管理员打开终端，按项目 `README.md` 使用 **PNPUTIL** 或 **devcon** 安装/启动驱动（具体命令以仓库文档为准）。
2. 运行用户态客户端：

```powershell
cargo run -p my-wdm-sample-client -- smoke
```

用户态示例子命令（`cargo run -p my-wdm-sample-client --`）：

```powershell
cargo run -p my-wdm-sample-client -- hv caps
cargo run -p my-wdm-sample-client -- hv start
cargo run -p my-wdm-sample-client -- hv arm-page --host-pfn 16 --guest-pfn 16 --trap-mask 7
cargo run -p my-wdm-sample-client -- hv trace
cargo run -p my-wdm-sample-client -- hv stop
```

## 推荐实验顺序（对齐规格用户故事）

1. **P1**：`IOCTL_HV_QUERY_CAPS` → `IOCTL_HV_START` → 稳定运行 → `IOCTL_HV_STOP`，观察调试输出与卸载后系统行为。
2. **P2**：`IOCTL_HV_ARM_PAGE` → 在配合模块中触发读写 → `IOCTL_HV_GET_TRACE` 验证事件计数与字段。
3. **P3**：在授权白名单下执行 hypercall 读/写序列；再发送越权范围验证拒绝码。

## 安全提示

- 仅在 **合法授权** 的隔离环境运行；错误实现可能导致 **立即蓝屏** 或 **数据损坏**。
- 若检测到 **已存在其他 hypervisor** 或固件锁定，驱动应拒绝启用（见 `research.md` R-005）。
