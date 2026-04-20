---

description: "Task list for VT-x/EPT hypervisor capability (001-vmx-ept-hypervisor)"
---

# Tasks: VT-x/EPT 内存隔离与监控研究型 Hypervisor 能力

**Input**: Design documents from `/specs/001-vmx-ept-hypervisor/`

**Prerequisites**: `specs/001-vmx-ept-hypervisor/plan.md`, `specs/001-vmx-ept-hypervisor/spec.md`, `specs/001-vmx-ept-hypervisor/research.md`, `specs/001-vmx-ept-hypervisor/data-model.md`, `specs/001-vmx-ept-hypervisor/contracts/`, `specs/001-vmx-ept-hypervisor/quickstart.md`

**Tests**: 规格未强制 TDD；验收以 `quickstart.md` 与规格 Independent Test 为准，本列表**不包含**独立自动化测试文件任务。

**Organization**: 按用户故事（P1→P3）分阶段，便于独立实现与验证。

## Format: `[ID] [P?] [Story] Description`

- **[P]**: 可在无未完成任务依赖的前提下并行（不同文件）
- **[Story]**: 用户故事阶段任务使用 `[US1]` / `[US2]` / `[US3]`
- 描述中必须包含确切仓库相对路径

## Path Conventions

- 内核与契约：`driver/src/`、`shared-contract/src/`
- 用户态：`client/src/`
- 规格文档：`specs/001-vmx-ept-hypervisor/`

---

## Phase 1: Setup（共享骨架）

**Purpose**: 在不破坏现有 WDM 最小驱动可加载性的前提下建立 hypervisor 代码骨架与 IOCTL 契约桩。

- [x] T001 [P] Create `driver/src/hv/mod.rs` plus submodule files `driver/src/hv/caps.rs`, `driver/src/hv/state.rs`, `driver/src/hv/per_cpu.rs`, `driver/src/hv/vmx.rs`, `driver/src/hv/vmcs.rs`, `driver/src/hv/smp.rs`, `driver/src/hv/ept.rs`, `driver/src/hv/vmexit.rs`, `driver/src/hv/trace.rs`, `driver/src/hv/monitored.rs`, `driver/src/hv/whitelist.rs`, `driver/src/hv/hypercall.rs` (stub `//!` docs only) and add `mod hv;` plus minimal `use` wiring from `driver/src/lib.rs`
- [x] T002 [P] Add `IOCTL_HV_QUERY_CAPS`, `IOCTL_HV_START`, `IOCTL_HV_STOP` and `#[repr(C)]` structs (`HvCapabilities`, start/stop input/output layouts) to `shared-contract/src/lib.rs` matching `specs/001-vmx-ept-hypervisor/contracts/README.md`
- [x] T003 Add new `hv` CLI subcommand group in `client/src/main.rs` (or new `client/src/hv_cli.rs` included from `client/src/main.rs`) calling the new IOCTL codes from `shared-contract/src/lib.rs` with `STATUS_NOT_IMPLEMENTED`-equivalent handling until driver completes

---

## Phase 2: Foundational（阻塞所有用户故事）

**Purpose**: 全局/每 CPU 状态机、能力探测、卸载屏障；完成前不得进入 VMXON 高风险路径。

**⚠️ CRITICAL**: Phase 3+ 依赖本阶段完成。

- [x] T004 Implement `hv::caps::probe_processor` and `fill_capabilities` (CPUID, `IA32_FEATURE_CONTROL`, VMX/EPT feature MSRs, failure reason codes) in `driver/src/hv/caps.rs`
- [x] T005 Implement third-party hypervisor / firmware conflict checks per `specs/001-vmx-ept-hypervisor/research.md` in `driver/src/hv/caps.rs` (same file, separate helpers)
- [x] T006 Implement `PerCpuVmxContext` allocation, zeroing, and free helpers in `driver/src/hv/per_cpu.rs` using `wdk-sys` / `wdk` alloc patterns consistent with `driver/src/lib.rs`
- [x] T007 Implement global `HypervisorGlobals` (lifecycle enum, spinlock/mutex choice documented) in `driver/src/hv/state.rs`
- [x] T008 Implement cross-CPU work skeleton (`KeGenericCallDpc` or equivalent documented approach) in `driver/src/hv/smp.rs` for later per-logical-processor VMX entry
- [x] T009 Route `driver_unload` in `driver/src/lib.rs` to `hv::shutdown()` in `driver/src/hv/state.rs` that verifies safe teardown ordering (placeholder until VMXOFF exists)
- [x] T010 Implement teardown refcount / drain flag for in-flight handlers to prevent UAF on unload in `driver/src/hv/state.rs` per `specs/001-vmx-ept-hypervisor/spec.md` Edge Cases

**Checkpoint**: 能力探测与全局状态可编译链接；卸载路径可调用（即使尚为桩实现）。

---

## Phase 3: User Story 1 — 建立可验证的虚拟化控制链路（Priority: P1）🎯 MVP

**Goal**: 硬件自检、`IOCTL_HV_START`/`STOP` 驱动的 VMXON/VMCS 最小闭环，多 CPU 回滚与干净卸载。

**Independent Test**: 按 `specs/001-vmx-ept-hypervisor/spec.md` User Story 1：加载 → 自检 → 进入根相关状态 → 卸载，无残留崩溃（见 `specs/001-vmx-ept-hypervisor/quickstart.md`）。

### Implementation for User Story 1

- [x] T011 [US1] Implement CR0/CR4 fixed-bits adjustment and VMXE enable sequence in `driver/src/hv/vmx.rs`
- [x] T012 [US1] Implement VMXON region lifecycle (`__vmx_on` / `__vmx_off` wrappers with safety comments) in `driver/src/hv/vmx.rs`
- [x] T013 [US1] Implement VMCS region init (`__vmx_vmclear`, `__vmx_vmptrld`) in `driver/src/hv/vmcs.rs`
- [x] T014 [US1] Program minimal VMCS controls and host/guest rip/rsp placeholders for a controlled entry/exit stub in `driver/src/hv/vmcs.rs`
- [x] T015 [US1] Implement `virtualize_all_processors` and `rollback_partial_enable` orchestration in `driver/src/hv/smp.rs` using contexts from `driver/src/hv/per_cpu.rs`
- [x] T016 [US1] Complete `IOCTL_HV_QUERY_CAPS` path in `driver/src/lib.rs` `dispatch_device_control` filling `HvCapabilities` from `driver/src/hv/caps.rs`
- [x] T017 [US1] Complete `IOCTL_HV_START` and `IOCTL_HV_STOP` paths in `driver/src/lib.rs` integrating `driver/src/hv/state.rs`, `driver/src/hv/smp.rs`, and `driver/src/hv/vmx.rs`
- [x] T018 [US1] Add milestone US1 teaching `//!` documentation in `driver/src/hv/mod.rs` referencing acceptance scenarios in `specs/001-vmx-ept-hypervisor/spec.md`
- [x] T019 [US1] Implement working `my-wdm-sample-client hv caps|start|stop` flows in `client/src/main.rs` (and `client/src/hv_cli.rs` if used) against `shared-contract/src/lib.rs`

**Checkpoint**: MVP——仅 US1 即可在实验机上完成规格化演示闭环。

---

## Phase 4: User Story 2 — 指定物理页监控与事件（Priority: P2）

**Goal**: EPT 页表、EPT violation 统一入口、事件环形缓冲、影子映射与 MTF 恢复。

**Independent Test**: 不依赖 VMCALL 主动通道，访客（non-root）内存访问触发事件并可读 trace（`specs/001-vmx-ept-hypervisor/spec.md` User Story 2）。

### Implementation for User Story 2

- [x] T020 [US2] Build 4-level EPT paging structures and PFN helpers in `driver/src/hv/ept.rs`
- [x] T021 [US2] Implement GPA→HPA identity mapping policy for instructional memory window in `driver/src/hv/ept.rs`
- [x] T022 [US2] Program `EPT_POINTER` into active VMCS in `driver/src/hv/vmcs.rs` when hypervisor enables EPT-backed execution
- [x] T023 [US2] Implement VM-exit demux with `EPT_VIOLATION` handling path in `driver/src/hv/vmexit.rs`
- [x] T024 [P] [US2] Implement `AccessEventRecord` ring buffer in `driver/src/hv/trace.rs`
- [x] T025 [P] [US2] Implement monitored page registry and PFN overlap / hypervisor self-alias guards in `driver/src/hv/monitored.rs` per `specs/001-vmx-ept-hypervisor/data-model.md`
- [x] T026 [US2] Add `IOCTL_HV_ARM_PAGE`, `IOCTL_HV_DISARM_PAGE`, `IOCTL_HV_GET_TRACE` definitions to `shared-contract/src/lib.rs` and handle them in `driver/src/lib.rs`
- [x] T027 [US2] Apply/remove EPT leaf permissions for armed pages and optional shadow PFN remapping in `driver/src/hv/ept.rs` coordinated from `driver/src/hv/monitored.rs`
- [x] T028 [US2] Implement MTF-based single-step restore path after violation handling in `driver/src/hv/vmexit.rs` to avoid infinite re-entry (FR-008)
- [x] T029 [US2] Extend `client/src/main.rs` with `hv arm-page|disarm|trace` subcommands using structs from `shared-contract/src/lib.rs`
- [x] T030 [US2] Add teaching comments for EPT exit flow and recovery policy in `driver/src/hv/vmexit.rs` referencing `specs/001-vmx-ept-hypervisor/spec.md` User Story 2

**Checkpoint**: US1+US2 可独立验证；US2 不依赖 US3。

---

## Phase 5: User Story 3 — 类 VMCALL 协同（Priority: P3）

**Goal**: VMCALL 退出解析、白名单 GPA、授权读写、可选 IOCTL 代理与速率上限。

**Independent Test**: 符合协议的读/写成功，越权拒绝可区分；高负载下行为可观测（`specs/001-vmx-ept-hypervisor/spec.md` User Story 3 / SC-003）。

### Implementation for User Story 3

- [x] T031 [US3] Implement whitelist range storage and lookup in `driver/src/hv/whitelist.rs` consumed by hypercall validation
- [x] T032 [US3] Implement root-side hypercall opcode handlers with GPA bounds checks in `driver/src/hv/hypercall.rs` per `specs/001-vmx-ept-hypervisor/contracts/README.md`
- [x] T033 [US3] Dispatch basic-exit `VMCALL` in `driver/src/hv/vmexit.rs` to `driver/src/hv/hypercall.rs` using guest GPR snapshot conventions documented in-module
- [x] T034 [US3] Add `IOCTL_HV_SET_WHITELIST` structs and IOCTL code to `shared-contract/src/lib.rs` and implement parsing in `driver/src/lib.rs`
- [x] T035 [US3] Add optional `IOCTL_HV_INVOKE_HYPERCALL` (or document single chosen teaching path) shim in `driver/src/lib.rs` and `shared-contract/src/lib.rs` per `specs/001-vmx-ept-hypervisor/contracts/README.md` single-source rule
- [x] T036 [US3] Add simple rate limit / saturation counters with logging in `driver/src/hv/hypercall.rs` for repeated guest协同
- [x] T037 [US3] Extend `client/src/main.rs` with `hv whitelist|hypercall-proxy` (names may match final IOCTL) for lab demos using `shared-contract/src/lib.rs`
- [x] T038 [US3] Document opcode / NTSTATUS mapping for协同请求 in module docs in `driver/src/hv/hypercall.rs` aligning with SC-003 expectations

**Checkpoint**: 三个用户故事均可独立演示。

---

## Phase 6: Polish & Cross-Cutting Concerns

**Purpose**: 文档、契约版本、静态分析、人工验收。

- [x] T039 [P] Update lab steps and IOCTL examples in `specs/001-vmx-ept-hypervisor/quickstart.md` to match final CLI flags in `client/src/main.rs`
- [x] T040 [P] Refresh module/file name references under `driver/src/hv/` in `specs/001-vmx-ept-hypervisor/plan.md` **Project Structure** section if they diverge during implementation
- [x] T041 Bump `CONTRACT_VERSION` constant and add comment summary of IOCTL layout changes in `shared-contract/src/lib.rs`
- [x] T042 Normalize `NTSTATUS` returns and buffer size validation for all hypervisor IOCTL branches in `driver/src/lib.rs`
- [x] T043 Run `cargo fmt --all` and `cargo clippy --workspace --all-targets` from repository root `Cargo.toml` and fix issues touching `driver/`, `client/`, `shared-contract/`
- [x] T044 Execute manual validation checklist from `specs/001-vmx-ept-hypervisor/quickstart.md` on a lab VM (caps → start → arm/trace smoke → stop)

---

## Dependencies & Execution Order

### Phase Dependencies

- **Phase 1**: 无前置；T003 建议在 T002 之后以便导入契约常量。
- **Phase 2**: 依赖 Phase 1 文件存在；阻塞所有用户故事。
- **Phase 3 (US1)**: 依赖 Phase 2；无其它故事前置。
- **Phase 4 (US2)**: 依赖 Phase 3（需要稳定 VMCS/EPT 指针挂接点）；逻辑上可不依赖 US3。
- **Phase 5 (US3)**: 依赖 Phase 3；建议在有 VM-exit 基础设施后开发（通常 Phase 4 的 `driver/src/hv/vmexit.rs` 已存在）。
- **Phase 6**: 依赖计划交付的用户故事完成度。

### User Story Dependencies

- **US1 (P1)**: Phase 2 完成后即可；MVP 范围。
- **US2 (P2)**: Phase 2 + US1 VMX/VMCS 路径可用后实施；与 US3 并行度取决于团队，但 **vmexit** 基础建议先行。
- **US3 (P3)**: 依赖 VM-exit 分发（`driver/src/hv/vmexit.rs`）；与 US2 共享该文件时需协调合并冲突。

### Within Each User Story

- US1：`vmx`/`vmcs` 先于 IOCTL 完整语义；`smp` 编排依赖 `per_cpu` 与 `state`。
- US2：`ept` 与 `vmcs` EPTP 编程先于 `vmexit`  violation 处理；`monitored` 与 `trace` 可并行（T024/T025）。
- US3：`whitelist` 先于 `hypercall` 业务；`vmexit` VMCALL 分发最后串联。

### Parallel Opportunities

- **Phase 1**: T001 与 T002 可并行。
- **Phase 4**: T024 与 T025 可并行（`trace.rs` vs `monitored.rs`）。
- **Phase 6**: T039 与 T040 可并行。

---

## Parallel Example: User Story 2

```text
# 在 T022 完成后并行启动：
- T024 [P] [US2] 在 driver/src/hv/trace.rs 实现环形缓冲
- T025 [P] [US2] 在 driver/src/hv/monitored.rs 实现注册表与别名检查

# 随后串行：
- T026 [US2] 在 driver/src/lib.rs 与 shared-contract/src/lib.rs 打通 IOCTL
```

---

## Implementation Strategy

### MVP First（仅 User Story 1）

1. 完成 Phase 1 → Phase 2  
2. 完成 Phase 3（US1）  
3. **停止并验证**：`quickstart.md` 中 caps/start/stop 与 WinDbg 观察  
4. 再进入 US2/US3  

### Incremental Delivery

1. Setup + Foundational → 全局安全桩就绪  
2. +US1 → 虚拟化控制链路 MVP  
3. +US2 → 监控闭环与 MTF 恢复  
4. +US3 → 主动协同与白名单  
5. Polish → 契约版本与文档冻结  

### Parallel Team Strategy

- 开发者 A：US1 `driver/src/hv/vmx.rs` / `driver/src/hv/vmcs.rs`  
- 开发者 B：Phase 2 `driver/src/hv/caps.rs` / `driver/src/hv/per_cpu.rs`（需先约定类型）  
- 开发者 C：`client/src/main.rs` 与 `shared-contract/src/lib.rs` 契约对齐（注意与 A/B 合并顺序）  

---

## Notes

- 所有任务描述均含路径；用户故事阶段任务均含 `[USn]`。  
- 不在此列表中的性能调优应让位于教学可读性与安全默认（白名单拒绝）。  
- 合并 `driver/src/hv/vmexit.rs` 时优先保持单出口 demux 结构，减少故事间冲突。
