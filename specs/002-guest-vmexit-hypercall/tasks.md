---
description: "Task list for 002 guest VM-exit, hypercall, EPT stealth memory"
---

# Tasks: 002 Guest VM-exit、VMCALL Hypercall 与 EPT 无痕内存访问

**Input**: Design documents from `C:\Users\Administrator\Documents\windows-rust-driver-creator\my-wdm-sample\specs\002-guest-vmexit-hypercall\`
**Prerequisites**: plan.md (required), spec.md (required for user stories), research.md, data-model.md, contracts/

**Tests**: 规格以实验室 VM + WinDbg + `client` IOCTL 验证为主；未要求单独自动化 TDD 任务，故本列表不含独立「测试阶段」任务。

**Organization**: 任务按用户故事分组；**US3（P2）在实现顺序上置于 US4 之前**，以满足 VM-exit 分发对 EPT/MTF 路径的硬依赖（见 Dependencies）。

## Format: `[ID] [P?] [Story] Description`

- **[P]**: 可并行（不同文件、无未完成依赖）
- **[Story]**: 用户故事标签（US1…US9）
- 描述中须含**确切文件路径**

## Path Conventions

- 工作区根：`Cargo.toml`
- 驱动：`driver/src/lib.rs`、`driver/src/hv/*.rs`
- 契约：`shared-contract/src/lib.rs`
- 用户态：`client/src/main.rs`、`client/src/hv_cli.rs`

---

## Phase 1: Setup (Shared Infrastructure)

**Purpose**: 环境与基线对齐，确认 001 栈可增量扩展

- [x] T001 Verify workspace build with `cargo build --workspace` at repo root `Cargo.toml` per `specs/002-guest-vmexit-hypercall/quickstart.md`
- [x] T002 [P] Audit multi-CPU lifecycle gaps vs FR-002 in `driver/src/hv/smp.rs` and `driver/src/hv/per_cpu.rs`
- [x] T003 [P] Audit IOCTL contract gaps vs `specs/002-guest-vmexit-hypercall/contracts/README.md` in `shared-contract/src/lib.rs`

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: 新 IOCTL/结构体与内核侧会话骨架；完成前不应实现 US7/US8 闭环

**⚠️ CRITICAL**: 契约与 `CONTRACT_VERSION` 必须先落地，再实现 `driver/src/lib.rs` 中新 IOCTL 分支

- [x] T004 Add `IOCTL_HV_TRANSLATE_VA`, `IOCTL_HV_READ_PROCESS_MEMORY`, `IOCTL_HV_WRITE_PROCESS_MEMORY` and `HvTranslateVaInput`/`HvTranslateVaOutput`/`HvProcessMemoryIoctlInput`/output structs in `shared-contract/src/lib.rs` per `specs/002-guest-vmexit-hypercall/contracts/README.md`
- [x] T005 Bump `CONTRACT_VERSION` and document compatibility rules in `shared-contract/src/lib.rs`
- [x] T006 [P] Re-export or import new IOCTL constants for CLI in `client/src/hv_cli.rs`
- [x] T007 Create `StealthMemorySession` state skeleton in new `driver/src/hv/stealth_session.rs` per `specs/002-guest-vmexit-hypercall/data-model.md`
- [x] T008 Register `stealth_session` (and future `va_to_gpa`) in `driver/src/hv/mod.rs`

**Checkpoint**: 契约与模块注册就绪 — 可开始 US1/US2

---

## Phase 3: User Story 1 — 多处理器根模式生命周期 (Priority: P1)

**Goal**: 每逻辑处理器一致的 VMX 根模式启用/回收；卸载无重复 `VMXOFF`、可回滚部分失败

**Independent Test**: 加载—每 CPU 初始化—卸载脚本；多次循环资源稳定（对齐 SC-001）

### Implementation for User Story 1

- [x] T009 [US1] Harden per-CPU init/rollback paths in `driver/src/hv/smp.rs` and `driver/src/hv/vmx.rs`
- [x] T010 [US1] Enforce single `VMXOFF` per CPU on driver unload in `driver/src/hv/smp.rs`
- [x] T011 [US1] Track per-CPU virtualization state in `driver/src/hv/per_cpu.rs` and `driver/src/hv/state.rs`
- [x] T012 [P] [US1] Add diagnostics for partial init failure in `driver/src/hv/caps.rs`

**Checkpoint**: US1 可独立验证生命周期

---

## Phase 4: User Story 2 — 最小可运行 Guest (Priority: P1)

**Goal**: 每 LP 配置合法 VMCS，非根执行最小映像并至少一次 `VMCALL`（exit reason 18）

**Independent Test**: 观察到 exit reason **18**（`specs/002-guest-vmexit-hypercall/spec.md` US2）

### Implementation for User Story 2

- [x] T013 [US2] Add embedded `MinimalGuestImage` bytes and entry metadata in `driver/src/hv/guest_image.rs` and register `pub mod guest_image` in `driver/src/hv/mod.rs`
- [x] T014 [US2] Configure guest VMCS guest-area fields (RIP/segments) in `driver/src/hv/vmcs.rs`
- [x] T015 [US2] Implement `VMLAUNCH`/`VMRESUME` minimal guest loop in `driver/src/hv/vmx.rs`
- [x] T016 [US2] Assert and trace exit reason 18 on first `VMCALL` in `driver/src/hv/vmexit.rs`

**Checkpoint**: US2 可独立演示最小 Guest

---

## Phase 5: User Story 3 — VM-exit 统一分发 (Priority: P2) — 依赖上先于 US4～US6

**Goal**: 统一入口读取 exit reason，分派 `EPT_VIOLATION` / `VMCALL` / `MTF`（FR-006）

**Independent Test**: 分别触发三类退出，命中对应 handler 计数或 trace（`specs/002-guest-vmexit-hypercall/quickstart.md`）

> **Ordering note**: 规格优先级为 P2，但 **必须先于 US4～US6 实现**，否则 EPT/hypercall/MTF 无法接线。

### Implementation for User Story 3

- [x] T017 [US3] Implement unified VM-exit reason dispatcher in `driver/src/hv/vmexit.rs`
- [x] T018 [P] [US3] Route `EXIT_REASON_EPT_VIOLATION` to `handle_ept_violation` in `driver/src/hv/vmexit.rs`
- [x] T019 [P] [US3] Route `EXIT_REASON_VMCALL` to `handle_vmcall` with guest register plumbing in `driver/src/hv/vmexit.rs`
- [x] T020 [US3] Route `EXIT_REASON_MTF` to `apply_mtf_restore` in `driver/src/hv/vmexit.rs`

**Checkpoint**: US3 分发与后续故事解耦测试可用

---

## Phase 6: User Story 4 — EPT 页面劫持与内存读写 (Priority: P1)

**Goal**: 对目标 GPA 页清除读/写权限，在 handler 中完成根侧读/写并恢复（FR-007）

**Independent Test**: 清读权限 → Guest 访问 → violation → Hypervisor 读页内容 → 恢复权限（SC-003）

### Implementation for User Story 4

- [x] T021 [US4] Implement EPT permission strip/restore helpers for GPA pages in `driver/src/hv/ept.rs`
- [x] T022 [US4] Connect EPT violation context to monitored pages in `driver/src/hv/monitored.rs`
- [x] T023 [US4] Perform hypervisor-side GPA content read/write on violation path in `driver/src/hv/vmexit.rs`
- [x] T024 [US4] Record EPT violation events in `driver/src/hv/trace.rs`

**Checkpoint**: US4 单页劫持闭环可测

---

## Phase 7: User Story 5 — MTF 单步恢复 (Priority: P2)

**Goal**: violation 处理后恢复权限 + `MONITOR_TRAP_FLAG`，单步后清除 MTF，防无限重入（FR-008）

**Independent Test**: violation → MTF → 清 MTF 后继续；连续 100 次无卡死（SC-004）

### Implementation for User Story 5

- [x] T025 [US5] Implement MTF recovery state machine in `driver/src/hv/monitored.rs` per `specs/002-guest-vmexit-hypercall/data-model.md`
- [x] T026 [US5] Complete `apply_mtf_restore` coordination with EPT in `driver/src/hv/vmexit.rs`
- [x] T027 [US5] Add reentrancy guard for MTF/EPT nesting in `driver/src/hv/monitored.rs`
- [x] T028 [US5] Clear `MONITOR_TRAP_FLAG` on MTF exit path in `driver/src/hv/vmexit.rs`

**Checkpoint**: US5 与 US4 联合验证通过

---

## Phase 8: User Story 6 — VMCALL Hypercall GPA 读写 (Priority: P1)

**Goal**: `VMCALL` hypercall 对 GPA 受控读/写；与 IOCTL 代理语义一致（FR-009）

**Independent Test**: Guest 或 `IOCTL_HV_INVOKE_HYPERCALL` 对合法 GPA 读写字节

### Implementation for User Story 6

- [x] T029 [US6] Implement GPA read/write hypercall opcodes in `driver/src/hv/hypercall.rs`
- [x] T030 [US6] Align `IOCTL_HV_INVOKE_HYPERCALL` path with guest `VMCALL` ABI in `driver/src/lib.rs`
- [x] T031 [US6] Enforce hypercall validation (magic, length, alignment) in `driver/src/hv/hypercall.rs`

**Checkpoint**: US6 可脱离用户态 PID/VA 单独验证

---

## Phase 9: User Story 7 — 虚拟地址到 GPA (Priority: P1)

**Goal**: `PID` + 用户 VA → GPA 页基 + 页内偏移；支持 4K/2M/1G；不走 `MmCopyVirtualMemory`（FR-010、FR-012）

**Independent Test**: `IOCTL_HV_TRANSLATE_VA` 返回期望 `gpa_page`/`offset_in_page`；无效返回明确状态

### Implementation for User Story 7

- [x] T032 [US7] Create `driver/src/hv/va_to_gpa.rs` with user VA page-table walk
- [x] T033 [US7] Handle 4K/2M/1G page kinds in `driver/src/hv/va_to_gpa.rs`
- [x] T034 [US7] Implement safe process attach/detach for target PID in `driver/src/hv/va_to_gpa.rs`
- [x] T035 [US7] Implement `IOCTL_HV_TRANSLATE_VA` dispatch in `driver/src/lib.rs` calling `driver/src/hv/va_to_gpa.rs`
- [x] T036 [US7] Export `va_to_gpa` module from `driver/src/hv/mod.rs`

**Checkpoint**: US7 可独立 IOCTL 验证

---

## Phase 10: User Story 8 — 用户态 IOCTL 无痕读/写 (Priority: P1)

**Goal**: 端到端 PID+VA → VA→GPA → EPT arm → violation → hypercall → MTF → 用户缓冲（FR-011、流程图）

**Independent Test**: `client` 对运行中进程读/写；目标无异常；错误路径明确（SC-005～SC-007）

### Implementation for User Story 8

- [x] T037 [US8] Orchestrate `StealthMemorySession` end-to-end in `driver/src/hv/stealth_session.rs`
- [x] T038 [US8] Implement `IOCTL_HV_READ_PROCESS_MEMORY` in `driver/src/lib.rs` (VA→GPA, EPT arm, hypercall, MTF, buffered output)
- [x] T039 [US8] Implement `IOCTL_HV_WRITE_PROCESS_MEMORY` in `driver/src/lib.rs` per `specs/002-guest-vmexit-hypercall/contracts/README.md` flags policy
- [x] T040 [US8] On `IOCTL_HV_STOP`, drain sessions and restore all EPT permissions in `driver/src/hv/smp.rs` and `driver/src/hv/stealth_session.rs`
- [x] T041 [US8] Add CLI subcommands for translate/read/write in `client/src/hv_cli.rs`
- [x] T042 [US8] Wire CLI routing in `client/src/main.rs`

**Checkpoint**: US8 为特性完整闭环（MVP+）

---

## Phase 11: User Story 9 — 可交付工程形态 (Priority: P3)

**Goal**: 构建可复现、版本可查、关键路径可诊断（FR-013、SC-008）

**Independent Test**: 新贡献者按文档在干净环境完成构建与最小清单

### Implementation for User Story 9

- [x] T043 [US9] Update root `README.md` with 002 install/build/version and lab safety notes
- [x] T044 [P] [US9] Extend trace/diagnostics for VA/EPT/MTF milestones in `driver/src/hv/trace.rs` (and `shared-contract/src/lib.rs` if record layout changes)
- [x] T045 [US9] Sync `specs/002-guest-vmexit-hypercall/quickstart.md` with final CLI command names

**Checkpoint**: US9 文档与可观测性达标

---

## Phase 12: Polish & Cross-Cutting Concerns

**Purpose**: FR-001 兼容性审计、教学合规注释、整体验收

- [x] T046 Audit FR-001 backward compatibility for new IOCTLs in `driver/src/lib.rs` and `shared-contract/src/lib.rs`
- [x] T047 [P] Add teaching-only authorized-use notes to critical paths in `driver/src/hv/vmexit.rs` and `driver/src/hv/va_to_gpa.rs`
- [ ] T048 Run end-to-end checklist in `specs/002-guest-vmexit-hypercall/quickstart.md` on lab VM with WinDbg

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)**: 无依赖
- **Foundational (Phase 2)**: 依赖 Setup；**阻塞** US7/US8 的契约与会话骨架
- **User Stories**: US1 → US2 → **US3** → US4 → US5 → US6 → US7 → US8 → US9（US3 在顺序上紧接 US2，尽管规格为 P2）
- **Polish (Phase 12)**: 依赖目标用户故事均达到验收所需完成度

### User Story Dependencies

- **US1**: Foundational 后可开始；不依赖其他故事
- **US2**: 依赖 US1（根模式就绪）
- **US3**: 依赖 US2（需可产生 VM-exit）；**阻塞** US4～US6 的接线
- **US4**: 依赖 US3；依赖 US1/US2 的 EPT/VMCS 基线
- **US5**: 依赖 US4（在同一 violation 恢复链上）
- **US6**: 依赖 US3；与 US4 协同（实际读写在 hypercall/violation 路径）
- **US7**: 依赖 Foundational；可与 US4～US6 并行开发至 IOCTL 接线前，但 **T035** 依赖 `shared-contract` 新 IOCTL
- **US8**: 依赖 US4～US7（闭环）
- **US9**: 依赖主要功能路径基本完成

### Parallel Opportunities

- Phase 1 中 T002、T003 可并行
- Phase 2 中 T006 可与 T004～T005 并行（注意最终对齐常量）
- US1 中 T012 可与 T009～T011 并行（不同关注点）
- US3 中 T018、T019 可并行（不同分支）
- US9 中 T044 可与 T043、T045 并行
- Phase 12 中 T047 可与 T046 并行

---

## Parallel Example: User Story 3

```text
并行启动：
- T018 [US3] EPT_VIOLATION 路由 in driver/src/hv/vmexit.rs
- T019 [US3] VMCALL 路由 in driver/src/hv/vmexit.rs
完成后合并 T017/T020 集成。
```

---

## Parallel Example: User Story 7

```text
并行启动：
- T032 [US7] 新建 driver/src/hv/va_to_gpa.rs 骨架
- T034 [US7] 进程 attach 策略 in driver/src/hv/va_to_gpa.rs
串联完成 T033、T035、T036。
```

---

## Implementation Strategy

### MVP First（建议最小可演示）

1. Phase 1 + Phase 2
2. Phase 3（US1）— **STOP**：验证多 CPU 生命周期（SC-001）
3. 下一增量：Phase 4（US2）→ Phase 5（US3）→ …

### 建议完整交付顺序（价值递增）

1. Setup + Foundational
2. US1 → US2 → US3
3. US4 + US5（EPT + MTF）
4. US6（hypercall）
5. US7（VA→GPA）
6. US8（PID/VA IOCTL 闭环）
7. US9 + Polish

### 并行团队策略

- 开发者 A：US1→US2→US3
- 开发者 B：Foundational 后专攻 `shared-contract` + `client` 常量化与 CLI 占位（T004～T006、T041～T042 前期）
- 开发者 C：US7 `va_to_gpa.rs` 与 US4 `ept.rs` 可分工，在 T035/T023 前合并

---

## Notes

- `[P]`：不同文件、无未完成依赖时可并行
- `[US#]`：仅用户故事阶段任务使用；Setup/Foundational/Polish 不加 Story 标签
- 每行任务含路径，便于 `/speckit-implement` 逐条执行
- **格式校验**：本文件全部任务行均为 `- [ ] Tnnn ...` 且含文件路径；用户故事任务均含 `[USn]` 标签
