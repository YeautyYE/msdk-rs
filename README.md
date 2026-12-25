# msdk-rs

[English](README.md) | [简体中文](README.zh-CN.md)

![MSRV 1.82](https://img.shields.io/badge/MSRV-1.82-blue)
![Edition 2021](https://img.shields.io/badge/edition-2021-blue)
![License MIT](https://img.shields.io/badge/license-MIT-green)
![Zero Vendor DLL](https://img.shields.io/badge/vendor_DLL-none-brightgreen)
![Cross-Platform Mock](https://img.shields.io/badge/mock-Linux%20%7C%20macOS%20%7C%20Windows-informational)

**Cross-platform native Rust driver for Yijianshu (Feiyilai / msdk) single- and dual-head USB HID boxes — zero proprietary DLL dependency.**

`msdk-rs` communicates directly with the device's vendor HID collection (`usagePage = 0xFFA0`, `usage = 1`, fixed 65-byte feature reports) via `windows-sys` on Windows, and ships an isolated in-memory firmware simulator (`--features mock`) so development, property testing, benchmarking, and CI run on **Linux, macOS, and Windows** without physical hardware.

---

## Highlights

- **Zero proprietary DLLs**: No bundling, loading, or symbol resolution of vendor binaries. Windows uses shared HID handles (`FILE_SHARE_READ | FILE_SHARE_WRITE`) so multiple processes can coexist cleanly.
- **Auto-discovery by HID fingerprint**: `OpenOptions::default()` scans any attached box matching `usagePage = 0xFFA0` / `usage = 1`, whether it uses the factory default VID/PID (`0xC216/0x0102` master + `0xC216/0x0209` slave for dual-head; `0xC216/0x0301` for single-head) or a customized VID/PID.
- **Full 67-API coverage + ergonomic layer**: Covers all 66 exported `M_*` equivalents (plus notes on missing `M_GetProdStr`) alongside `Sequence`, `discovery`, `DeviceProfile`, `Humanizer`, `realdev` (14-entry real-device catalog & VID class rules), calibration, `Hotkey`, `diagnostics()`, and `reconnect()`.
- **Cross-platform by design**: `windows-sys = "0.61"` is strictly gated under `[target.'cfg(windows)'.dependencies]`. `HidTransport`, `Device::from_transport`, and `MockTransport` carry zero OS dependencies.
- **Low-latency & resilient Windows transport**: Dedicated `THREAD_PRIORITY_TIME_CRITICAL` I/O worker with a 64-slot pool, OVERLAPPED `GetFeature` with `CancelIoEx` timeouts, 1 s idle keepalive, unified `DeviceGone` classification (`2|5|31|433|1167|1617`), and atomic `IoStats`.
- **Safe, minimal core**: Public APIs expose zero `unsafe`, library lints deny `unwrap_used`/`panic`, all Win32 FFI is isolated to platform modules, and pure protocol/math kernels are verified with `proptest`, Kani, Verus, and Miri.

---

## Why `msdk-rs` vs. Official SDK

Head-to-head comparison against the official 64-bit vendor `msdk.dll` (121,856 bytes, PE32+ x86-64, header `msdk.h` + official usage notes), tested on the same Windows 10 Pro host (Intel Core i7-10750H @ 2.60 GHz, 15.8 GiB RAM, `rustc 1.96.0`, dual-head hardware fw `0x7407` with customized VID/PID).

### 1. Ergonomics & Engineering Comparison (10 Dimensions)

| Dimension | Official Vendor SDK (`msdk.dll`) | `msdk-rs` (Native Rust) |
| --- | --- | --- |
| Distribution & Dependencies | Ships closed-source DLL (`121,856 B` x64 / `90,112 B` x86). Notes instruct copying DLL into `system32` / `syswow64` (or app directory) for script hosts. | **0 B external DLLs** — pure static Rust crate (`windows-sys` only on Windows). Zero DLL placement or `LoadLibrary` (`1.792 ms` cold load) issues. |
| Architecture / Bitness | Vendor notes recommend the 32-bit DLL (`x86`-only app); 64-bit DLL restricts apps to `x64`. | Compiles natively for any Rust target (`x86_64`, `i686`, `aarch64`); cross-platform mock works on Linux/macOS/Windows. |
| Discovery & Multi-Process | `M_Open(1)` returns `-1` (`INVALID_HANDLE_VALUE`) on a box with customized VID/PID; requires `M_ScanAndOpen()` or explicit VID/PID. Exclusive handle: second open fails with `-1` (`scan` and `vidpid`). | `OpenOptions::default()` auto-discovers any box by HID fingerprint (`0xFFA0 / usage 1`). Shared handle (`FILE_SHARE_READ \| FILE_SHARE_WRITE`): **dual-open verified working** on both handles. |
| Error Handling | Raw integer return codes (`0`, `-1`, `-2`, `-10`, `-11`, `-20`, `-21`). Calling `M_SetParam(h, p, 0, 0)` silently returns `0` then **crashes the host process** with `0xc0000094` (`STATUS_INTEGER_DIVIDE_BY_ZERO`) on `M_KeyPress2`. | Typed `MsdkResult<T>` (`MsdkError` classifies `DeviceGone`, `Timeout`, `Api`, `Open`, `NotReady`). `random(min, max)` guards `max <= min` safely; zero-delay is the default. |
| Resource Lifetime (RAII) | Manual `M_Close(h)` required; early return or crash leaks the handle and can leave keys stuck down. | `Device(Arc<DeviceInner>)` — automatic `release_all()` and handle close on last `Drop`. |
| Thread Safety | No documented concurrency contract on raw `HANDLE` or global DLL state. | `Device: Clone + Send + Sync`; **4 threads × 10 concurrent `caps_lock_led()` = 40/40 OK** (`289.554 ms`, `0` errors). |
| Timeouts & Hot-Plug Recovery | Synchronous blocking calls with no built-in timeout, keepalive, or reconnect helper. | Dedicated `TIME_CRITICAL` worker, `OVERLAPPED` `GetFeature` + `CancelIoEx` timeout, 1 s keepalive, `DeviceGone` classification, and `reconnect()`. |
| Hardware-Free Dev / CI | Windows + physical box required; cannot run unit tests or CI on Linux/macOS. | `--features mock` in-memory firmware simulator (`MockTransport`) runs `proptest`, Miri, Kani, and Verus across Linux/macOS/Windows. |
| Timing / Humanization | Built-in `10–900 ms` random delays enabled by default via `M_InitParam` (must call `M_SetParam` to lower, and `(0, 0)` crashes). | **Zero artificial delay by default**; opt in to configurable human-like pacing anytime via `dev.humanized()`. |
| High-Level Ergonomics | Flat 67-function C API; missing `M_GetProdStr` export in 64-bit DLL; raw VK/HID integers. | Typed `Key`/`Vk`/`MouseButton`/`Hotkey`, `Sequence`, `discovery`, `DeviceProfile`, `realdev` (14-entry catalog), pixel calibration, and `diagnostics()`. |

### 2. Side-by-Side API Usage

**Official C/FFI (`msdk.dll`)**

```c
HMODULE dll = LoadLibraryW(L"msdk.dll");
// Must manage 32/64-bit DLL placement, LoadLibrary, and GetProcAddress boilerplate.
HANDLE h = M_Open(1);            // Returns -1 if box VID/PID was customized!
if (h == INVALID_HANDLE_VALUE) h = M_ScanAndOpen();
if (h == INVALID_HANDLE_VALUE) return -1;
// Default M_InitParam adds 50-80ms per key press; M_SetParam(h, 0, 0, 0) crashes (0xc0000094)!
M_SetParam(h, 0, 0, 1);          // Minimum non-crashing interval workaround
if (M_KeyPress2(h, VK_F12, 1) != 0) { M_Close(h); return -1; }
M_ResolutionUsed(h, 2560, 1600);
M_MoveTo3_D(h, 800, 600);
M_ReleaseAllKey(h);              // Easy to forget on early returns
M_Close(h);                      // Manual cleanup required
```

**`msdk-rs` (Native Rust)**

```rust
use msdk_rs::keys::{Key, Vk};
use msdk_rs::{MsdkResult, OpenOptions};

fn main() -> MsdkResult<()> {
    let dev = msdk_rs::open(OpenOptions::default())?; // Auto-discovers via 0xFFA0/1, zero DLL
    dev.key_press(Vk::from(Key::F12), 1)?;            // Zero artificial delay, safe by default
    dev.resolution_used(2560, 1600)?;
    dev.move_to3_d(800, 600)?;
    Ok(()) // Automatic release_all() & close on last Drop
}
```

### 3. Same-Host Head-to-Head Performance (5 Alternating Rounds, 0 Errors)

Measured on the same Windows 10 Pro machine with reversed odd/even round ordering (`[0,1,2,3]` / `[3,2,1,0]`), `--release` (`opt-level = 3`, `lto = "fat"`), `black_box`, and strict return-code checking (`errors = 0` across all rows). Full `[min..max]` ranges, streaming p50/p90/p99/max percentiles, and methodology are in [`docs/benchmark.md`](docs/benchmark.md).

| Operation | Official Default (`M_InitParam`) | Official Min-Delay (`M_SetParam 0,1`)* | `msdk-rs` Worker (default) | `msdk-rs` Direct (`io_thread=false`) | Speedup vs. Official Default (Worker / Direct) |
| --- | ---: | ---: | ---: | ---: | ---: |
| `open_close` (excl. `1.792 ms` DLL load) | 88.180 ms | 91.934 ms | **23.998 ms** | **21.638 ms** | **3.67× / 4.08×** |
| `key_press(VK_LSHIFT)` | 91.774 ms | 16.688 ms | **17.275 ms** | **16.626 ms** | **5.31× / 5.52×** |
| `key_press(VK_F12)` | 91.945 ms | 16.528 ms | **17.017 ms** | **16.513 ms** | **5.40× / 5.57×** |
| `move_r(32767, 0)` | 9092.076 ms | 2123.127 ms | **2129.818 ms** | **2040.151 ms** | **4.27× / 4.46×** |
| `mouse_wheel(±1)` pair | 15.189 ms | 15.026 ms | 15.510 ms | 15.114 ms | ~1× (2-packet floor) |
| `move_r(±50, ±25)` avg | 7.708 ms | 7.574 ms | 7.762 ms | 7.511 ms | ~1× (USB floor) |
| `move_to3_d(400↔420)` avg | 8.038 ms | 8.222 ms | 8.586 ms | 7.982 ms | ~1× (USB floor) |
| `move_to3(400↔420)` avg | 8.325 ms | 8.014 ms | 8.664 ms | 8.384 ms | ~1× (USB floor) |
| `caps_lock_led` | 7.710 ms | 7.288 ms | 8.152 ms | 7.138 ms | ~1× (USB floor) |
| 100× `move_r` stream p50 (`n=500`) | 7.686 ms (128.2/s) | 7.668 ms (128.6/s) | 7.999 ms (123.4/s) | **7.651 ms (129.2/s)** | ~1× (USB floor) |

\* `M_SetParam(h, type, 0, 0)` returns `0` on the official 64-bit DLL but crashes the process (`0xc0000094`) on `M_KeyPress2`, so `(0, 1)` is used as its fastest non-crashing setting. To avoid unintended UI clicks/typing on an unattended desktop, `left_click` and `key_input` were intentionally omitted from this automated head-to-head run.

---

## Architecture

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
|  protocol (65B frame codecs, cfg::try_write/write, InfoTable)     |
|  KeyboardState (6KRO) | ascii_key (const LUT) | vk_to_hid         |
|  abs_coord_to_hid | segment_move_delta | validate_vid_pid_args    |
+-------------------------------------------------------------------+
                                  |
                                  v
+-------------------------------------------------------------------+
|                     Transport Multiplexer (io.rs)                 |
|  primary (AtomicBool fast-path, zero RwLock on steady-state I/O)  |
|  +-----------------+   +-------------------+   +---------------+  |
|  | Custom (dyn     |   | Windows Direct    |   | Windows       |  |
|  | HidTransport)   |   | HidDevice (sync)  |   | Worker Thread |  |
|  +-----------------+   +-------------------+   | TIME_CRITICAL |  |
|          |                                     | OVERLAPPED    |  |
|          v                                     | 1s keepalive  |  |
|  MockTransport / GlobalMockTransport           +---------------+  |
|  (feature="mock", Linux/macOS/Windows)                            |
+-------------------------------------------------------------------+
```

Deep dive: [`docs/architecture.md`](docs/architecture.md) · Protocol spec & 67-API map: [`docs/protocol.md`](docs/protocol.md) · Device catalog: [`docs/real-devices.md`](docs/real-devices.md).

---

## Quick Start

### 1. Native Windows hardware

```rust
use msdk_rs::keys::{Key, Vk};
use msdk_rs::{protocol, MsdkResult, OpenOptions};

fn main() -> MsdkResult<()> {
    // Auto-discovers any attached box by HID fingerprint (0xFFA0 / usage 1)
    let dev = msdk_rs::open(OpenOptions::default())?;
    let a = Vk::from(Key::A);
    dev.key_down(a)?;
    dev.key_up(a)?;
    dev.move_r(100, 0)?;

    // Single-frame absolute positioning (0-error across full screen)
    dev.resolution_used(2560, 1600)?;
    dev.move_to3_d(800, 600)?;

    // Safe fallible config frame encoding (returns Err if payload > 60 bytes)
    let mut frame = [0u8; 65];
    protocol::cfg::write(&mut frame, &[0x08, 0x09])?;
    Ok(())
}
```

### 2. Cross-platform custom transport / isolated mock (`feature = "mock"`)

```rust
use std::sync::Arc;
use msdk_rs::keys::{Key, Vk};
use msdk_rs::mock::MockTransport;
use msdk_rs::{Device, MsdkResult, OpenOptions};

fn main() -> MsdkResult<()> {
    let transport = Arc::new(MockTransport::new()); // Zero global lock contention
    let dev = Device::from_transport(transport, OpenOptions::default())?;

    dev.key_press(Vk::from(Key::A), 1)?;
    dev.resolution_used(1920, 1080)?;
    dev.move_to3_d(300, 250)?;
    assert_eq!(dev.serial()?, "A286791");
    Ok(())
}
```

---

## CLI & Diagnostic Tools

### Interactive CLI (`examples/msdk_cli.rs`)

```bash
# Windows native build (avoid --all-features when targeting real hardware,
# because `mock` enables the in-memory simulator).
cargo build --release --example msdk_cli

# Or cross-platform sandbox run:
cargo run --release --features mock --example msdk_cli -- info
```

Subcommands:

| Group | Commands |
| --- | --- |
| Info & Identity | `list`, `info`, `leds`, `realdev`, `realdev brands`, `ini load [path]`, `ini save [path]` |
| Keyboard | `key press <keys...>`, `key down <key>`, `key up <key>`, `key state <key>`, `key hotkey <combo>`, `key type <text>` |
| Mouse | `mouse pos`, `mouse move <dx> <dy>`, `mouse abs <x> <y>`, `mouse click <btn> [n]`, `mouse dblclick <btn>`, `mouse down/up <btn>`, `mouse wheel <delta>`, `mouse calibrate [x] [y]`, `mouse absconfig <on\|off>` |
| Management | `reboot`, `realdev random`, `setvidpid <vid> <pid> [sv] [sp]`, `reset`, `prodstr <name>` |

Global flags: `--width <px>` / `--height <px>` (default `2560`×`1600`) for absolute move scaling.

### Examples (`examples/`)

- `msdk_cli` — full interactive CLI demo
- `open_and_move` — open and basic relative motion
- `keyboard` — key presses, modifiers, and string input
- `absolute_move` — resolution setup and single-frame `move_to3_d`
- `multithread` — sharing cloned `Device` handles across threads
- `change_real_device` — identify → pick matching VID class → apply → reboot workflow
- `features` — `Sequence`, `discovery`, `DeviceProfile`, `Humanizer`, diagnostics, and calibration

### Native Diagnostic Tools (`tools/`)

All tools are pure native (zero proprietary DLL dependencies):

| Tool | Purpose | Run (Windows) |
| --- | --- | --- |
| `tools/bench` | Native hardware latency & throughput benchmark (`--rounds`/`--warmup`/`--width`/`--height`/`--io-thread`/`--only`, p50/p95/p99/mean, `black_box`, error counts) | `cargo run --release --manifest-path tools/bench/Cargo.toml -- --rounds 5` |
| `tools/latprobe` | USB round-trip decomposition, scheduler attribution (`--e-only`), idle suspend (`--idle`), worker-vs-direct A/B (`--ab`), batch probe (`--batch`) | `cargo run --release --manifest-path tools/latprobe/Cargo.toml -- --ab` |
| `tools/liveprobe` | Hardware ground-truth verifier (identity, LED mask `[5]`, absolute coordinates, config round-trip, `0xCC` stress) | `cargo run --release --manifest-path tools/liveprobe/Cargo.toml` |
| `tools/native-test` | Adaptive end-to-end hardware smoke test suite | `cargo run --release --manifest-path tools/native-test/Cargo.toml` |
| `tools/featprobe` | High-level feature probe (`discovery`, `diagnostics`, `sequence`, `hotkey`, `profile`, `calibrate`, `reconnect`) | `cargo run --release --manifest-path tools/featprobe/Cargo.toml` |

---

## Mock Sandbox (No Hardware Required)

Enable `feature = "mock"` to run full regression tests against an in-memory firmware simulator on Linux, macOS, or Windows:

```bash
cargo test --features mock
cargo test --test mock_hw --features mock
cargo test --test bug_properties --features mock
```

- `MockTransport::new()` creates an isolated firmware instance (safe for parallel tests).
- `MockTransport::without_recording()` disables frame recording for clean microbenchmarks.
- `GlobalMockTransport` backs `msdk_rs::open()` when `mock` is enabled (set `MSDK_RS_MOCK=0` to disable at runtime).
- Supports `inject_busy(n)` (`0xCC` retry testing), `set_mdy_supported(bool)` (34B vs 32B table gating), and byte-exact golden-frame assertions.

---

## Performance vs. Physical Hardware

`msdk-rs` benchmarks its software overhead directly against the physical USB HID hardware floor (full tables and methodology in [`docs/benchmark.md`](docs/benchmark.md)):

### 1. Real Hardware Round-Trip (Dual-Head Box, fw `0x7407`)

- **USB EP0 physical floor**: Single-command round-trip p50 is **~7.65–8.0 ms** (`SetFeature` ≈ 7.5–8.5 ms dominates; `GetFeature` ≈ 0.17 ms). Single-frame multi-command batching is **not supported by firmware `0x7407`** (trailing bytes are silently ignored; see [`docs/protocol.md`](docs/protocol.md) §6).
- **vs. official 64-bit `msdk.dll` (same-host, 5 alternating rounds, 0 errors)**: **3.67–5.57× faster** than official defaults on `open_close` (`88.2 → 21.6–24.0 ms`), `key_press` (`91.8 → 16.5–17.3 ms`), and `move_r(32767, 0)` (`9092 → 2040–2130 ms`); matches or slightly edges official `M_SetParam(0, 1)` on single-packet USB-floor ops (see table above and [`docs/benchmark.md`](docs/benchmark.md)). Opt in to human-like pacing anytime via `dev.humanized()`.
- **Worker thread vs. direct synchronous I/O**: On an idle host, direct mode saves `~0.35 ms/cmd` (`7.65` vs `8.00 ms` p50). Under OS scheduling contention (`tools/latprobe`), the default `THREAD_PRIORITY_TIME_CRITICAL` worker cuts scheduling tails dramatically: mean **-25%** (`11.6 → 8.7 ms`), p99 **-73%** (`70.0 → 18.7 ms`), max **-86%**, throughput **+33%** (`86 → 114 cmd/s`).

### 2. Driver Software Overhead vs. Hardware Floor (`benches/hot_paths.rs`)

Measured on Apple M4 Max (`rustc 1.91.1`, `opt-level = 3`, `lto = "fat"`, `black_box`, zero errors, 9 alternating rounds) and compared directly against the **~7.8 ms (`7,800,000 ns`)** USB hardware round-trip:

| Software Hot Path | Measured Latency (median) | Share of 7.8 ms USB Floor | Notes |
| --- | ---: | ---: | --- |
| Single command submit (direct transport) | **27.4 ns** | **0.00035%** | Zero `RwLock` on steady-state I/O |
| Single command submit (no firmware lock) | **19.8 ns** | **0.00025%** | Transport & frame-encoding path |
| `move_r(32767, 0)` (261 segments encoded) | **6.02 µs** | **0.00030%** * | *vs. 261 × 7.8 ms = `2.04 s` USB floor |
| `path_vid_pid_filter` (×32 HID paths) | **546.9 ns** | 0.007% | Zero-allocation ASCII byte scanner |
| `hotkey_parse` (×12 combos) | **327.5 ns** | 0.004% | Allocation-free parsing |
| `ascii_key` (all 256 byte values) | **126.9 ns** | 0.002% | 128-entry compile-time lookup table |
| `keyboard_6kro_encode` (×8 frames) | **26.1 ns** | 0.0003% | Compact 6KRO non-zero packing |
| `abs_coord_to_hid` (×8 coordinates) | **13.0 ns** | 0.0002% | Checked integer scaling with width bias |

> Host software overhead is **5 orders of magnitude below** the USB hardware floor. On real Windows hardware, keep the default `io_thread: true` (`TIME_CRITICAL`) to minimize OS scheduling jitter.

```bash
cargo bench --bench hot_paths --features mock
```

---

## Testing & Formal Verification

Core protocol, keyboard state machine, coordinate math, and validation logic are extracted as pure kernels verified across multiple layers (details in [`docs/verification.md`](docs/verification.md)):

| Layer | Command | Result | Status |
| --- | --- | --- | --- |
| Unit & golden-frame mock | `cargo test --lib --features mock` / `--test mock_hw --features mock` | lib `18 passed`, `mock_hw` `25 passed`, `native_hw` `6` `#[ignore]` hardware tests | `TESTED` |
| Property-based tests (14 bug classes) | `cargo test --test bug_properties --features mock` | `15 passed` (`14 × 512` = 7,168+ generated cases + deterministic marker check) | `TESTED` |
| Miri UB & leak check | `MIRIFLAGS="-Zmiri-disable-isolation" cargo +nightly miri test --lib --features mock` | `18 passed; 0 failed` (zero UB, zero leaks) | `TESTED` |
| Kani bounded model checking | `cargo kani --tests --features mock` | `13 / 13` harnesses `VERIFICATION:- SUCCESSFUL` | `BOUNDED_COMPLETE` / `PROVED_UNDER_ASSUMPTIONS` |
| Verus deductive proofs | `verus verification/specs/kernel.rs` | `31 verified, 0 errors` (0 admits / 0 assumes / 0 `external_body`) | `PROVED_UNDER_ASSUMPTIONS` |

- Unverified Win32 FFI calls and the standalone Verus model correspondence assumption are documented in [`verification/tcb.toml`](verification/tcb.toml).
- The full invariant inventory lives in [`verification/invariants.md`](verification/invariants.md).

---

## Known Behaviors & Limits

- **Factory default VID/PID**: Dual-head boxes ship as `0xC216/0x0102` (master) + `0xC216/0x0209` (slave); single-head boxes ship as `0xC216/0x0301`. Devices encountered in the wild may carry customized VID/PIDs — `OpenOptions::default()` discovers any of them automatically via `usagePage = 0xFFA0` / `usage = 1`.
- **Relative move segment cap & OS scaling**: Firmware caps each relative report to `±126`, and Windows pointer acceleration scales relative deltas (~2.25–2.4×). Use `move_to3_d` for accurate long-distance positioning (~10 ms single packet).
- **Changing VID/PID requires power-cycling**: Writing updates the internal device table immediately (verified by readback), but USB descriptors seen by Device Manager / PnP only refresh after **physically unplugging and replugging the box** (or rebooting the host). Soft re-enumeration (`reboot_device`) does not refresh descriptors.
- **Console session only**: Hardware input targets the physical console session; RDP sessions do not reflect the box-driven cursor in `get_curr_mouse_pos2()`.
- **Capability-gated commands**: Features not verified on supporting hardware (`set_prod_str`, `set_user_data` derived slots, password/crypto family) remain strictly gated behind device auth flags and are marked `⚠` in [`docs/protocol.md`](docs/protocol.md).

---

## Repository Layout

```text
src/                 Core driver library (protocol, hid, device, mock, high-level helpers)
tests/               mock_hw.rs, native_hw.rs, bug_properties.rs, kani_proofs.rs
benches/             hot_paths.rs (Criterion software-overhead benchmarks)
examples/            7 runnable examples including msdk_cli
tools/               5 pure-native tools (bench, latprobe, liveprobe, native-test, featprobe)
verification/        Verus specs (specs/kernel.rs), invariants.md, tcb.toml
docs/                protocol.md, architecture.md, benchmark.md, real-devices.md, verification.md
.github/             Cross-platform CI workflow (MSRV 1.82, cargo-deny, Miri) and templates
```

---

## License

Licensed under the [MIT License](LICENSE).
