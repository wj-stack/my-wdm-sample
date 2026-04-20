# Implementation Plan: 教学型 Hypervisor — Guest VM-exit、VMCALL Hypercall 与 EPT 无痕内存访问

**Branch**: `002-guest-vmexit-hypercall` | **Date**: 2026-04-20 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `/specs/002-guest-vmexit-hypercall/spec.md`

**Note**: 由 `/speckit-plan`（speckit.plan）工作流生成；可执行任务列表由后续 `/speckit-tasks` 的 `tasks.md` 产出。

## Summary

在 **001** 已奠定的 VMX/EPT/VM-exit 与 IOCTL 控制面之上，本特性将闭环 **最小 Guest 非根执行（VMLAUNCH/VMRESUME）**、**统一 VM-exit 分发（EPT_VIOLATION / VMCALL / MTF）**、**EPT 页级劫持后的根侧读写与 MTF 单步恢复**，以及 **用户态按 PID+虚拟地址的无痕内存访问**：内核侧将 **VA→GPA（页表遍历，禁用 MmCopyVirtualMemory 等常规 API）** 与 **EPT 权限变更 + hypercall 通路** 串联，对外 **增量扩展 IOCTL**（保持 `shared-contract` 版本化与向后兼容策略，对齐 FR-001）。

## Technical Context

**Language/Version**: Rust（edition **2024**），内核 `no_std`；用户态与 `client` 成员一致。

**Primary Dependencies**: `wdk` 0.4.x、`wdk-sys` 0.5.x、`wdk-alloc`、`wdk-panic`、`wdk-build` 0.5.x（以根工作区与各成员 `Cargo.toml` 为准）；`shared-contract`（IOCTL 与 `CONTRACT_VERSION`）。

**Storage**: 无数据库；沿用可选 **环形 trace**（`AccessEventRecord`）与实现侧 **进行中劫持会话** 的内存结构（见 `data-model.md`）。

**Testing**: `cargo build --workspace` / `cargo test`（用户态与可单元测试逻辑）；内核与 VT-x 行为以 **实验室 VM + WinDbg + `client` IOCTL 脚本** 为主（见 `quickstart.md`）。

**Target Platform**: **x64 Windows**，**Intel VT-x + EPT**；目标 **64 位用户态进程**（规格假设）。

**Project Type**: WDM 内核驱动 + 用户态 CLI + `no_std` 共享契约 crate。

**Performance Goals**: 对齐规格 **SC-005**：端到端 IOCTL 读延迟 **≤ 10 ms**（不含换页）；教学场景下不追求生产级吞吐。

**Constraints**: **不破坏既有 IOCTL 语义**（FR-001）；无痕路径 **禁止** 依赖 **MmCopyVirtualMemory** 等标准跨进程拷贝 API（FR-012）；多 CPU **独立 VMCS/EPT 状态** 与 **卸载前恢复 EPT 权限**（Edge Cases）；大页（2M/1G）VA→GPA 须可诊断处理（用户故事 7）。

**Scale/Scope**: 单特性里程碑；聚焦 **闭环演示** 与可重复实验文档，不交付完整客户机 OS 或 AMD SVM。

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

`.specify/memory/constitution.md` **仍为占位模板**，无已批准正式原则。本阶段采用下列 **规格驱动门禁**：

| Gate | 状态 | 说明 |
|------|------|------|
| G-功能对齐 | **PASS** | 计划覆盖 FR-001～FR-013 与用户故事 1～9；边界与实体见 `data-model.md`、`contracts/README.md`。 |
| G-契约演进 | **PASS** | 新能力经 **新版本 IOCTL/结构体 + `CONTRACT_VERSION`** 增量发布；不 silent 破坏既有码。 |
| G-教学合规 | **PASS** | 文档与代码注释强调 **合法授权/教学用途**；不扩展对抗或商用规避目标（与 Out of Scope 一致）。 |
| G-宪章正式化 | **PENDING** | 待 `/speckit-constitution` 填写真实原则后复审。 |

**Phase 1 后复审**：`research.md` 无残留 NEEDS CLARIFICATION；设计与 `quickstart.md`、contracts 一致。

## Project Structure

### Documentation (this feature)

```text
specs/002-guest-vmexit-hypercall/
├── plan.md              # 本文件
├── research.md          # Phase 0
├── data-model.md        # Phase 1
├── quickstart.md        # Phase 1
├── contracts/           # Phase 1
│   └── README.md
└── tasks.md             # Phase 2：由 /speckit-tasks 生成（非本命令输出）
```

### Source Code (repository root)

```text
Cargo.toml                 # workspace
driver/
├── Cargo.toml
└── src/
    ├── lib.rs             # DriverEntry、IRP、IOCTL 分发
    └── hv/                # VMX/EPT/VM-exit：smp、vmcs、ept、vmexit、hypercall、trace…
        # 002 增量：guest 启动/恢复、EPT 违规+MTF、VA→GPA（页表遍历）、无痕 IOCTL 处理路径
shared-contract/
└── src/lib.rs             # IOCTL 码、结构体、CONTRACT_VERSION（与 contracts 同步）
client/
└── src/
    ├── main.rs
    └── hv_cli.rs          # 新增子命令或参数：PID/VA 读等（实现阶段）
```

**Structure Decision**：延续 **三成员工作区**；002 逻辑主要落在 `driver/src/hv/` 与 `shared-contract`，用户态验证在 `client`。

## Complexity Tracking

> 当前无需要辩解的宪章违规项。

| Violation | Why Needed | Simpler Alternative Rejected Because |
|-----------|------------|-------------------------------------|

## Phase 2（规划边界说明）

本命令在 **Phase 0（research.md）** 与 **Phase 1（data-model、contracts、quickstart、Agent 上下文）** 结束；**`tasks.md`** 由 **`/speckit-tasks`** 生成。
