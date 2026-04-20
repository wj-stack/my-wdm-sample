# 数据模型 / 领域对象（002-guest-vmexit-hypercall）

在 **001 `data-model.md`** 的实体之外，002 新增或强化的逻辑对象（名称可与 Rust 结构体逐步对齐）。

## 1. 最小访客映像（`MinimalGuestImage`）

| 字段 | 说明 |
|------|------|
| `bytes` | 固定指令字节序列（至少含 **`VMCALL`**），对象内对齐满足架构要求。 |
| `entry_rip` | 相对入口偏移（若映像单段可恒为 0）。 |
| `expected_vmexit` | 教学断言：首次 `VMCALL` 对应 exit reason **18**。 |

**关系**：由 **每逻辑处理器** 或 **全局教学模板** 引用一次；加载到 **guest 可执行 GPA**（与 EPT 恒等映射策略一致）。

**校验**：启动前校验 **RIP 合法** 与 **页可执行**。

## 2. VM-exit 分派记录（`VmExitDispatch`）

| 字段 | 说明 |
|------|------|
| `exit_reason` | 原始 32 位 reason（如 18 / 37 / 48）。 |
| `handler` | 逻辑函数指针或枚举分支标识。 |

**关系**：单入口读取 VMCS → 分派；可选写入 trace。

## 3. EPT 违规上下文（`EptViolationContext`）

| 字段 | 说明 |
|------|------|
| `gpa` | 违规 Guest 物理地址（或页对齐基址，依实现与 CPU qualification）。 |
| `access` | 读/写/取指分类（来自 exit qualification）。 |
| `associated_session` | 可选：关联到「无痕 IOCTL」会话，用于完成后填回用户缓冲。 |

**关系**：与 **`MonitoredPage` / EPT 视图** 交互；处理完毕进入 **恢复状态机**。

## 4. MTF 恢复状态机（`MtfRecovery`）

| 字段 | 说明 |
|------|------|
| `phase` | 如 `ExpectMtfAfterPermRestore`。 |
| `reentrancy_guard` | 计数或标志，防止 MTF/EPT 嵌套失控（Edge Cases）。 |

**转移**：`EptViolationContext` 处理完成 → 设 MTF → `VMRESUME` → MTF exit → 清 MTF → 正常继续。

## 5. 地址转换请求（`VaToGpaRequest`）

| 字段 | 说明 |
|------|------|
| `pid` | 目标进程 ID（内核解释方式与 `EPROCESS` 查找策略实现绑定）。 |
| `virtual_address` | 用户态虚拟地址（可非页对齐）。 |
| `length` | 请求字节数（跨页时规格要求返回实际读写字节数）。 |

**输出**：`page_base_gpa` / `offset_in_page` / `valid_bytes` 或 **统一错误码**。

**校验**：进程存在性、地址模式、大页路径；目标退出竞态检测。

## 6. 无痕内存会话（`StealthMemorySession` / 教学名）

| 字段 | 说明 |
|------|------|
| `request` | `VaToGpaRequest` 快照。 |
| `gpa_page` | 当前劫持的 GPA 页。 |
| `buffer` | 内核侧临时缓冲或用户 IOCTL 输出映射描述（METHOD_BUFFERED 时为系统缓冲）。 |
| `state` | `Armed` / `AwaitingFault` / `InHandler` / `MtfPending` / `Completed` / `Error`。 |

**关系**：一次 IOCTL 可对应一个会话对象；高并发下需 **每调用序列化** 或使用 **队列**（实现阶段简化可选）。

## 7. IOCTL 契约视图（`PidVaIoctl`）

见 `contracts/README.md`：输入/输出结构体、`struct_size`、** NTSTATUS 风格状态域**、最大长度限制。

## 状态转换（摘要）

- **无痕读**：`UserIoctl` → `ResolveVa` → `ArmEpt` →（目标访问）→ `EptExit` → `HypercallRead` → `Restore+Mtf` → `CompleteIoctl`。
- **异常**：任一步失败 → **尽力恢复 EPT 全权限** → 返回错误码。
