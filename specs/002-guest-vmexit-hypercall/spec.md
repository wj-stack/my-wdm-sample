# Feature Specification: 教学型 Hypervisor 子系统 - EPT 无痕内存读取

**Feature Branch**: `002-guest-vmexit-hypercall`  
**Created**: 2026-04-20  
**Status**: Draft  
**Input**: User description: "基于现有 Rust WDM 仓库（windows-drivers-rs / wdk）迭代一个 Hypervisor 子系统，用于教学和研究虚拟化技术（如内存虚拟化、指令拦截）。所有代码仅供学习 Intel VT-x 和 EPT 原理，不得用于违反软件许可或法律的行为。在保留现有 IOCTL 契约的前提下，分阶段实现根模式多 CPU 生命周期、最小可运行 Guest（VMLAUNCH/VMRESUME）、VM-exit 分发、EPT 违规拦截与 VMCALL hypercall、教学用 GPA 读写、EPT 违规后 MTF 单步恢复、工程化交付物，以及教学用用户态请求：用户态按 PID/虚拟地址无痕读取进程内存。"

## User Scenarios & Testing *(mandatory)*

### User Story 1 - 多处理器根模式生命周期（Priority: P1）

教学实验负责人需要在**每个逻辑处理器**上一致地启用与回收硬件辅助虚拟化根模式能力；在卸载时确保资源已释放、不存在重复关闭根模式等危险路径。

**Why this priority**: 若根侧生命周期在多 CPU 上不一致或卸载不安全，后续 Guest 执行与内存拦截均不可靠。

**Independent Test**: 通过“加载—每 CPU 初始化—卸载”的脚本化流程验证；卸载后系统处于可预期基线（无双重释放、无遗漏回收）。

**Acceptance Scenarios**:

1. **Given** 硬件支持 VT-x，**When** 在多 CPU 机器上完成初始化，**Then** 每颗逻辑处理器上的虚拟化启用状态一致。
2. **Given** 组件已加载并完成初始化，**When** 执行卸载，**Then** 每颗逻辑处理器上的回收路径被执行，且不会出现重复的 VMXOFF 操作。
3. **Given** 多次加载/卸载循环，**When** 重复执行完整生命周期，**Then** 资源占用保持稳定，无明显泄漏。

---

### User Story 2 - 最小可运行 Guest 进入非根模式（Priority: P1）

学习者需要为每个逻辑处理器配置合法的虚拟化控制状态，使系统能够**进入非根执行环境**并运行最小访客代码映像；该映像至少执行到一次 VMCALL 指令。

**Why this priority**: 没有可运行的最小 Guest，后续 EPT 拦截与内存读取无法闭环。

**Independent Test**: 启动最小访客映像后，观察到 VMCALL 触发 VM-exit（退出原因 18）。

**Acceptance Scenarios**:

1. **Given** 根模式已就绪，**When** 系统为每个逻辑处理器准备访客执行所需的最小控制状态，**Then** 能够进入非根模式并开始执行访客代码。
2. **Given** 访客映像已配置，**When** 访客执行到 VMCALL 指令，**Then** 系统进入 VM-exit 处理路径，退出原因为 18。
3. **Given** 访客执行被暂停，**When** 系统执行 VMRESUME，**Then** 访客能够恢复执行。

---

### User Story 3 - VM-exit 统一分发（Priority: P2）

研究者希望在发生 VM-exit 时，系统能够读取**退出原因分类**，并分发到对应处理函数：EPT_VIOLATION（拦截内存访问）、VMCALL（处理 hypercall）、MTF（单步恢复）。

**Why this priority**: 统一分发是连接硬件事件与内存拦截功能的核心枢纽。

**Independent Test**: 触发 EPT 违规和 VMCALL，验证各自进入正确的处理函数。

**Acceptance Scenarios**:

1. **Given** 访客触发 EPT 违规，**When** VM-exit 发生，**Then** 分发到 EPT_VIOLATION 处理函数。
2. **Given** 访客执行 VMCALL，**When** VM-exit 发生，**Then** 分发到 VMCALL 处理函数，并解析访客寄存器参数。
3. **Given** MTF 被设置后触发退出，**When** VM-exit 发生，**Then** 分发到 MTF 处理函数。

---

### User Story 4 - EPT 页面劫持与内存读写（Priority: P1）

教学材料需要演示：通过 EPT 权限控制拦截 Guest 对指定物理页面的访问，在 Hypervisor 层完成对目标内存的**读取或写入**，然后恢复执行。目标进程完全无感知。

**Why this priority**: 这是实现“无痕读取”的核心技术机制。

**Independent Test**: 对目标 GPA 页面清除读权限，Guest 访问时触发 EPT 违规，Hypervisor 读取页面内容后恢复权限并继续执行。

**Acceptance Scenarios**:

1. **Given** 目标 GPA 页面的 EPT 读权限被清除，**When** Guest 尝试读取该页，**Then** 触发 EPT 违规，Hypervisor 读取页面内容并返回。
2. **Given** 目标 GPA 页面的 EPT 写权限被清除，**When** Guest 尝试写入该页，**Then** 触发 EPT 违规，Hypervisor 可执行写入操作。
3. **Given** 读写操作完成且权限恢复，**When** Guest 继续执行，**Then** 目标进程无任何异常或感知。

---

### User Story 5 - MTF 单步恢复，避免无限重入（Priority: P2）

当 EPT 违规处理完成并恢复页面权限后，需要单步执行被中断的指令，防止因权限恢复而立即再次触发同一违规，导致无限循环。

**Why this priority**: 没有恢复路径，实验会卡死在拦截循环中。

**Independent Test**: 触发 EPT 违规，处理后设置 MTF 并恢复，验证只执行一条指令后触发 MTF 退出，再清除 MTF 后正常继续。

**Acceptance Scenarios**:

1. **Given** EPT 违规已处理且权限已恢复，**When** 设置 MTF 并执行 VMRESUME，**Then** Guest 执行一条指令后触发 MTF 退出。
2. **Given** MTF 退出发生，**When** 清除 MTF 标志并恢复，**Then** Guest 继续正常执行，不会重复触发同一 EPT 违规。
3. **Given** 连续多次拦截场景，**When** 每次使用 MTF 恢复，**Then** 系统稳定前进，不会无限循环。

---

### User Story 6 - VMCALL Hypercall：GPA 读写（Priority: P1）

系统必须提供 VMCALL 方式的 hypercall，允许根模式对 Guest 物理地址空间执行读/写操作，用于完成 EPT 违规后的实际内存访问。

**Why this priority**: Hypercall 是根模式与 Guest 之间传递内存数据的通道。

**Independent Test**: Guest 发起 VMCALL 读请求，Hypervisor 返回指定 GPA 的内容。

**Acceptance Scenarios**:

1. **Given** hypercall 请求读操作，**When** 参数（GPA、长度）合法，**Then** 返回指定物理内存的内容。
2. **Given** hypercall 请求写操作，**When** 参数合法，**Then** 写入成功并可验证。
3. **Given** 请求参数非法，**When** 处理 hypercall，**Then** 返回明确的错误状态。

---

### User Story 7 - 虚拟地址到 GPA 转换（Priority: P1）

系统需要将用户提供的“进程 PID + 虚拟地址”转换为 Guest 物理地址（GPA），以便 EPT 进行页面劫持。

**Why this priority**: 用户态提供虚拟地址，EPT 操作需要物理地址，转换是必经之路。

**Independent Test**: 给定有效进程和虚拟地址，返回正确的 GPA（页对齐地址 + 偏移）。

**Acceptance Scenarios**:

1. **Given** 有效的进程 PID 和虚拟地址，**When** 执行地址转换，**Then** 返回正确的 GPA。
2. **Given** 进程已退出或地址无效，**When** 执行转换，**Then** 返回明确错误码。
3. **Given** 遇到 2MB 或 1GB 大页，**When** 转换，**Then** 正确处理并返回物理地址。

---

### User Story 8 - 用户态 IOCTL：按 PID/VA 无痕读取进程内存（Priority: P1）

讲师需要演示完整的无痕读取流程：

1. 用户态发起 IOCTL（提供目标进程 PID + 虚拟地址）
2. 驱动将虚拟地址转换为 GPA
3. 驱动通过 hypercall（VMCALL）通知 Hypervisor 修改 EPT 权限，劫持该 GPA 页面
4. Guest（目标进程上下文）下次访问该页面时触发 **EPT Violation**，VM-exit 到 Hypervisor
5. Hypervisor 在根模式下通过 **VMCALL hypercall** 读取物理页面内容
6. Hypervisor 使用 **MTF** 单步恢复，避免无限重入
7. 数据返回给用户态，目标进程完全无感知

**Why this priority**: 这是最终交付的核心功能，实现“无痕读取其他进程内存”的完整闭环。

**Independent Test**: 用户态程序发送 IOCTL 读取某进程（如 notepad.exe）的特定内存地址，返回正确内容，目标进程无异常。

**Acceptance Scenarios**:

1. **Given** 目标进程正在运行且地址有效，**When** 用户态发起读请求，**Then** 系统完成 VA→GPA 转换，通过 VMCALL 触发 EPT 劫持，最终返回正确内存内容。
2. **Given** 目标进程正在运行且地址有效，**When** 用户态发起写请求，**Then** 通过相同路径（EPT 劫持 + VMCALL 写入）完成写入，目标进程随后读取到新值。
3. **Given** 目标进程已退出或地址无效，**When** 发起请求，**Then** 返回明确错误码。
4. **Given** 读取过程中，**When** 目标进程继续正常执行，**Then** 无崩溃、无异常、无 API 调用痕迹。

---

```
用户态 IOCTL (PID + VA)
       │
       ▼
驱动: VA → GPA 转换 (遍历进程页表)
       │
       ▼
驱动: 通过 VMCALL 通知 Hypervisor 劫持该 GPA 页面
       │
       ▼
Hypervisor: 修改 EPT 权限 (清除读/写位)
       │
       ▼
Guest (目标进程) 访问该页面
       │
       ▼
EPT Violation (VM-exit reason 48)
       │
       ▼
Hypervisor: 通过 VMCALL hypercall 读取物理页面
       │
       ▼
Hypervisor: 恢复 EPT 权限 + 设置 MTF
       │
       ▼
VMRESUME (单步执行一条指令)
       │
       ▼
MTF 退出 (reason 7) → 清除 MTF → 正常执行
       │
       ▼
数据返回用户态
```

---

### User Story 9 - 可交付、可重复的工程形态（Priority: P3）

课程维护者希望仓库以**可分阶段构建与测试**的方式组织：安装与版本信息清晰；内核侧可观测输出满足课堂排障。

**Why this priority**: 教学项目的价值高度依赖“他人能否复现”。

**Independent Test**: 新贡献者在干净环境中按文档完成构建、安装与基础验证。

**Acceptance Scenarios**:

1. **Given** 干净的构建环境，**When** 按交付说明构建，**Then** 产物可生成且版本信息可查询。
2. **Given** 组件运行中，**When** 出现关键状态转换或错误，**Then** 有可读的诊断输出用于课堂排障。
3. **Given** 回归测试流程，**When** 执行测试套件中可自动化部分，**Then** 核心逻辑回归可通过。

---

### Edge Cases

- 硬件不支持、固件禁用或与其他虚拟化栈冲突：必须快速失败并给出可读原因。
- 多逻辑处理器部分初始化失败：必须回滚到一致的安全基线。
- 卸载时仍有访客执行或事件未完成：必须有屏障/超时策略。
- 目标进程在地址转换期间退出：必须检测并返回错误。
- 虚拟地址跨页边界：必须处理部分读取，返回实际读取字节数。
- EPT 违规恢复时的 MTF 嵌套事件：必须有防护避免递归处理。
- 高频率访问同一被劫持页面：MTF 机制必须防止无限循环。
- 卸载时仍有 EPT 权限修改：必须恢复所有权限后再执行 VMXOFF。

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: 系统必须在不破坏既有用户态—内核**控制接口契约**的前提下扩展能力。
- **FR-002**: 系统必须支持多逻辑处理器场景下根模式启用与回收的**一致性**：每颗处理器的初始化/清理可独立失败并回滚。
- **FR-003**: 卸载路径必须避免重复的 VMXOFF 操作，并提供可验证的资源释放证据。
- **FR-004**: 系统必须为每个逻辑处理器维护独立的虚拟化控制状态集合。
- **FR-005**: 系统必须能够执行非根执行启动与继续执行流程，使最小访客映像至少执行到一次 VMCALL。
- **FR-006**: 系统必须实现统一的 VM-exit 处理入口，能够读取退出原因，并分发到 EPT_VIOLATION、VMCALL、MTF 等处理函数。
- **FR-007**: 系统必须支持通过 EPT 权限控制拦截 Guest 对指定 GPA 的访问，并在 Hypervisor 层完成读/写操作。
- **FR-008**: 系统必须实现 EPT 违规后的 MTF 单步恢复路径，避免无限重入。
- **FR-009**: 系统必须提供 VMCALL hypercall，支持根模式对 Guest 物理地址空间进行读/写。
- **FR-010**: 系统必须实现虚拟地址到 GPA 的转换：输入进程 PID 和虚拟地址，输出对应的物理地址。
- **FR-011**: 系统必须提供 IOCTL 接口，支持用户态按进程 PID 和虚拟地址读取/写入目标进程内存。
- **FR-012**: 内存读取/写入操作必须不依赖标准 Windows API（如 MmCopyVirtualMemory），通过 EPT 劫持机制完成，实现目标进程无感知。
- **FR-013**: 交付物必须包含：模块化工程组织、特性开关、内核诊断输出、安装说明与版本信息。

### Key Entities

- **逻辑处理器上下文**：每 CPU 的虚拟化启用状态、VMCS 区域、EPT 页表指针。
- **最小访客映像**：用于演示的固定指令序列（包含 VMCALL），大小、对齐、入口点固定。
- **EPT 页表**：四级页表结构（PML4 → PDPT → PD → PT），控制 GPA 到 HPA 的映射与访问权限。
- **EPT 违规信息**：触发地址（GPA）、访问类型（读/写/执行）。
- **Hypercall 请求**：通过 VMCALL 传递，包含操作码（读/写）、GPA、长度、数据缓冲区。
- **IOCTL 请求**：用户态到内核的通信结构，包含目标进程 PID、虚拟地址、长度、读/写标志。

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 在多核机器上，驱动加载/卸载连续 100 次无蓝屏、无资源泄漏。
- **SC-002**: 最小访客实验可在 **≤ 10 分钟** 内完成端到端演示（加载到观察到 VMCALL 退出）。
- **SC-003**: EPT 页面劫持在首次访问时触发违规，触发率 **100%**。
- **SC-004**: MTF 单步恢复连续 **100 次** 重复实验不出现无限重入卡死。
- **SC-005**: 通过 IOCTL 读取目标进程内存，端到端延迟 **≤ 10 毫秒**（不含页面交换）。
- **SC-006**: 目标进程在 1000 次读取操作后无崩溃、无异常、无性能下降。
- **SC-007**: 读取操作不触发任何标准 API 监控（通过对比 ReadProcessMemory 调用链验证）。
- **SC-008**: 新贡献者在文档化路径上可在 **≤ 60 分钟** 内完成构建并跑通最小验证清单。

## Assumptions

- 目标环境为受控教学/研究实验机，实验人员具备合法授权。
- CPU 支持 Intel VT-x 和 EPT（Intel Core 2 Duo 或更新）。
- 系统无其他 hypervisor 占用 VMX（Hyper-V 已禁用）。
- 驱动程序以管理员权限加载。
- 目标进程为 64 位用户态进程。
- 最小访客映像由项目提供固定二进制或汇编片段。

## Out of Scope

- 完整客户操作系统虚拟化（设备模型、中断等）。
- AMD SVM 支持。
- 对抗反虚拟机检测技术。
- 生产环境性能优化。
- 32 位 Guest 或 Host 支持。
- 嵌套虚拟化（运行于其他 hypervisor 之下）。