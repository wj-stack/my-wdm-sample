# my-wdm-sample

基于 [windows-drivers-rs](https://github.com/microsoft/windows-drivers-rs) 的 **WDM** 工作区示例：内核驱动、用户态 IOCTL 客户端，以及 `no_std` 的 **shared-contract** IOCTL 与结构体定义。驱动在最小 Ping/Echo 能力之上，包含 **Intel VT-x / EPT** 方向的实验性 hypervisor 模块；001 规格见 `specs/001-vmx-ept-hypervisor/`。**002**（Guest VM-exit、hypercall、PID/VA 翻译与无痕 IOCTL 骨架）见 `specs/002-guest-vmexit-hypercall/`；`CONTRACT_VERSION` 在 `shared-contract` 中维护（当前 **0.3.0** 起含 `IOCTL_HV_TRANSLATE_VA` 等增量 IOCTL）。

**许可**：各 crate 的 `Cargo.toml` 中声明（例如 `MIT OR Apache-2.0`）。

---

## 功能概览

| 组件 | 说明 |
|------|------|
| **driver** (`my-wdm-sample-driver`) | WDM：设备对象、符号链接、`METHOD_BUFFERED` IOCTL；hypervisor 相关 IOCTL 与 `hv` 子模块（VMX/EPT 等实验代码）。 |
| **client** (`my-wdm-sample-client`) | 用户态 CLI：`ping` / `echo` / `smoke`，以及 `hv` 子命令（查询能力、启停、页监控、trace 等）。 |
| **shared-contract** | 内核与用户态共用的 IOCTL 码、缓冲区上限与结构体；须与驱动、客户端保持严格一致。 |

设备路径默认值由 `shared_contract::DEVICE_BASENAME` / `USER_DEVICE_PATH` 定义（当前为 `MyWdmSampleTpl`）。若改名，请同时修改驱动中的 `DEVICE_NAME` / `SYMLINK_NAME` 与契约常量。

---

## 仓库结构（节选）

```text
my-wdm-sample/
  Cargo.toml              # workspace（members: driver, client, shared-contract）
  Makefile.toml           # cargo-make：扩展 wdk-build 生成的驱动构建配方
  .cargo/config.toml      # 例如用户态静态 CRT 相关 rustflags
  driver/
    src/lib.rs            # 分发例程与 IOCTL 处理
    src/hv/               # VT-x / EPT 等实验实现
    my_wdm_sample_driver.inx   # INF 源；安装前请补全厂商、硬件 ID 等
  client/src/             # main.rs、hv_cli 等
  shared-contract/src/    # IOCTL 与契约版本 CONTRACT_VERSION
  specs/001-vmx-ept-hypervisor/   # 规格、计划、任务、quickstart
```

---

## 前置条件

- **操作系统**：64 位 Windows（开发与测试机；hypervisor 实验建议在**隔离 VM** 中进行）。
- **硬件/固件**：若运行 `hv` 相关 IOCTL，通常需要 **Intel VT-x** 且在固件中已启用；EPT 等能力以 `hv caps` 查询结果为准。
- **工具链**：按 [windows-drivers-rs 文档](https://github.com/microsoft/windows-drivers-rs) 安装 **Visual Studio Build Tools**、**Windows SDK**、**WDK**（或 EWDK），以及 **Rust stable** 与 `cargo`。
- **签名与风险**：测试环境可使用测试签名或测试模式；hypervisor 代码错误可能导致 **蓝屏或数据损坏**，勿在未隔离的生产环境启用。

---

## 构建

**用户态（不依赖 WDK 完整驱动链时，可先验证 client + shared-contract）：**

```powershell
cargo build -p my-wdm-sample-client
```

**完整工作区**（驱动需本机已正确配置 WDK / `wdk-build`）：

```powershell
cargo build --workspace
```

驱动构建通常还可配合根目录 **`Makefile.toml`** 与 `cargo-make`（由 `wdk-build` 在构建过程中生成/扩展配方），具体任务名以 [windows-drivers-rs](https://github.com/microsoft/windows-drivers-rs) 当前文档为准。产物中的 `.sys` 名称与包名对应（例如 `my_wdm_sample_driver.sys`，以实际输出为准）。

---

## 安装驱动与快速验证

1. 编辑 `driver/my_wdm_sample_driver.inx`（及生成/配套的 INF），补全 **Provider**、**硬件 ID**、显示字符串等。
2. 使用管理员权限，通过 **PNPUTIL**、**devcon** 或你的驱动部署流程安装并启动设备栈。
3. 确认用户态能打开 `\\.\{basename}`（与 `USER_DEVICE_PATH` 一致）。

**用户态 smoke：**

```powershell
cargo run -p my-wdm-sample-client -- smoke
```

**Hypervisor 相关示例（需驱动已加载且硬件/环境允许）：**

```powershell
cargo run -p my-wdm-sample-client -- hv caps
cargo run -p my-wdm-sample-client -- hv start
cargo run -p my-wdm-sample-client -- hv arm-page --host-pfn 16 --guest-pfn 16 --trap-mask 7
cargo run -p my-wdm-sample-client -- hv trace
cargo run -p my-wdm-sample-client -- hv stop
```

更完整的实验顺序与安全提示见 **`specs/001-vmx-ept-hypervisor/quickstart.md`**。

---

## 契约与文档

- **IOCTL 与结构体布局**：`shared-contract` 与 `specs/001-vmx-ept-hypervisor/contracts/README.md` 应对齐；变更时 bump `CONTRACT_VERSION` 并同步驱动/客户端。
- **规格与设计**：`specs/001-vmx-ept-hypervisor/` 下含 spec、plan、tasks、research 等，供功能迭代与代码审查引用。

---

## 使用 cargo-generate 从此类模板新建项目（可选）

若你在维护单独的 **cargo-generate** 模板仓库（例如包含 `nt-minimal-template` 目录的父项目），可在模板根目录执行：

```bash
cargo install cargo-generate --locked
cargo generate --path nt-minimal-template --name my-new-project
```

**注意**：第二个位置参数表示模板**子目录**，项目名须使用 `--name`。生成后按提示配置 **`wdk_repo_path`**（从生成项目的 `driver/` 到 **windows-drivers-rs** 仓库根的相对路径），或直接在生成后的 `driver/Cargo.toml` 中调整 `wdk-*` / `wdk-build` 的 `path`。

模板源中可能含 Liquid 占位符；请勿在**未展开**的模板根目录直接 `cargo build`，应在**生成后的项目目录**中构建。

---

## INF 与版本控制

INF 模板文件名与驱动包名一致（例如 `my_wdm_sample_driver.inx` 对应 `*_driver.sys`）。若模板使用 Liquid，避免在文件名中使用带 `|` 的过滤器，以便在 Windows 上正常纳入 Git。
