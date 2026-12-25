# 安全政策

## 支持版本

| 版本 | 是否支持 |
| --- | --- |
| `0.1.x` | 是 |

## 漏洞上报

请**不要**在公开 Issue 中披露安全漏洞，尤其是以下类别：

- `src/hid.rs`、`src/usbreset.rs` 或 `src/device/io.rs` 中 Win32 `unsafe` FFI 代码的内存安全问题或未定义行为（UB）。
- 协议帧解析漏洞导致的越界访问、不可信设备响应引发 panic，或意外改写设备状态（如误写 VID/PID）。
- 供应链或 CI 工作流暴露风险。

请通过代码托管平台的私密漏洞上报通道（例如 GitHub Security Advisories）进行报告，并尽可能包含：

1. 受影响版本/提交哈希及目标操作系统与架构。
2. 最小复现步骤（优先提供 `--features mock` 下的可运行测试用例）。
3. 潜在影响评估（panic/DoS、内存安全、非预期 HID 指令等）。

维护者将在收到报告后 7 天内尽量确认并协调修复，再进行公开披露。

## 安全模型与边界

- **零闭源二进制**：`msdk-rs` **不**内置、不加载也不执行任何厂商闭源 DLL。生产构建仅在 Windows 下绑定标准系统库封装（`windows-sys = "0.61"`）；启用 `--features mock` 时零 OS 依赖。
- **物理与控制台访问边界**：操控 USB HID 硬件需要本地主机访问权限。Windows 下以共享访问模式（`FILE_SHARE_READ | FILE_SHARE_WRITE`）打开厂商自定义集合（`usagePage = 0xFFA0`、`usage = 1`），拥有相应系统权限的其他本地进程可并发访问同一设备。
- **`unsafe` 隔离与可信计算基（TCB）**：公开 API 零 `unsafe`。全部 `unsafe` Win32 FFI 调用（SetupAPI、HidD/HidP、OVERLAPPED I/O、`CancelIoEx`、cfgmgr32 重枚举、线程优先级设置）严格限定于 `src/hid.rs`、`src/usbreset.rs` 与 `src/device/io.rs`，并统一登记在 [`verification/tcb.toml`](verification/tcb.toml)。工作区 lint 强制开启 `unsafe_op_in_unsafe_fn = "deny"`、`undocumented_unsafe_blocks = "deny"` 与 `multiple_unsafe_ops_per_block = "deny"`。
- **不可信设备输入**：所有 65 字节 feature report 响应均执行显式长度校验与无 panic 切片访问，配置帧写入统一走可失败接口（`protocol::cfg::try_write` / `protocol::cfg::write`）。
- **设备改写保护**：破坏性/持久化指令（`set_new_vid_pid`、`reset_vid_pid`、`set_prod_str` 及密码/加密族 API）均受设备能力标志位门控与严格参数校验保护。详情参见 [`docs/protocol.md`](docs/protocol.md) 与 [`docs/verification.md`](docs/verification.md)。
