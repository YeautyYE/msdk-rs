# 系统架构设计（`msdk-rs`）

`msdk-rs` 是一个零闭源 DLL 依赖、跨平台可测的易键鼠（飞易来 / `usagePage = 0xFFA0`）USB HID 原生 Rust 驱动，通过 `HidTransport` trait 实现全平台无硬件开发与测试，默认 `OpenOptions::default()` 按 HID 协议指纹自动发现任意在位盒子。

---

## 1. 分层架构总览

```text
+-------------------------------------------------------------------+
|                     Public Ergonomic & Domain API                 |
|  Device (Arc<DeviceInner>) | Sequence | DeviceProfile | Humanizer |
|  discovery | realdev (14 catalog) | Hotkey | diagnostics/calib    |
+-------------------------------------------------------------------+
                                  |
                                  v
+-------------------------------------------------------------------+
|                 Pure Verifiable Protocol & Math Kernels           |
|  protocol (65B frame codecs, InfoTable, cfg::try_write/write)     |
|  KeyboardState (6KRO) | ascii_key (const LUT) | vk_to_hid         |
|  abs_coord_to_hid | segment_move_delta | validate_vid_pid_args    |
+-------------------------------------------------------------------+
                                  |
                                  v
+-------------------------------------------------------------------+
|                     Transport Multiplexer (io.rs)                 |
|  primary: Arc<Transport> (AtomicBool fast-path, no RwLock!)       |
|  reconnected: RwLock<Option<Arc<Transport>>> (reconnect fallback) |
|  +-----------------+   +-------------------+   +---------------+  |
|  | Custom (dyn     |   | Windows Direct    |   | Windows       |  |
|  | HidTransport)   |   | HidDevice (sync)  |   | Worker Thread |  |
|  +-----------------+   +-------------------+   | TIME_CRITICAL |  |
|          |                                     | 64-slot pool  |  |
|          v                                     | OVERLAPPED    |  |
|  MockTransport / GlobalMockTransport           | 1s keepalive  |  |
|  (feature="mock", macOS/Linux/Windows)         +---------------+  |
+-------------------------------------------------------------------+
                                  |
                                  v
+-------------------------------------------------------------------+
|             OS Boundary (src/hid.rs::win_hid, windows-sys 0.61)   |
|  SetupAPI enum (shared FILE_SHARE_READ|WRITE) + HidD_SetFeature   |
|  IOCTL_HID_GET_FEATURE (OVERLAPPED + CancelIoEx) + cfgmgr32 reset |
+-------------------------------------------------------------------+
```

---

## 2. 核心模块职责（`src/`，18 个文件）

| 文件 | 职责 |
| --- | --- |
| `src/hid.rs` | `HidTransport` trait、`HidError`、零分配 `parse_vid_pid_from_path`、`is_device_gone_code`；Windows 原生 HID/OVERLAPPED 实现（`win_hid`）与非 Windows 编译桩 |
| `src/device/mod.rs` | `Device(Arc<DeviceInner>)`、HID 指纹自动发现、会话初始化、RAII `Drop`、重连快照、`diagnostics()`、`io_stats()`、LED 与延时 |
| `src/device/config.rs` | 能力门控、`set_abs_cfg`、`set_new_vid_pid`/`reset_vid_pid`、`validate_vid_pid_args`、`set_prod_str`、用户数据与加密族（56B 分块） |
| `src/mock.rs` | 内存固件模拟器 `Firmware`、`MockTransport::{new, without_recording}`、`GlobalMockTransport`、`record_frames`、`0xCC` 故障注入 |
| `src/device/io.rs` | `Transport` 多路复用（`Custom`/`Direct`/`Worker`）、`0xCC` 忙重试、原子统计计数器 `IoStats`、Windows 64 槽位池 Worker 线程 |
| `src/protocol.rs` | 纯函数 65B 帧编解码（键盘紧凑 6KRO、鼠标相对/绝对、LED、`cfg::{info_query, auth, try_write, write}`、表解析、`C216` 修正、`is_mdy_supported`） |
| `src/device/keyboard.rs` | `KeyboardState`（严格 6KRO 与 `0xE0..=0xE7` 修饰位）、128 项编译期 `ascii_key` 查找表、VK/HID/字符串输入 |
| `src/device/identity.rs` | `DeviceIdentity` 聚合、`check_vid_class`、`apply_real_device`、厂商 INI 布局存取、重枚举包装 |
| `src/device/mouse.rs` | `MoveSegments` / `segment_move_delta`、`abs_coord_to_hid`（两轴同源宽度偏置）、鼠标按键/滚轮/校准/`i64` 防溢出移动 |
| `src/realdev.rs` | 14 条市场真实设备目录、`BRAND_VIDS`（12 条）、`vid_class`/`class_allowed`/`expected_device_name`/`identify`/`random_real_device` |
| `src/keys.rs` | `Key`、`Vk`、`MouseButton`、`Hotkey`（解析与组合键表达） |
| `src/sequence.rs` | 组合动作 `SequenceBuilder`、`Device::play`、`SequenceReport` |
| `src/lib.rs` | Crate 文档、核心类型（`OpenMode`/`OpenOptions`/`IoStats`/`DeviceDiagnostics`）、`vk_to_hid` 表、纯算法根重导出 |
| `src/profile.rs` | 零依赖行式文本配置快照 `DeviceProfile`（`capture`/`save`/`load`/`apply`） |
| `src/humanized.rs` | 可选拟人化节奏包装 `Humanizer` / `HumanStyle`（主 `Device` API 保持零人为延时） |
| `src/usbreset.rs` | 全平台暴露 `to_wide`/`normalize_instance_id`/`wait_reappear` 及错误类型；Windows 调 `CM_Reenumerate_DevNode` |
| `src/discovery.rs` | `list_devices`、`list_boxes`、`list_unknown_boxes`（零副作用路径预过滤） |
| `src/error.rs` | `MsdkError` 与 `MsdkResult<T>` |

---

## 3. 跨平台解耦与最小依赖

- **`Cargo.toml` 特性**：`default = ["native"]`、`native = []`、`mock = []`。
- **Workspace 结构**：根 `[workspace] members` 统一包含主 crate 与全部 5 个纯原生诊断工具（`tools/{bench,latprobe,liveprobe,native-test,featprobe}`）。
- **条件 OS 依赖**：`windows-sys = "0.61"` 仅位于 `[target.'cfg(windows)'.dependencies]`。在 Linux / macOS 上构建 `--features mock` 或 `--no-default-features` 完全零外部运行时依赖。
- **自动发现语义**：`OpenOptions::default()` 中 `vid: None, pid: None`，枚举所有在线 HID 接口并筛选 `usagePage == 0xFFA0 && usage == 1`，不依赖任何特定 VID/PID（官方出厂默认：`0xC216/0x0102` + `0xC216/0x0209` 双头、`0xC216/0x0301` 单头）。若同时指定 `Some(vid)` 和 `Some(pid)`（或 `OpenMode::VidPid`），则走快速路径按路径预过滤。
- **自定义传输注入**：`HidTransport: Send + Sync` 定义了 4 个方法（必填 `transact` 与可选 `cursor_pos`、`stats`、`last_error`）；`Device::from_transport(transport, options)` 可复用全部协议与设备会话逻辑。
- **非 Windows 编译桩**：`src/hid.rs` 与 `src/usbreset.rs` 在非 Windows 上保留完整公共类型与函数签名，未启用 `mock` 时 `open()` 明确返回需要 Windows 或启用 `mock` 特性的错误。

---

## 4. 热路径与生命周期设计

### 4.1 消除常态 `RwLock` 间接开销（`DeviceInner`）

```rust
pub struct Device(Arc<DeviceInner>);

struct DeviceInner {
    primary: Arc<io::Transport>,
    reconnected: RwLock<Option<Arc<io::Transport>>>,
    has_reconnected: AtomicBool,
    state: Mutex<Session>,
    options: OpenOptions,
}
```

- 在未发生重连的常态热路径中，只需一次 `AtomicBool::load(Ordering::Acquire)` 即可直通 `primary.transact(frame)`，完全绕开 `RwLock` 读锁。
- 仅在调用 `reconnect()`（或 `auto_reconnect: true` 触发掉线恢复）成功后才写入 `reconnected` 并发布 `has_reconnected.store(true, Ordering::Release)`。

### 4.2 RAII 释放语义

- `Drop` 实现位于 `DeviceInner` 而非外层 `Device` 包装。
- 多线程通过 `dev.clone()` 共享句柄时，任意副本释放都不会发送 `release_all`；**仅最后一份 `Device` 句柄销毁时**才会幂等释放仍按下的键鼠。

### 4.3 Windows 传输层与专用 I/O 线程

- **共享模式打开**：`CreateFileW` 使用 `FILE_SHARE_READ | FILE_SHARE_WRITE`，避免独占句柄导致与 `hidserv` 或其他进程冲突。
- **预缓存能力**：打开时调用一次 `HidD_GetPreparsedData` + `HidP_GetCaps` 校验 `feature_report_len >= 65`，热路径不再重复查询。
- **默认专用 I/O 线程**（`OpenOptions::io_thread = true`、`high_priority = true`）：
  - 启动即提升至 `THREAD_PRIORITY_TIME_CRITICAL`，压制调度抖动（实测 p99 -73%、吞吐 +33%，见 [`docs/benchmark.md`](benchmark.md)）。
  - 64 槽位池采用 `0 = idle → 1 = queued → 2 = done / 3 = cancelled` 状态机，确保调用方超时取消后不会出现槽位复用竞态。
  - Worker 不持有对自身的 `Arc<Worker>`，随最后一个 `Transport` 释放置位 `shutdown`、唤醒并 `join`，杜绝 `Drop` 自锁。
- **OVERLAPPED GET 与同步 SET**：
  - `GetFeature` 走裸 `IOCTL_HID_GET_FEATURE` (`0x000B0192`) + OVERLAPPED，支持 `command_timeout` 与 `CancelIoEx` 防挂死。
  - `SetFeature` 走同步 `HidD_SetFeature`（裸 SET IOCTL + OVERLAPPED 在 Windows 栈上实测返回 `ERROR_NOACCESS`）。
- **空闲保活**：默认 `keepalive = true`，空闲 1 s 发送状态探测，防止部分端口进入 USB 选择性挂起。`mock` 沙盒下不启动 Worker 保活线程，确保黄金帧记录纯净。
- **掉线统一分类**：`hid::is_device_gone_code` 将 `2 | 5 | 31 | 433 | 1167 | 1617` 统一映射为 `HidError::DeviceGone(code)`，触发 `auto_reconnect` 或上层重连。

---

## 5. `mock` 沙盒架构（`src/mock.rs`）

启用 `feature = "mock"` 时，无需任何硬件即可完整执行会话握手、键鼠/绝对移动、LED、配置写入与黄金帧回归（测试夹具模拟一台已自定义为 `0xC103/0x0103` + `0xC203/0x0203` 的双头可修改盒子，非官方出厂默认）：

| 组件 | 作用 | 锁范围 |
| --- | --- | --- |
| `MockTransport::new()` | 独立 `Arc<Mutex<Firmware>>`，默认 `record_frames = true` | 实例隔离（支持并发测试） |
| `MockTransport::without_recording()` | 关闭帧数组记录，避免 `Vec::push` 干扰基准 | 实例隔离（供 Criterion 基准） |
| `GlobalMockTransport` | 绑定全局 `mock::firmware()` 单例，供 `msdk_rs::open()` 使用 | 全局（可通过 `MSDK_RS_MOCK=0` 关闭） |
| `Firmware::inject_busy(n)` | 注入 `n` 次 `0xCC` 忙应答，测试重读重试与 `IoStats::busy_retries` | — |
| `Firmware::set_mdy_supported(bool)` | 切换 34B（可修改）/ 32B（不可修改）设备表应答 | — |

---

## 6. 安全性与质量边界

- **最小 `unsafe` 面**：库公开 API 零 `unsafe`；所有 `unsafe` Win32 调用隔离在 `src/hid.rs::win_hid`、Windows `usbreset` 与 `device/io.rs` 优先级设置中，受 `#![forbid(unsafe_op_in_unsafe_fn)]` 与工作区 clippy `undocumented_unsafe_blocks = "deny"`、`multiple_unsafe_ops_per_block = "deny"` 强制约束。
- **零 panic 约束**：库 crate 启用 `unwrap_used = "deny"`、`panic = "deny"`、`unwrap_in_result = "deny"`、`panic_in_result_fn = "deny"`；所有来自设备响应的切片与配置载荷编码均经显式边界检查。
- **无中毒锁**：所有 `Mutex` / `RwLock` 均通过 `unwrap_or_else(|e| e.into_inner())` 安全恢复，避免单线程异常导致全局永久不可用。
- **自动 `Send + Sync`**：`Device` 未手写任何 `unsafe impl Send/Sync`，完全由内部 `Arc`/`Mutex`/`RwLock`/`AtomicBool` 自动推导。
