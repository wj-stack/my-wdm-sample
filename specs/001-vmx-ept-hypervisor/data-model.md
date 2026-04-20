# 数据模型 / 领域对象（001-vmx-ept-hypervisor）

从 `spec.md` 的 Key Entities 与功能需求抽象出的设计侧对象（逻辑名，可与 Rust 模块/结构体逐步对齐）。

## 1. 逻辑处理器上下文（`LogicalProcessorContext`）

| 字段 / 子对象 | 说明 |
|---------------|------|
| `processor_index` | 稳定索引（APIC ID 或内核编号策略二选一，实现阶段固定）。 |
| `vmx_state` | 枚举：`Disabled` → `VmxonPrepared` → `VmcsLoaded` → `NonRootCapable` → `TearingDown`。 |
| `vmxon_region` | 4KiB 对齐、指向物理连续内存的描述符。 |
| `vmcs_region` | 同上，满足架构对齐要求。 |
| `host_stack` | root 模式下 VM-entry 使用的 host RSP 区域（固定大小，防溢出策略在实现注释中说明）。 |
| `ept_pointer` | 指向当前 EPT 根表的 EPTP 值（或惰性构建令牌）。 |
| `last_error` | 最近一次失败的可诊断码（供 IOCTL 查询）。 |

**关系**：N 个实例，N = 在线逻辑处理器数；**不跨 CPU 共享可变 VMCS**。

**校验**：仅允许在 `Disabled` 进入分配路径；`TearingDown` 上禁止新请求。

## 2. 虚拟化控制状态容器（`VirtualizationControlState`）

承载 **VMCS 字段子集** 的宿主视图：host/guest 段选择子、控制字段（pin-based / processor-based / secondary）、VM-exit 控制位（含 **enable MTF**）、CR0/CR4 shadow 与 MSR 位图指针等。

**关系**：每个 `LogicalProcessorContext` 恰好一个活动 VMCS 容器（教学实现可简化为 1:1）。

**校验**：加载/启动前做 **一致性检查**（例如 CR0 fixed0/fixed1、EPT 支持位）。

## 3. 二级地址转换视图（`EptView`）

| 字段 | 说明 |
|------|------|
| `pml4_pfn` | EPT 根物理页帧。 |
| `identity_map_policy` | 初始恒等或宽范围映射策略（教学可大段 identity）。 |
| `active_policies` | 对监控目标页的引用集合（见下）。 |

**关系**：可被多个 LP 共享（只读映射）或每 LP 一份（实现选型在 `research.md` R-004 已倾向 per-LP 独立指针以便实验）；**必须在 `plan.md` 实现阶段二选一并注释**。

## 4. 监控目标页（`MonitoredPage`）

| 字段 | 说明 |
|------|------|
| `host_pfn` | 4KiB 对齐主机物理页号。 |
| `guest_pfn` | 若使用 GPA 视图，则记录对应 GPA；否则与 HPA 教学映射一致。 |
| `trap_reasons` | 读/写/取指 子集。 |
| `shadow_frame` | 可选：指向替代物理页（重定向演示）。 |
| `recovery_mode` | 如 `MtfSingleStep` / `PermanentlyOpen` 等枚举。 |

**关系**：隶属于 `EptView`；与 **根侧关键数据结构** 禁止别名（规格 edge case）：通过 **启动时静态检查** 与 **PFN 黑名单** 拒绝冲突注册。

## 5. 访问事件记录（`AccessEventRecord`）

最小集合（满足 FR-007）：

- `exit_qualification`（或拆解后的 R/W/X、gla_valid 等布尔/枚举）
- `guest_physical_page`（或等价的 GPA 高位线索）
- `monotonic_counter` / `timestamp`（`KeQueryInterruptTime` 等）
- `exit_reason`（冗余但利于教学）

**关系**：由 ring buffer 持有；IOCTL 拉取快照。

## 6. 协同请求（`HypercallRequest`）

| 字段 | 说明 |
|------|------|
| `magic` / `version` | 防误用。 |
| `opcode` | 读 / 写 / 查询能力 等。 |
| `gpa_range` | 起始 GPA + 长度（页对齐校验）。 |
| `payload` | 写操作数据来源描述（指向 guest 缓冲区的约定，见 contracts）。 |

**关系**：在 **VMCALL exit** 处理；授权白名单为 **全局或每会话** 配置对象。

**校验**：边界检查、对齐、**白名单**、速率限制计数器（满足 FR-009 与 P3 压测故事）。

## 状态转换（摘要）

- **驱动生命周期**：`Stopped` → `HardwareProbe` → `ResourcesAllocated` → `VmxEnabledPerCpu` → `MonitoringActive` → `Draining` → `Stopped`。
- **单页策略**：`Inactive` → `Armed`（EPT 权限收紧）→ `HandlingExit` → `Recovering(MtfPending)` → `Armed|Inactive`。

具体转移条件与错误边在实现中通过注释与 `quickstart.md` 实验步骤对齐。
