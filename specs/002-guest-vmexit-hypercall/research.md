# Phase 0 Research: Guest VM-exit、Hypercall 与 EPT 无痕内存（002-guest-vmexit-hypercall）

将 `plan.md` 技术上下文中的决策与教学习惯用法固定下来，供 Phase 1 契约与实现引用。

## R-001：在现有栈上扩展而非分叉

- **Decision**：在 **001 已实现的 VMX 启用、EPT、VM-exit 分发骨架、IOCTL 控制面** 上实现 002；新增代码以 **模块增量** 为主（`hv/ept`、`hv/vmexit`、`hv/hypercall` 等延伸）。
- **Rationale**：满足 FR-001 与仓库一致性；减少重复 VMXON/VMCS 逻辑。
- **Alternatives considered**：并行第二套 hypervisor 栈（维护成本过高）。

## R-002：「Guest」在教学工程中的指代

- **Decision**：**Guest** 指 **VMX non-root 视图下的处理器执行上下文**；最小「访客映像」为 **项目中固定嵌入的字节序列**（含至少一条 `VMCALL`），由 **VMLAUNCH/VMRESUME** 驱动到退出原因 18（`VMCALL`）。
- **Rationale**：与规格用户故事 2、FR-005 一致，无需完整 Guest OS。
- **Alternatives considered**：加载独立 PE 映像（可后续增强，非 P1 阻塞）。

## R-003：VM-exit 分发表与退出原因

- **Decision**：在统一入口读取 **VM-exit reason**，`match` 分派到 **`EPT_VIOLATION`（48）**、**`VMCALL`（18）**、**`MTF`（37）** 等处理函数；未识别原因计数并可选 trace（对齐 FR-006 与用户故事 3）。
- **Rationale**：与 Intel SDM 编号一致，便于教学对照。
- **Alternatives considered**：单一大函数链（可读性差）。

## R-004：EPT 劫持 → 根侧访问 → MTF 恢复

- **Decision**：对目标 **GPA 页** 清除读/或写权限，使目标上下文访问时产生 **EPT violation**；在 handler 中完成 **物理页内容读/写**（经 **VMCALL hypercall ABI 或等效根侧映射读写路径**），然后 **恢复权限**，并 **置位 `MONITOR_TRAP_FLAG`**，下一次 exit 为 **MTF**，清除 MTF 后继续，避免同指令无限 fault（FR-007、FR-008、用户故事 4～5）。
- **Rationale**：标准教学路径；与 001 research 中 MTF 策略一致。
- **Alternatives considered**：不设 MTF 仅恢复权限（易无限重入，规格已排除）。

## R-005：Hypercall（VMCALL）在闭环中的作用

- **Decision**：**Guest/协同路径** 使用 **`VMCALL` + 固定寄存器 ABI**（魔数、`opcode`、GPA、长度等，沿用/细化 `contracts`）；**根侧**在 exit reason 18 中解析并执行 **对 GPA 的受控读/写**，参数合法性以 **ABI 约定为准**（魔数、对齐、长度上限等），**不引入单独的白名单机制**——项目前提是 **合法授权的教学/研究用途**（FR-009、用户故事 6）。**IOCTL_HV_INVOKE_HYPERCALL** 继续作为 **用户态探针/教学代理**，与真实 guest `VMCALL` **语义对齐**，避免两套无关协议。
- **Rationale**：规格要求 hypercall 完成 EPT 后的实际访问；代理便于无 guest 汇编时的测试。
- **Alternatives considered**：仅 IOCTL 无 guest `VMCALL`（无法满足 FR-005/用户故事 2、6 的并存演示）。

## R-006：VA→GPA（PID + 虚拟地址）

- **Decision**：在内核中 **附着到目标进程地址空间上下文**（如 `KeStackAttachProcess` / 等效安全模式），对 **用户模式虚拟地址** 执行 **软件页表遍历**（PML4→PDPT→PD→PT），解析 **4K 与大页（2M/1G）**；输出 **页内物理基址 + 页内偏移**；无效或进程退出返回 **明确 NTSTATUS/驱动自定义状态**（FR-010、用户故事 7）。
- **Rationale**：避免 MmCopyVirtualMemory，满足 FR-012 与「无痕」叙述的技术约束。
- **Alternatives considered**：依赖分页 API 暴露的单次查询（可能不符合「不走标准拷贝链」的教学证明目标）。

## R-007：用户态 IOCTL（PID/VA 无痕读/写）

- **Decision**：**新增 IOCTL**（函数号 **0x90A+**，见 `contracts/README.md`）携带 **PID、VA、长度、读写标志**；内核执行 **VA→GPA** → ** Arm 该 GPA 对应 EPT 权限**（或与现有 `IOCTL_HV_ARM_PAGE` 组合的规则在 contracts 中写死）→ **等待/驱动 guest 侧访问或协作路径触发 violation** → **hypercall 完成搬运** → **MTF 恢复** → 将数据 **拷贝回 IOCTL 输出缓冲**。
- **Rationale**：对齐用户故事 8 流程图与 SC-005/SC-006。
- **Alternatives considered**：仅暴露 GPA IOCTL（用户态无法独立完成 PID/VA 闭环）。

## R-008：卸载与一致性

- **Decision**：`IOCTL_HV_STOP` 路径 **撤销全部 EPT 权限篡改**、**drain** 未完成 fault/MFT 序列，再 VMXOFF；每 CPU **仅一次 VMXOFF**（FR-003）。参见 Edge Cases。
- **Rationale**：防卸载后宿主页不可访问或双重 VMXOFF。
- **Alternatives considered**：无屏障强制卸载（违反安全基线）。

## R-009：测试与可观测性

- **Decision**：沿用 **结构化日志 + trace IOCTL**；002 增加的 **关键状态**（VA 转换失败原因、EPT arm、MTF 次数）纳入 **可选 trace 字段扩展**（在 `shared-contract` 与 `data-model` 中版本化）。
- **Rationale**：支撑 SC-002、SC-008 与课堂排障（FR-013）。
