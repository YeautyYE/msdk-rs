# msdk-rs

[English](README.md) | [简体中文](README.zh-CN.md)

![MSRV 1.82](https://img.shields.io/badge/MSRV-1.82-blue)
![Edition 2021](https://img.shields.io/badge/edition-2021-blue)
![License MIT](https://img.shields.io/badge/license-MIT-green)
![零闭源 DLL](https://img.shields.io/badge/vendor_DLL-none-brightgreen)
![跨平台 Mock](https://img.shields.io/badge/mock-Linux%20%7C%20macOS%20%7C%20Windows-informational)

**易键鼠（飞易来 / msdk）单/双头 USB HID 盒子跨平台原生 Rust 驱动 —— 零闭源厂商 DLL 依赖。**

`msdk-rs` 在 Windows 上通过 `windows-sys` 直接与盒子的自定义 HID 集合（`usagePage = 0xFFA0`、`usage = 1`，固定 65 字节 feature report）通信，同时内置完全隔离的内存固件模拟器（`--features mock`），使日常开发、属性测试、性能基准与 CI 均可直接在 **Linux、macOS 与 Windows** 上无硬件运行。

---

## 核心特性

- **零闭源 DLL 依赖**：无需分发、加载或解析厂商闭源动态库。Windows 采用共享模式打开（`FILE_SHARE_READ | FILE_SHARE_WRITE`），可与系统服务及其他进程共存。
- **按 HID 指纹自动发现**：`OpenOptions::default()` 通过 `usagePage = 0xFFA0` / `usage = 1` 自动扫描任意在位主控头——无论设备处于出厂默认 VID/PID（双头主控 `0xC216/0x0102` + 被控 `0xC216/0x0209`，单头 `0xC216/0x0301`），还是已被改写为自定义 VID/PID，均可直接打开。
- **全量 67 个 `M_*` 映射 + 高级易用层**：覆盖参考 66 个导出接口（并标注缺失的 `M_GetProdStr`），另提供 `Sequence` 组合动作、`discovery` 设备发现、`DeviceProfile` 配置快照、`Humanizer` 可选拟人化节奏、`realdev`（14 条真实设备目录与 VID 尾数类规则）、绝对坐标校准、`Hotkey`、`diagnostics()` 与断线重连 `reconnect()`。
- **原生跨平台解耦**：`windows-sys = "0.61"` 严格限定在 `[target.'cfg(windows)'.dependencies]` 下；`HidTransport`、`Device::from_transport` 与 `MockTransport` 零 OS 依赖。
- **低延迟与高可用 Windows 传输层**：默认启用 `THREAD_PRIORITY_TIME_CRITICAL` 专用 I/O 线程 + 64 槽位池、`OVERLAPPED` `GetFeature` + `CancelIoEx` 超时控制、1 s 空闲保活、统一掉线分类（`2|5|31|433|1167|1617`）与原子 `IoStats` 统计。
- **安全可审计核心**：公开 API 零 `unsafe`，工作区 lint 禁用 `unwrap_used`/`panic`，全部 Win32 FFI 隔离在平台模块内，纯协议与算法核由 `proptest`、Kani、Verus 与 Miri 联合验证。

---

## 对比官方 SDK（易用性、架构与性能）

与官方 64 位 `msdk.dll`（`121,856` 字节，PE32+ x86-64，头文件 `msdk.h` 及官方说明文档）在同一台 Windows 10 Pro 主机（Intel Core i7-10750H @ 2.60 GHz、15.8 GiB RAM、`rustc 1.96.0`、自定义 VID/PID 双头硬件，固件 `0x7407`）上进行的实测对比。

### 1. 易用性与工程能力全景对比（10 维）

| 维度 | 官方闭源 SDK（`msdk.dll`） | `msdk-rs`（原生 Rust） |
| --- | --- | --- |
| 依赖与分发 | 需分发闭源 DLL（64 位 `121,856 B` / 32 位 `90,112 B`）；官方说明要求将 DLL 拷入 `system32` / `syswow64` 或宿主目录 | **0 B 外部 DLL**，纯静态编译（仅 Windows 引入 `windows-sys`），无 DLL 部署或冷加载开销（官方 `Library::new` 为 `1.792 ms`） |
| x86 / x64 限制 | 官方文档强推 32 位 DLL（应用只能编成 x86）；64 位 DLL 仅限 x64 进程 | 支持任意 Rust 目标架构（`x86_64` / `i686` / `aarch64`），`mock` 特性支持 Linux / macOS / Windows |
| 设备发现与多进程共享 | `M_Open(1)` 遇到已改写 VID/PID 的盒子直接返回 `-1`（`INVALID_HANDLE_VALUE`），需改用 `M_ScanAndOpen()` 或显式传 VID/PID；**独占句柄，双开（scan 与 vidpid）均失败返回 `-1`** | `OpenOptions::default()` 按 HID 指纹（`0xFFA0 / usage 1`）自动发现任意在位盒子；共享打开（`FILE_SHARE_READ \| FILE_SHARE_WRITE`），**实测双开且并发读写均成功** |
| 错误处理与健壮性 | 裸整型返回值（`0`/`-1`/`-2`/`-10`/`-11`/`-20`/`-21`）；**调用 `M_SetParam(h, p, 0, 0)` 静默返回 `0`，随后 `M_KeyPress2` 直接触发 `0xc0000094` 除零崩溃杀掉宿主进程** | 类型化 `MsdkResult<T>`（区分 `DeviceGone`/`Timeout`/`Api`/`Open`/`NotReady`）；`random(min, max)` 明确防护 `max <= min`，且默认零延时 |
| 生命周期（RAII） | 必须手工调 `M_Close(h)`；提前返回或崩溃易泄漏句柄并导致按键卡住 | `Device(Arc<DeviceInner>)`，最后一份引用 `Drop` 时自动 `release_all()` 并关闭句柄 |
| 多线程安全 | 裸 `HANDLE` 与 DLL 内部状态无明确并发安全契约 | `Device: Clone + Send + Sync`；**实测 4 线程 × 10 次并发 `caps_lock_led()` = 40/40 成功（`289.554 ms`，`0` 错误）** |
| 超时与断线自愈 | 同步阻塞调用，无内置超时、保活或重连机制 | 默认 `TIME_CRITICAL` 工作线程、`OVERLAPPED` `GetFeature` + `CancelIoEx` 超时、1 s 保活、`DeviceGone` 分类与 `reconnect()` |
| 无硬件开发与 CI | 强依赖 Windows + 真机，无法在 Linux / macOS 运行单测或 CI | `--features mock` 内存固件模拟器支持在 Linux / macOS / Windows 跑 `proptest`、Miri、Kani、Verus |
| 拟人化节奏控制 | `M_InitParam` 默认强制开启 `10–900 ms` 随机延时（要降速必须逐项 `M_SetParam`，且传 `(0,0)` 会崩） | **默认零人为延时**；需要拟人节奏时通过 `dev.humanized()` 按需显式开启 |
| 高级组合能力 | 扁平 67 个 C 函数（64 位 DLL 实缺 `M_GetProdStr` 导出），使用裸键码整数 | 类型化 `Key`/`Vk`/`MouseButton`/`Hotkey`、`Sequence`、`discovery`、`DeviceProfile`、`realdev`（14 条设备目录）、像素校准与 `diagnostics()` |

### 2. 代码调用体验并排对比

**官方 C/FFI（`msdk.dll`）**

```c
HMODULE dll = LoadLibraryW(L"msdk.dll");
// 需自行处理 32/64 位 DLL 分发、LoadLibrary 与函数符号解析
HANDLE h = M_Open(1);            // 若盒子改过 VID/PID，直接返回 -1！
if (h == INVALID_HANDLE_VALUE) h = M_ScanAndOpen();
if (h == INVALID_HANDLE_VALUE) return -1;
// 默认 M_InitParam 给单次按键加 50-80ms 延时；传 M_SetParam(h,0,0,0) 会触发 0xc0000094 崩溃！
M_SetParam(h, 0, 0, 1);          // 只能设最小非零跨度 (0,1) 规避除零
if (M_KeyPress2(h, VK_F12, 1) != 0) { M_Close(h); return -1; }
M_ResolutionUsed(h, 2560, 1600);
M_MoveTo3_D(h, 800, 600);
M_ReleaseAllKey(h);              // 提前返回极易遗漏
M_Close(h);                      // 必须手动释放句柄
```

**`msdk-rs`（原生 Rust）**

```rust
use msdk_rs::keys::{Key, Vk};
use msdk_rs::{MsdkResult, OpenOptions};

fn main() -> MsdkResult<()> {
    let dev = msdk_rs::open(OpenOptions::default())?; // 按 0xFFA0/1 自动发现，零外部 DLL
    dev.key_press(Vk::from(Key::F12), 1)?;            // 默认零延时，类型安全
    dev.resolution_used(2560, 1600)?;
    dev.move_to3_d(800, 600)?;
    Ok(()) // 最后一份引用 Drop 时自动 release_all() 并关闭句柄
}
```

### 3. 同机头对头性能实测（5 轮交替反转，0 错误）

同一台 Windows 10 Pro 主机、`--release`（`opt-level = 3`, `lto = "fat"`）、`black_box`、奇偶轮反转顺序（`[0,1,2,3]` / `[3,2,1,0]`）、全量返回码校验（`errors = 0`）。完整 `[min..max]` 区间、连续流式 p50/p90/p99/max 百分位与方法说明见 [`docs/benchmark.md`](docs/benchmark.md)。

| 操作 | 官方默认（`M_InitParam`） | 官方最小安全区间（`M_SetParam 0,1`）\* | `msdk-rs` Worker（默认） | `msdk-rs` Direct（`io_thread=false`） | 相对官方默认加速比（Worker / Direct） |
| --- | ---: | ---: | ---: | ---: | ---: |
| `open_close`（不含 `1.792 ms` DLL 加载） | 88.180 ms | 91.934 ms | **23.998 ms** | **21.638 ms** | **3.67× / 4.08×** |
| `key_press(VK_LSHIFT)` | 91.774 ms | 16.688 ms | **17.275 ms** | **16.626 ms** | **5.31× / 5.52×** |
| `key_press(VK_F12)` | 91.945 ms | 16.528 ms | **17.017 ms** | **16.513 ms** | **5.40× / 5.57×** |
| `move_r(32767, 0)` | 9092.076 ms | 2123.127 ms | **2129.818 ms** | **2040.151 ms** | **4.27× / 4.46×** |
| `mouse_wheel(±1)` 成对 | 15.189 ms | 15.026 ms | 15.510 ms | 15.114 ms | ~1×（双包往返地板） |
| `move_r(±50, ±25)` 单次均 | 7.708 ms | 7.574 ms | 7.762 ms | 7.511 ms | ~1×（USB 物理地板） |
| `move_to3_d(400↔420)` 单次均 | 8.038 ms | 8.222 ms | 8.586 ms | 7.982 ms | ~1×（USB 物理地板） |
| `move_to3(400↔420)` 单次均 | 8.325 ms | 8.014 ms | 8.664 ms | 8.384 ms | ~1×（USB 物理地板） |
| `caps_lock_led` | 7.710 ms | 7.288 ms | 8.152 ms | 7.138 ms | ~1×（USB 物理地板） |
| 100× 连续 `move_r` p50（`n=500`） | 7.686 ms（128.2/s） | 7.668 ms（128.6/s） | 7.999 ms（123.4/s） | **7.651 ms（129.2/s）** | ~1×（USB 物理地板） |

\* 官方 64 位 DLL 传入 `M_SetParam(h, p, 0, 0)` 虽返回 `0` 但在 `M_KeyPress2` 触发 `0xc0000094` 除零崩溃，故以 `(0, 1)` 作为其最快的非崩溃配置。为避免在非托管桌面误触发窗口点击或文本输入，本次自动化头对头基准未重跑 `left_click` 与 `key_input`。

---

## 分层架构

```text
+-------------------------------------------------------------------+
|                     公共易用层与领域 API                           |
|  Device (Arc<DeviceInner>) | Sequence | DeviceProfile | Humanizer |
|  discovery | realdev (14 目录) | Hotkey | diagnostics / 校准       |
+-------------------------------------------------------------------+
                                  |
                                  v
+-------------------------------------------------------------------+
|                 纯函数可验证协议与算法核                           |
|  protocol (65B 帧编解码, cfg::try_write/write, InfoTable)          |
|  KeyboardState (6KRO) | ascii_key (编译期 LUT) | vk_to_hid        |
|  abs_coord_to_hid | segment_move_delta | validate_vid_pid_args    |
+-------------------------------------------------------------------+
                                  |
                                  v
+-------------------------------------------------------------------+
|                     传输多路复用器 (io.rs)                         |
|  primary (AtomicBool 快照直通，常态零 RwLock 开销)                 |
|  +-----------------+   +-------------------+   +---------------+  |
|  | Custom (dyn     |   | Windows Direct    |   | Windows       |  |
|  | HidTransport)   |   | HidDevice (同步)  |   | Worker 线程   |  |
|  +-----------------+   +-------------------+   | TIME_CRITICAL |  |
|          |                                     | OVERLAPPED    |  |
|          v                                     | 1s 空闲保活   |  |
|  MockTransport / GlobalMockTransport           +---------------+  |
|  (feature="mock", Linux/macOS/Windows)                            |
+-------------------------------------------------------------------+
```

深入阅读：[`docs/architecture.md`](docs/architecture.md) · 协议与 67 API 映射：[`docs/protocol.md`](docs/protocol.md) · 真实设备目录：[`docs/real-devices.md`](docs/real-devices.md)。

---

## 快速开始

### 1. Windows 真机直连

```rust
use msdk_rs::keys::{Key, Vk};
use msdk_rs::{protocol, MsdkResult, OpenOptions};

fn main() -> MsdkResult<()> {
    // 按 HID 指纹（0xFFA0 / usage 1）自动发现任意在位盒子
    let dev = msdk_rs::open(OpenOptions::default())?;
    let a = Vk::from(Key::A);
    dev.key_down(a)?;
    dev.key_up(a)?;
    dev.move_r(100, 0)?;

    // 单报文绝对移动（全屏实测 0 误差）
    dev.resolution_used(2560, 1600)?;
    dev.move_to3_d(800, 600)?;

    // 安全配置帧编码（负载超过 60 字节时返回 Err 而非 panic）
    let mut frame = [0u8; 65];
    protocol::cfg::write(&mut frame, &[0x08, 0x09])?;
    Ok(())
}
```

### 2. 跨平台自定义传输 / 隔离 Mock 沙盒（`feature = "mock"`）

```rust
use std::sync::Arc;
use msdk_rs::keys::{Key, Vk};
use msdk_rs::mock::MockTransport;
use msdk_rs::{Device, MsdkResult, OpenOptions};

fn main() -> MsdkResult<()> {
    let transport = Arc::new(MockTransport::new()); // 实例隔离，零全局锁竞争
    let dev = Device::from_transport(transport, OpenOptions::default())?;

    dev.key_press(Vk::from(Key::A), 1)?;
    dev.resolution_used(1920, 1080)?;
    dev.move_to3_d(300, 250)?;
    assert_eq!(dev.serial()?, "A286791");
    Ok(())
}
```

---

## CLI 与诊断工具指南

### 交互式 CLI（`examples/msdk_cli.rs`）

```bash
# Windows 真机构建（注意不要加 --all-features，否则 mock 特性会启用内存模拟器）
cargo build --release --example msdk_cli

# 跨平台沙盒体验：
cargo run --release --features mock --example msdk_cli -- info
```

子命令列表：

| 分类 | 命令 |
| --- | --- |
| 信息与身份 | `list`, `info`, `leds`, `realdev`, `realdev brands`, `ini load [path]`, `ini save [path]` |
| 键盘 | `key press <keys...>`, `key down <key>`, `key up <key>`, `key state <key>`, `key hotkey <combo>`, `key type <text>` |
| 鼠标 | `mouse pos`, `mouse move <dx> <dy>`, `mouse abs <x> <y>`, `mouse click <btn> [n]`, `mouse dblclick <btn>`, `mouse down/up <btn>`, `mouse wheel <delta>`, `mouse calibrate [x] [y]`, `mouse absconfig <on\|off>` |
| 设备管理 | `reboot`, `realdev random`, `setvidpid <vid> <pid> [sv] [sp]`, `reset`, `prodstr <name>` |

全局参数：`--width <px>` / `--height <px>`（默认 `2560`×`1600`），用于绝对移动分辨率换算。

### 示例（`examples/`）

- `msdk_cli` — 全功能交互式命令行工具
- `open_and_move` — 打开设备与相对移动
- `keyboard` — 按键、修饰键与字符串输入
- `absolute_move` — 分辨率设置与单报文 `move_to3_d`
- `multithread` — 多线程克隆共享 `Device`
- `change_real_device` — 身份读取 → 匹配尾数类选型 → 写入 → 重启生效
- `features` — `Sequence`、`discovery`、`DeviceProfile`、`Humanizer`、诊断与校准

### 原生诊断工具（`tools/`）

全部工具均为纯原生实现（零闭源 DLL 依赖）：

| 工具 | 用途 | Windows 运行命令 |
| --- | --- | --- |
| `tools/bench` | 纯原生真机延迟与吞吐基准（支持 `--rounds`/`--warmup`/`--width`/`--height`/`--io-thread`/`--only`、p50/p95/p99/mean、`black_box` 与错误计数） | `cargo run --release --manifest-path tools/bench/Cargo.toml -- --rounds 5` |
| `tools/latprobe` | USB 往返拆解、调度优先级归因（`--e-only`）、空闲挂起（`--idle`）、worker vs direct A/B（`--ab`）、批处理可行性探测（`--batch`） | `cargo run --release --manifest-path tools/latprobe/Cargo.toml -- --ab` |
| `tools/liveprobe` | 真机地面真值校验（身份、LED `[5]` 掩码、绝对坐标映射、配置往返、`0xCC` 连发压测） | `cargo run --release --manifest-path tools/liveprobe/Cargo.toml` |
| `tools/native-test` | 自适应端到端真机冒烟测试套 | `cargo run --release --manifest-path tools/native-test/Cargo.toml` |
| `tools/featprobe` | 高级功能探测（`discovery`/`diagnostics`/`sequence`/`hotkey`/`profile`/`calibrate`/`reconnect`） | `cargo run --release --manifest-path tools/featprobe/Cargo.toml` |

---

## Mock 沙盒（无硬件开发与测试）

启用 `feature = "mock"` 后，可在 Linux / macOS / Windows 上直接通过内存固件模拟器完成全功能回归：

```bash
cargo test --features mock
cargo test --test mock_hw --features mock
cargo test --test bug_properties --features mock
```

- `MockTransport::new()` 创建完全隔离的模拟固件实例（支持并发测试）。
- `MockTransport::without_recording()` 关闭帧记录，便于纯净微基准测量。
- `GlobalMockTransport` 支撑启用 `mock` 时的 `msdk_rs::open()`（运行时设 `MSDK_RS_MOCK=0` 可关闭）。
- 支持 `inject_busy(n)`（`0xCC` 忙重读注入）、`set_mdy_supported(bool)`（34B 与 32B 门控切换）及黄金帧逐字节断言。

---

## 性能与硬件往返地板

本文只与**物理硬件往返地板**及厂商参考驱动对比，不与自身历史版本比较（完整数据与方法见 [`docs/benchmark.md`](docs/benchmark.md)）：

### 1. 真机硬件往返实测（双头硬件，固件 `0x7407`）

- **USB EP0 物理地板**：单包控制传输 p50 约为 **`7.65–8.0 ms`**（`SetFeature` ≈ 7.5–8.5 ms 占主导；`GetFeature` ≈ 0.17 ms）。固件 `0x7407` 会静默丢弃单帧内的后续子命令，**软件批处理已实测否决**（见 [`docs/protocol.md §6`](docs/protocol.md#6-单帧多命令批处理实测否决结论)）。
- **对比官方 64 位 `msdk.dll`（同机 5 轮交替，0 错误）**：在 `open_close`（`88.2 → 21.6–24.0 ms`）、`key_press`（`91.8 → 16.5–17.3 ms`）与 `move_r(32767, 0)`（`9092 → 2040–2130 ms`）上快 **3.67–5.57×**；单包操作与官方 `M_SetParam(0, 1)` 均触及 USB 物理地板（详见上表与 [`docs/benchmark.md`](docs/benchmark.md)）。需要拟人化节奏时可通过 `dev.humanized()` 按需开启。
- **专用 I/O 线程 vs 同步直连**：空载桌面下直连模式每次快约 `~0.35 ms`（p50 `7.65` vs `8.00 ms`）；高负载/调度争用下（`tools/latprobe`），默认 `THREAD_PRIORITY_TIME_CRITICAL` 线程显著压低尾部延迟：mean **-25%**（`11.6 → 8.7 ms`）、p99 **-73%**（`70.0 → 18.7 ms`）、max **-86%**、吞吐 **+33%**（`86 → 114 cmd/s`）。

### 2. 驱动纯软件热路径开销 vs 硬件往返地板（`benches/hot_paths.rs`）

在 Apple M4 Max（`rustc 1.91.1`，`opt-level = 3`，`lto = "fat"`，`black_box`，零错误，9 轮交替中位数）测得纯软件栈绝对耗时，并直接与 **`7.8 ms`（`7,800,000 ns`）** USB 硬件地板对比：

| 软件热路径 | 实测绝对耗时（中位数） | 占 7.8 ms 硬件地板比例 | 说明 |
| --- | ---: | ---: | --- |
| 单命令提交（直通传输） | **27.4 ns** | **0.00035%** | 常态免 `RwLock` 读锁直通 |
| 单命令提交（无固件锁） | **19.8 ns** | **0.00025%** | 传输与 65B 帧编码开销 |
| `move_r(32767, 0)`（261 段编码） | **6.02 µs** | **0.00030%** * | *对比 261 × 7.8 ms = `2.04 s` USB 地板 |
| `path_vid_pid_filter`（×32 路径） | **546.9 ns** | 0.007% | 零堆分配 ASCII 字节扫描 |
| `hotkey_parse`（×12 热键） | **327.5 ns** | 0.004% | 无额外堆分配解析 |
| `ascii_key`（0..=255 全字节） | **126.9 ns** | 0.002% | 128 项编译期常量查表 |
| `keyboard_6kro_encode`（×8 帧） | **26.1 ns** | 0.0003% | 紧凑 6KRO 非零槽编码 |
| `abs_coord_to_hid`（×8 坐标） | **13.0 ns** | 0.0002% | 宽度同源偏置与边界检查 |

> 宿主机软件层耗时比 USB 硬件往返地板低 **5 个数量级**，绝不构成瓶颈；在 Windows 真机上建议保持默认 `io_thread: true`（`TIME_CRITICAL`）以压低操作系统调度抖动。

```bash
cargo bench --bench hot_paths --features mock
```

---

## 测试与形式化验证

协议编解码、6KRO 键盘状态机、坐标映射与参数校验均抽离为纯函数核，接受多层正交验证（详情见 [`docs/verification.md`](docs/verification.md)）：

| 验证层 | 运行命令 | 结果 | 状态 |
| --- | --- | --- | --- |
| 单元与黄金帧回归 | `cargo test --lib --features mock` / `--test mock_hw --features mock` | lib `18 passed`、`mock_hw` `25 passed`、`native_hw` `6` 项 `#[ignore]` | `TESTED` |
| 属性测试（14 类关键性质） | `cargo test --test bug_properties --features mock` | `15 passed`（`14 × 512` = 7,168+ 随机用例 + 确定性事务标记检查） | `TESTED` |
| Miri UB 与泄漏检查 | `MIRIFLAGS="-Zmiri-disable-isolation" cargo +nightly miri test --lib --features mock` | `18 passed; 0 failed`（零 UB、零泄漏） | `TESTED` |
| Kani 有界模型检验 | `cargo kani --tests --features mock` | `13 / 13` harnesses `VERIFICATION:- SUCCESSFUL` | `BOUNDED_COMPLETE` / `PROVED_UNDER_ASSUMPTIONS` |
| Verus 无界演绎证明 | `verus verification/specs/kernel.rs` | `31 verified, 0 errors`（零 admit / assume / `external_body`） | `PROVED_UNDER_ASSUMPTIONS` |

- Win32 FFI 假设与独立 Verus 模型对应声明登记在 [`verification/tcb.toml`](verification/tcb.toml)。
- 全仓隐式不变量盘点见 [`verification/invariants.md`](verification/invariants.md)。

---

## 已知行为与边界

- **官方出厂默认 VID/PID**：双头盒子出厂默认为主控 `0xC216/0x0102` + 被控 `0xC216/0x0209`，单头盒子为 `0xC216/0x0301`。市面上实际在位的盒子可能已被改写过 VID/PID，`OpenOptions::default()` 默认按 HID 指纹（`usagePage = 0xFFA0` / `usage = 1`）自动识别任意在位设备。
- **相对移动单段上限与系统缩放**：固件单包上限 `±126`，且 Windows 指针加速度会放大相对位移（约 2.25–2.4×）。长距离精确定位请使用绝对移动 `move_to3_d`（单报文 ~10 ms）。
- **改写 VID/PID 需断电重插生效**：写入后设备表立即更新（写后回读校验通过），但设备管理器/PnP 的 USB 描述符必须**物理拔插盒子（或重启主机）**才刷新；软重枚举（`reboot_device`）不会刷新描述符。
- **仅作用于物理控制台会话**：硬件输入送达物理控制台桌面；RDP 远程会话下 `get_curr_mouse_pos2()` 读到的不是盒子驱动的光标。
- **能力门控功能**：未在支持设备上实测的功能（产品名、`set_user_data` 派生槽位、密码/加密族）均受设备鉴权位严格门控，并在 [`docs/protocol.md`](docs/protocol.md) 中标 `⚠`。

---

## 仓库目录结构

```text
src/                 核心驱动库（协议、HID 传输、设备会话、mock 与高层封装）
tests/               mock_hw.rs、native_hw.rs、bug_properties.rs、kani_proofs.rs
benches/             hot_paths.rs（Criterion 软件开销微基准）
examples/            7 个可运行示例（含 msdk_cli）
tools/               5 个纯原生诊断工具（bench、latprobe、liveprobe、native-test、featprobe）
verification/        Verus 规约（specs/kernel.rs）、invariants.md、tcb.toml
docs/                protocol.md、architecture.md、benchmark.md、real-devices.md、verification.md
.github/             跨平台 CI 工作流（含 MSRV 1.82、cargo-deny、Miri）与 Issue/PR 模板
```

---

## 许可证

基于 [MIT License](LICENSE) 开源。
