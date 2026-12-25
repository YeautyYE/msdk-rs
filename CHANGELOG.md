# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-12-25

### Added
- **Cross-platform native HID driver for Yijianshu (Feiyilai / msdk) boxes**:
  Communicates directly over 65-byte vendor HID feature reports
  (`usagePage = 0xFFA0`, `usage = 1`) with zero proprietary DLL dependency.
- **HID fingerprint auto-discovery**: `OpenOptions::default()` discovers any
  attached box matching `0xFFA0` / `usage = 1` regardless of factory
  (`0xC216/0x0102`, `0xC216/0x0301`) or customized VID/PID, with optional
  `Some(vid)` / `Some(pid)` filtering and `OpenMode::VidPid`.
- **Full 67-API mapping & ergonomic layer**: Covers 66 exported `M_*`
  equivalents (with notes on missing `M_GetProdStr`) plus `Sequence`,
  `discovery`, `DeviceProfile`, `Humanizer`, `realdev` (14-entry real-device
  catalog & VID tail-class rules), absolute calibration, `Hotkey`,
  `diagnostics()`, and `reconnect()`.
- **Low-latency Windows transport**: Shared HID handle opening
  (`FILE_SHARE_READ | FILE_SHARE_WRITE`), default `THREAD_PRIORITY_TIME_CRITICAL`
  I/O worker with a 64-slot pool, OVERLAPPED `GetFeature` with `CancelIoEx`
  timeouts, 1 s idle keepalive, unified `DeviceGone` classification
  (`2|5|31|433|1167|1617`), and atomic `IoStats`.
- **Cross-platform `mock` sandbox**: `HidTransport` trait,
  `Device::from_transport`, isolated `MockTransport::{new, without_recording}`,
  and `GlobalMockTransport` allow full testing and benchmarking on Linux, macOS,
  and Windows without `windows-sys`.
- **Pure verifiable protocol & math kernels**: `protocol` frame codecs,
  fallible `protocol::cfg::{try_write, write}`, compact 6KRO `KeyboardState`,
  128-entry compile-time `ascii_key` lookup table, `abs_coord_to_hid`
  (width-derived bias), `segment_move_delta` (overflow-safe `i64` clamping),
  `validate_vid_pid_args`, `hid::parse_vid_pid_from_path`, and
  `hid::is_device_gone_code`.
- **Tools & examples**: 7 runnable examples (including `msdk_cli`) and 5
  pure-native workspace tools (`bench`, `latprobe`, `liveprobe`, `native-test`,
  `featprobe`).
- **Verification & quality gates**: Unit and golden-frame tests
  (`tests/mock_hw.rs`), 14 `proptest` suites (`tests/bug_properties.rs`),
  Kani bounded proofs (`tests/kani_proofs.rs`, 13/13), Verus deductive specs
  (`verification/specs/kernel.rs`, 31 verified, 0 errors), Miri UB/leak checks,
  TCB ledger (`verification/tcb.toml`), Criterion microbenchmarks
  (`benches/hot_paths.rs`), bilingual READMEs, and GitHub Actions CI
  (MSRV `1.82`, `cargo-deny`, clippy, tests, docs, Miri).
