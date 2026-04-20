# Phase 0 Research: VT-x / EPT Hypervisor 能力（001-vmx-ept-hypervisor）

本文档将 `plan.md` 技术上下文中的待定项收敛为可实施决策，供 Phase 1 设计与实现引用。

## R-001：宿主语言与内核工程栈

- **Decision**：在现有工作区上延续 **Rust（edition 2024）+ Windows 驱动程序套件（WDK）Rust 绑定（`wdk` / `wdk-sys` 等）** 实现内核组件；用户态实验/控制继续使用 **Rust + `windows` crate**（与 `client` 成员对齐）。
- **Rationale**：仓库已具备可编译的 WDM 模板、`shared-contract` 的 IOCTL 契约拆分方式，以及 `panic = abort` 等内核配置；减少第二套构建系统与链接模型风险。
- **Alternatives considered**：纯 C/C++ KMDF/WDM（生态成熟但与当前仓库不一致）；混合 Rust 外壳 + C VMX 例程（可增加边界复杂度，留作后续优化项）。

## R-002：虚拟化形态（根/非根语义）

- **Decision**：采用 **VMX root 作为 hypervisor 执行上下文**，在实验可控前提下将 **绝大多数内核执行流置于 VMX non-root（“guest”）**，在 VM-exit 上进入 root 处理程序；规格中的「访客」在工程上落实为 **non-root 下的处理器视图**（与是否运行独立 Guest OS 映像解耦，以便教学闭环）。
- **Rationale**：与 Intel SDM 术语一致，满足 FR-003/FR-004 对「根侧 / 访客侧视图」的描述；单 Windows 实验机即可验证 VM-exit 与 EPT violation。
- **Alternatives considered**：仅做「部分代码段」切换（难以形成可重复的隔离边界）；引入完整嵌套客户机 OS（超出当前规格范围）。

## R-003：EPT 监控与「影子页 / 重定向」

- **Decision**：以 **4KiB EPT 叶表项** 为粒度，对目标主机物理页（HPA）配置 **读/写/执行权限组合** 触发 **EPT violation**；在 handler 中记录 **guest-physical 线索 + 退出限定符中的访问类型**；演示重定向时切换 **EPT 映射目标** 或 **内存类型/权限** 使 non-root 读到 **替代页帧**；恢复语义优先采用 **清除触发位 + `MONITOR_TRAP_FLAG`（MTF）VM-exit** 在指令边界收回拦截，避免无限重入（满足 FR-008）。
- **Rationale**：与规格中「影子页/重定向」「MTF 等恢复机制」一致，且为常见教学路径。
- **Alternatives considered**：单步调试寄存器陷阱（侵入性更高）；仅打日志不恢复（不满足 FR-008）。

## R-004：多处理器（MP）与生命周期

- **Decision**：**每逻辑处理器** 维护独立的 `VMXON` 区域、`VMCS`、EPT 指针与就绪标志；在 `DriverEntry` 或显式 IOCTL 启动路径上通过 **IPI/DPC** 或 **阶段化 online 回调** 串行化每 CPU 的 VMX enable；卸载时按 **相反顺序** `VMCLEAR` → `VMXOFF` 并释放 per-CPU 结构；任一 CPU 失败则 **全局回滚** 到未启用 VMX 的安全基线（对齐规格 Edge Cases）。
- **Rationale**：直接对应 FR-003 与多 CPU edge case。
- **Alternatives considered**：仅引导处理器启用（无法满足多 CPU 独立状态要求）。

## R-005：与系统已有虚拟化栈冲突

- **Decision**：在启用前通过 **IA32_FEATURE_CONTROL、CPUID、以及 `HV_X64_MSR_*` / 固件策略线索** 做 **best-effort 检测**；若判断已存在 **独占型 hypervisor** 或环境不支持嵌套虚拟化，则 **拒绝进入 VMX** 并返回可读 `NTSTATUS` / 日志（对齐 FR-002 与 edge case）。
- **Rationale**：减少不可诊断蓝屏；符合「失败快速」。
- **Alternatives considered**：尝试抢占（高风险，不符合研究型可控目标）。

## R-006：访客 ↔ 根侧「类 VMCALL」通信

- **Decision**：在 non-root 中通过 **`VMCALL` 指令 + 固定 ABI**（约定寄存器传参或指向 **guest 虚拟地址** 的描述符，由 root 使用 `VmRead`/安全拷贝策略读取）实现协同；根侧在 **basic exit reason = VMCALL** 路径校验 **魔数、版本、操作码、guest 物理/线性范围与白名单**；用户态 **不直接** 发 `VMCALL`，而是通过 **内核 IOCTL + 内核在受控上下文注入/代理** 或 **配合教学用 ring3 映射到 non-root 可执行 stub**（具体落地在 contracts 中固定一种，避免双实现）。
- **Rationale**：满足 FR-009 的授权/边界检查，同时保持「类 VMCALL 语义」可教。
- **Alternatives considered**：仅靠 EPT fault 作为唯一通道（不足以覆盖 P3「主动请求」故事）。

## R-007：观测、日志与测试策略

- **Decision**：默认 **结构化追踪**（`wdk::println!` / 可切换 ring buffer）记录能力自检结果、每 CPU 状态机迁移与 VM-exit 摘要；自动化测试以 **用户态 `client` + IOCTL 探针** 与 **可选内核单元测试（`cfg(test)` 受限）** 为主；深度验证依赖 **虚拟机 + WinDbg + 测试签名** 环境（见 `quickstart.md`）。
- **Rationale**：符合规格「教学/安全研究」假设与 SC-001~SC-004 的可重复实验需求；与仓库现状兼容。
- **Alternatives considered**：HLK 正式认证（非本规格目标）。

## R-008：存储与持久化

- **Decision**：**N/A**（无数据库）；事件样例可选 **环形缓冲驻留内存**，由 IOCTL 导出快照。
- **Rationale**：规格未要求磁盘遥测。
