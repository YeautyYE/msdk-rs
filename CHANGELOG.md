# 更新日志

本文件记录 `msdk-rs` 的所有重要变更。

格式参考 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/)，版本号遵循 [语义化版本（SemVer）](https://semver.org/lang/zh-CN/)。

## [0.1.0] - 2026-12-25

### 新增
- **易键鼠（飞易来 / msdk）跨平台原生 HID 驱动**：直接通过 65 字节厂商自定义 HID feature report（`usagePage = 0xFFA0`、`usage = 1`）通信，零闭源厂商 DLL 依赖。
- **按 HID 指纹自动发现**：`OpenOptions::default()` 自动扫描任意匹配 `0xFFA0` / `usage = 1` 的在位盒子，兼容出厂默认 VID/PID（双头 `0xC216/0x0102` + `0xC216/0x0209`，单头 `0xC216/0x0301`）与任意自定义 VID/PID，同时支持显式 `Some(vid)` / `Some(pid)` 与 `OpenMode::VidPid`。
- **全量 67 个 `M_*` 映射与高级易用层**：覆盖参考 66 个导出接口（并标注 64 位 DLL 缺失的 `M_GetProdStr`），另提供 `Sequence`、`discovery`、`DeviceProfile`、`Humanizer`、`realdev`（14 条真实设备目录与 VID 尾数类规则）、绝对坐标校准、`Hotkey`、`diagnostics()` 与 `reconnect()`。
- **低延迟高可用 Windows 传输层**：共享句柄打开（`FILE_SHARE_READ | FILE_SHARE_WRITE`），默认启用 `THREAD_PRIORITY_TIME_CRITICAL` 专用 I/O 线程 + 64 槽位池、`OVERLAPPED` `GetFeature` + `CancelIoEx` 超时控制、1 s 空闲保活、统一掉线分类（`2|5|31|433|1167|1617`）与原子 `IoStats` 统计。
- **跨平台 `mock` 沙盒**：通过 `HidTransport` trait、`Device::from_transport`、隔离实例 `MockTransport::{new, without_recording}` 与 `GlobalMockTransport`，无需 `windows-sys` 即可在 Linux、macOS 与 Windows 上无硬件完成测试与微基准。
- **可验证纯函数协议与算法核**：`protocol` 65B 帧编解码、可失败返回 `protocol::cfg::{try_write, write}`、紧凑 6KRO `KeyboardState`、128 项编译期 `ascii_key` 查表、`abs_coord_to_hid`（宽度同源偏置）、`segment_move_delta`（防溢出 `i64` 分片）、`validate_vid_pid_args`、`hid::parse_vid_pid_from_path` 与 `hid::is_device_gone_code`。
- **示例与原生诊断工具**：内置 7 个可运行示例（含交互式 `msdk_cli`）与 5 个纯原生工作区工具（`bench`、`latprobe`、`liveprobe`、`native-test`、`featprobe`）。
- **官方 DLL 同机对比与中文优先双语文档**：提供与官方 64 位 `msdk.dll` 的同机 5 轮交替头对头性能与 10 维易用性实测报告（`docs/benchmark.md`），并以简体中文 `README.md` 作为默认首页（保留英文版 `README.en.md`）。
- **验证与质量门禁**：单元与黄金帧回归（`tests/mock_hw.rs`）、14 类 `proptest` 属性测试（`tests/bug_properties.rs`）、Kani 有界模型检验（`tests/kani_proofs.rs`，13/13）、Verus 无界演绎规约（`verification/specs/kernel.rs`，31 verified, 0 errors）、Miri UB/泄漏检查、TCB 台账（`verification/tcb.toml`）、Criterion 微基准（`benches/hot_paths.rs`）与 GitHub Actions CI（MSRV `1.82`、`cargo-deny`、Clippy、测试、文档与 Miri）。
