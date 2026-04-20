# Implementation Plan: VT-x/EPT 内存隔离与监控研究型 Hypervisor 能力

**Branch**: `001-vmx-ept-hypervisor` | **Date**: 2026-04-20 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `/specs/001-vmx-ept-hypervisor/spec.md`

**Note**: 由 `/speckit-plan`（speckit.plan）工作流生成；任务拆解见后续 `/speckit-tasks` 的 `tasks.md`。

## Summary

在现有 **Rust + WDK WDM** 工作区上，将驱动扩展为具备 **Intel VMX 根模式、VMCS 管理、EPT 页表与 VM-exit 处理** 的研究型组件：对指定物理页产生 **EPT violation** 以验证监控闭环，支持 **影子映射/重定向** 与 **MTF 等恢复路径**，并通过 **类 VMCALL 协议 + IOCTL 控制面** 完成访客协同与授权。交付保持 **分阶段教学注释**（对齐 FR-010 与规格中的步骤拆解）。

## Technical Context

**Language/Version**: Rust（edition **2024**），内核 `no_std`；用户态工具链与 `client` 成员一致。

**Primary Dependencies**: `wdk` / `wdk-sys` / `wdk-alloc` / `wdk-panic` / `wdk-build`（版本以根工作区 `Cargo.toml` 与各成员为准）；`shared-contract`（IOCTL 与契约版本）。

**Storage**: 无持久化数据库；可选 **内存环形缓冲** 保存 `AccessEventRecord`，经 IOCTL 导出。

**Testing**: `cargo build` / `cargo test`（用户态与 `cfg(test)` 可达部分）；内核行为以 **VM + WinDbg + 演示脚本** 为主（见 `quickstart.md`）。

**Target Platform**: **x64 Windows**，**Intel 64 + VT-x + EPT**；其他架构不在范围内。

**Project Type**: 内核模式驱动（WDM）+ 用户态 CLI 客户端 + 共享契约 crate。

**Performance Goals**: 与规格 SC-002 一致——教学压测下事件计数可验证、处理路径在人类可感知时间内完成；不设生产级 SLA。

**Constraints**: 测试签名/实验室环境；**失败快速** 与可读错误路径；与已存在虚拟化栈 **冲突检测**；多 CPU **独立初始化与回滚**；卸载 **drain** 避免 UAF。

**Scale/Scope**: 单特性里程碑；核心为 **单页（可扩展到少量页）** 监控与 **受控 hypercall**；不交付完整嵌套虚拟化产品。

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

`.specify/memory/constitution.md` **仍为未填写的模板**，无已批准的可执行原则文本。本阶段采用以下 **规格驱动门禁**（与宪章占位不冲突）：

| Gate | 状态 | 说明 |
|------|------|------|
| G-功能对齐 | **PASS** | 计划覆盖 FR-001～FR-010 与 P1～P3 用户故事；细节见 `data-model.md` 与 `contracts/README.md`。 |
| G-安全最小化 | **PASS** | 默认白名单/拒绝写；冲突检测与卸载屏障在 `research.md` 与数据模型中明确。 |
| G-可教性 | **PASS** | 里程碑分阶段与注释要求在 Summary/Research 中重申。 |
| G-宪章正式化 | **PENDING** | 待 `/speckit-constitution` 填写真实原则后，在下一轮 plan 复审中对照更新。 |

**Phase 1 后复审**：设计产物（数据模型、契约、quickstart）与上表一致，**无新增未解决冲突**。

## Project Structure

### Documentation (this feature)

```text
specs/001-vmx-ept-hypervisor/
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
├── build.rs
├── my_wdm_sample_driver.inx
└── src/
    ├── lib.rs             # DriverEntry、IRP 分发、hypervisor IOCTL 分发
    └── hv/                # VMX/EPT：`caps` `state` `per_cpu` `vmx` `vmcs` `smp` `ept` `vmexit` `trace` `monitored` `whitelist` `hypercall`
client/
├── Cargo.toml
└── src/
    ├── main.rs            # IOCTL CLI（含 `hv` 子命令）
    └── hv_cli.rs          # hypervisor IOCTL 封装
shared-contract/
├── Cargo.toml
└── src/
    └── lib.rs             # IOCTL 码、结构体、版本常量（与 contracts 对齐）
```

**Structure Decision**：延续仓库既定 **三成员工作区**（`driver` / `client` / `shared-contract`）；VMX/EPT 实现以 `driver/src/` 下新增模块文件（如 `vmx.rs`、`ept.rs`、`vmexit.rs` —— 名称实现阶段确定）为主，避免破坏现有最小 WDM 模板的可加载性直到特性开关打开。

## Complexity Tracking

> 当前无宪章原则性违规需辩解项；本表留空。

| Violation | Why Needed | Simpler Alternative Rejected Because |
|-----------|------------|-------------------------------------|

## Phase 2（规划边界说明）

本命令在 **Phase 0（research.md）** 与 **Phase 1（data-model、contracts、quickstart、Agent 上下文）** 结束；**可执行任务列表** 由 **`/speckit-tasks`** 根据本计划与规格生成 `tasks.md`，不在此步骤自动写入。
