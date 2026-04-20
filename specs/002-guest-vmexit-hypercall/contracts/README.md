# 接口契约：002-guest-vmexit-hypercall

在 **001 `contracts/README.md`** 已定义的 IOCTL 与 **类 VMCALL ABI** 基础上，本特性 **增量** 定义 **PID + 虚拟地址** 无痕访问所需的控制面。所有布局变更须同步 `shared-contract::CONTRACT_VERSION`。

## 1. 与 001 的关系

- **保留**：`IOCTL_PING` … `IOCTL_HV_INVOKE_HYPERCALL` 及既有结构体语义不变（FR-001）。
- **新增**：下列 IOCTL 使用 **新 function 号（建议从 `0x90A` 起）**，避免与已分配常量冲突。

## 2. 新增 IOCTL（提案名，实现时与 `shared_contract` 对齐）

| 名称 | 方向 | 用途 |
|------|------|------|
| `IOCTL_HV_TRANSLATE_VA` | IN/OUT | 输入 PID + VA，输出 **GPA 页基址 + 页内偏移**（及可选 PTE 标志）；用于调试与分步验证。 |
| `IOCTL_HV_READ_PROCESS_MEMORY` | IN/OUT | 教学用 **无痕读**：PID + VA + 长度 → 输出缓冲；内部组合 **VA→GPA、EPT arm、violation 路径读、MTF**。 |
| `IOCTL_HV_WRITE_PROCESS_MEMORY` | IN/OUT | 同上 **写**（若规格与政策允许启用；默认可 gated）。 |

**缓冲方法**：延续 **METHOD_BUFFERED**；`struct_size` 为首字段，支持未来扩展。

## 3. `HvTranslateVaInput` / `HvTranslateVaOutput`（示意）

**Input**

- `u32 struct_size`
- `u32 flags`（保留）
- `u64 process_id`（或 `HANDLE` 策略二选一，**实现阶段固定一种并文档化**）
- `u64 virtual_address`

**Output**

- `u32 struct_size`
- `u32 status_code`（驱动自定义或 `NTSTATUS` 窄化）
- `u64 gpa_page`（4KiB 对齐的 Guest 物理页基址，或与宿主 EPT 恒等策略一致的「监视用的 PFN」表示）
- `u32 offset_in_page`
- `u32 page_kind`（4K / 2M / 1G）

## 4. `HvProcessMemoryIoctlInput` / Output（无痕读/写）

**Input（共享读/写前缀）**

- `u32 struct_size`
- `u32 flags`（bit0 读，bit1 写，互斥或合法组合由实现固定）
- `u64 process_id`
- `u64 virtual_address`
- `u64 length`（≤ `HV_MAX_PROCESS_MEMORY_BYTES`，实现定义上界）

**Output**

- `u32 struct_size`
- `u32 status_code`
- `u64 bytes_completed`（跨页部分完成时 < 请求长度，对齐 Edge Cases）

**数据载荷**：METHOD_BUFFERED 下，采用 **「固定头 + 变长数据」** 或 **独立输出长度 IOCTL** 二选一；须在实现与 `CONTRACT_VERSION` 注释中写死一种。

## 5. 类 VMCALL ABI（与 001 一致处不重复）

- **002 强调**：在 **EPT violation handler** 内触发的 **对 GPA 的读/写** 与 **`HvInvokeHypercallInput`** 使用 **同一 opcode 空间**（如 read=1, write=2），便于 **IOCTL 代理** 与 **guest `VMCALL`** 共用教学文档。
- **参数校验**：以 **魔数、`struct_size`、GPA/长度边界与实现定义上限** 为准；**不设 GPA 白名单**（与 002 合规前提一致）。若历史代码路径仍暴露 `IOCTL_HV_SET_WHITELIST`，**002 实现可不依赖该项**；由 **VA→GPA 或 EPT 会话** 推导出的访问范围在 **handler 内直接校验**即可。

## 6. 版本化

- 任意结构字段变更 → 递增 **`CONTRACT_VERSION`**（如 `0.2.0` → `0.3.0`）。
- `client` 与 `driver` 须在运行时校验 `struct_size` 与 **兼容范围**。
