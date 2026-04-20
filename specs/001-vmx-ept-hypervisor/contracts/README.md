# 接口契约：001-vmx-ept-hypervisor

本目录描述 **用户态 ↔ 内核** 与 **non-root ↔ root（类 VMCALL）** 的协议边界。 IOCTL 数值与结构布局应与 `shared-contract` 中常量同步演进。

## 1. 用户态 IOCTL（控制面）

在现有 `IOCTL_PING` / `IOCTL_ECHO` 之外增量定义（函数号占位，实现时写入 `shared_contract`）：

| 名称 | 方向 | 用途 |
|------|------|------|
| `IOCTL_HV_QUERY_CAPS` | OUT | 返回 `HvCapabilities`：VMX/EPT/VPID/UNRESTRICTED_GUEST 等布尔标志与失败原因枚举。 |
| `IOCTL_HV_START` | IN | 请求分配并 **按 CPU 启用** VMX；输入含 flags（嵌套检测策略、是否仅自检）。 |
| `IOCTL_HV_STOP` | — | **有序关闭**：drain in-flight exit，VMXOFF，释放。 |
| `IOCTL_HV_ARM_PAGE` | IN | 注册 `MonitoredPage`（HPA/GPA、trap 掩码、是否启用 shadow）。 |
| `IOCTL_HV_DISARM_PAGE` | IN | 解除监控。 |
| `IOCTL_HV_GET_TRACE` | OUT | 返回环形缓冲中最近 N 条 `AccessEventRecord`。 |
| `IOCTL_HV_SET_WHITELIST` | IN | 配置 hypercall 可访问 GPA 范围列表（教学默认空 = 拒绝写）。 |

**缓冲方法**：默认延续 **METHOD_BUFFERED** 以降低 WDM 模板复杂度；大于阈值的 trace 可分页 IOCTL（实现阶段决定）。

### 1.1 `HvCapabilities`（示意布局）

- `u32 struct_size`
- `u32 feature_bits`（位域语义在头文件中文档化）
- `u32 failure_reason`（自检失败子码）
- `u16 processor_count`
- 保留对齐

## 2. 类 VMCALL 协同帧（guest 发起）

**寄存器 ABI（64 位，固定为教学契约）**：

| 寄存器 | 含义 |
|--------|------|
| `RAX` | 魔数 `0x48595F43414C4C`（`HY_CALL` ASCII 填充到 8 字节，实现时以常量为准） |
| `RBX` | `opcode`（读=1，写=2，探针=3，…） |
| `RCX` | GPA 基址（4KiB 对齐） |
| `RDX` | 长度（字节，必须为 4K 倍数且 ≤ 实现定义上限） |
| `R8` | guest 线性缓冲区（仅对某些 opcode；否则 0） |
| `R9` | 会话/句柄 cookie（由内核先前通过 IOCTL 注入或映射） |

**结果**：使用 **`RAX` 返回 `NTSTATUS` 风格结果码**（实现可选用窄化 `u64`），`RBX` 可携带读写字节数扩展。

**失败语义**：魔数/版本/op 不合法 → **固定错误码**；越权 GPA → **可区分拒绝码**（对齐 SC-003）。

**与规格对齐**：用户态不直接执行 `VMCALL`；教学路径为 **内核提供的映射 stub 或内核代理 IOCTL** 之一，**实现阶段在 `plan.md` 中勾选单一来源**，避免双协议。

## 3. 版本化

- IOCTL 结构与 `HypercallRequest` 布局变更时递增 `shared_contract::CONTRACT_VERSION` 并在 `quickstart.md` 记录迁移注记。
