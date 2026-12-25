# `device` 模块

`src/device/` 封装易键鼠（飞易来 / msdk）主控端的会话生命周期、传输多路复用、键鼠状态机、配置读写与真实设备身份管理。

## 用途

作为 `msdk-rs` 的核心运行时子模块，向根 crate 暴露 `Device(Arc<DeviceInner>)` 句柄、`open` 入口及配套的纯函数算法核（`KeyboardState`、`ascii_key`、`MoveSegments`、`segment_move_delta`、`abs_coord_to_hid`、`validate_vid_pid_args`、`check_vid_class` 等）：

- `mod.rs`：`open`、`Device(Arc<DeviceInner>)`、`reconnect`、`diagnostics`、`io_stats`、`release_all`、LED 查询、参数表与延时辅助；最后一份引用 `Drop` 时自动释放按键与鼠标按键。
- `io.rs`：`Transport` 多路复用器（`Custom` / Windows `Direct` / Windows `Worker`），统一 `0xCC` 忙重读（最多 8 次）、原子 `IoStats` 统计与最近错误记录；Windows `Worker` 提供 64 槽位池、`THREAD_PRIORITY_TIME_CRITICAL` 线程优先级与 1 s 空闲保活。
- `keyboard.rs`：紧凑 6KRO 修饰键/普通键状态机（`KeyboardState`）、编译期 `ascii_key` 查表，以及 `key_*`、`press_hotkey`、`key_input_string_*`。
- `mouse.rs`：相对移动分片（`MoveSegments` / `segment_move_delta`，单段上限 `±126`）、绝对坐标换算（`abs_coord_to_hid`）、按键/滚轮、`move_r` / `move_to` / `move_to3_d` 与像素校准。
- `config.rs`：`validate_vid_pid_args`、能力位门控、绝对移动配置、VID/PID 与设备表读写，以及 `0xC216` 工厂回读修正。
- `identity.rs`：`DeviceIdentity`、`SavedIdentity`、`AppliedRealDevice`、`check_vid_class`，支持真实设备目录伪装应用与兼容格式 INI 持久化。

深度架构、协议帧格式与不变量盘点见仓库根目录：[`docs/architecture.md`](../../docs/architecture.md)、[`docs/protocol.md`](../../docs/protocol.md)、[`verification/invariants.md`](../../verification/invariants.md)。

### 非目标

- 不直接实现底层 Win32 HID 枚举与 `OVERLAPPED` 句柄封装（由 `crate::hid` 与 `crate::discovery` 负责）。
- 不负责闭源动态库加载或兼容层 FFI 绑定（本驱动零闭源 DLL 依赖）。
- 不内置默认人为操作延时；拟人化节奏由上层 `crate::humanized` 按需提供。

## 快速开始

本模块为 crate 内部模块，外部调用方通过 `msdk_rs` 根路径重导出访问：

```rust
use msdk_rs::keys::{Key, Vk};
use msdk_rs::{MsdkResult, OpenOptions};

fn main() -> MsdkResult<()> {
    // 按 HID 指纹（usagePage = 0xFFA0 / usage = 1）自动发现任意在位盒子
    let dev = msdk_rs::open(OpenOptions::default())?;
    dev.key_press(Vk::from(Key::A), 1)?;
    dev.resolution_used(2560, 1600)?;
    dev.move_to3_d(800, 600)?;
    Ok(())
}
```

## 使用示例

### 1. 跨平台自定义传输 / 隔离 Mock

```rust
use std::sync::Arc;
use msdk_rs::mock::MockTransport;
use msdk_rs::{Device, OpenOptions};

let dev = Device::from_transport(Arc::new(MockTransport::new()), OpenOptions::default())?;
assert!(!dev.serial()?.is_empty());
```

### 2. 多线程共享与诊断快照

```rust
let worker = dev.clone();
let handle = std::thread::spawn(move || worker.caps_lock_led());
let _led = handle.join().expect("thread finished")?;
let diag = dev.diagnostics();
println!("commands_ok={}", diag.stats.commands_ok);
```

### 3. 纯函数核校验与分片

```rust
use msdk_rs::{abs_coord_to_hid, segment_move_delta, validate_vid_pid_args};

validate_vid_pid_args(0x1234, 0x5678, 0, 0)?;
let steps: Vec<(i8, i8)> = segment_move_delta(300, -150).collect();
let hid = abs_coord_to_hid(800, 600, 2560, 1600);
assert!(hid.is_some() && !steps.is_empty());
```

## 依赖

- **上游（本仓内部）**：`crate::protocol`、`crate::hid`、`crate::discovery`、`crate::keys`、`crate::error`、`crate::realdev`（启用 `feature = "mock"` 时经 `crate::mock`）。
- **下游（本仓内部）**：
  - `src/lib.rs`：将 `open`、`Device` 与核心纯函数重导出至公开 API。
  - `src/humanized.rs`：复用 `keyboard::ascii_key` 与 `mouse::segment_move_delta`。
- **外部依赖**：非 Windows 平台零 OS 依赖；Windows 平台经 `windows-sys`（`Win32_System_Threading` 与 `crate::hid` 底层句柄）设置 I/O 工作线程优先级与执行 HID 通信。

## 注意事项

- **自动发现与默认 VID/PID**：`OpenOptions::default()` 将 `vid`/`pid` 留空，按 `usagePage = 0xFFA0`、`usage = 1` 自动匹配在位主控头，不假设设备仍保持出厂默认 VID/PID（双头 `0xC216/0x0102` + `0xC216/0x0209`，单头 `0xC216/0x0301`）或某台样本的自定义 VID/PID。
- **快路径与断线重连**：`DeviceInner` 通过 `has_reconnected: AtomicBool` 在未重连时直通 `primary`，稳态 I/O 零 `RwLock` 争用；`reconnect()` 会刷新内部 `(vid, pid)` 与会话状态。
- **引用计数释放**：`Device` 可安全 `Clone` 跨线程共享，`release_all()` 仅在最后一份 `Arc<DeviceInner>` 析构时执行，单次提前丢弃克隆副本不会误松开按键。
- **参数与溢出边界**：`KeyboardState` 仅将 `0xE0..=0xE7` 视作修饰键并忽略 `0` 与 `>= 0xE8`；`move_to` 与 `reset_mouse_pos` 使用 `i64` 计算避免 `i32` 极端值溢出；`validate_vid_pid_args` 拒绝 `0xFFFF` 与保留厂商 VID `0xC216/0xC217`。
- **线程模式权衡**：Windows 默认开启 `io_thread: true` 与 `high_priority: true` 以压低调度抖动尾延迟；空载主机追求单包微秒级极限时可显式设 `io_thread: false`。
- **状态锁与随机区间**：`Session` 锁中毒时统一走 `into_inner` 恢复；`random(min, max)` 在 `max <= min` 时直接返回 `min`，避免除零风险。
