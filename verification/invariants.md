# Implicit Invariants & Formal Verification Ledger (`msdk-rs`)

> All pure-kernel proofs share the exact production code (no `#[cfg(not(kani))]` forks). Zero `assume(false)` / `admit()` / `external_body` escapes.

## 1. Automated Scan Summary (`invariant_hunt.py --scan --json`)

- **Scanned files**: 38
- **Raw hotspots**: 179 (`tier1=75`, `tier2=104`, `unguarded=179` heuristic — note that `invariant_hunt.py` only inspects in-file tests, so cross-file Kani/Verus/Proptest coverage is mapped explicitly below).
- **By category**:
  - `narrowing-as-cast`: 102 (of which 21 are Verus ghost/spec conversions in `verification/specs/kernel.rs`)
  - `unsafe-safety-invariant`: 72 (Win32 FFI in `src/hid.rs`, `src/usbreset.rs`, `src/device/io.rs`, plus `tools/latprobe/src/main.rs`)
  - `runtime-assert-or-unreachable`: 3 (`tools/featprobe/src/main.rs`)
  - `concurrency-lock-or-select`: 2 (`src/mock.rs` `Arc<Mutex<Firmware>>`)

| File | Total | T1 | T2 | Category breakdown | Guarding / TCB status |
| --- | ---: | ---: | ---: | --- | --- |
| `src/hid.rs` | 65 | 48 | 17 | 48 unsafe, 17 cast | Pure parser `parse_vid_pid_from_path` verified (Kani + Proptest); Win32 `win_hid` registered in `tcb.toml` (`TCB-WIN32-HID-001`, `TCB-WIN32-HANDLE-002`, `TCB-WIN32-OVERLAPPED-003`, `TCB-WIN32-SETUPAPI-004`). |
| `verification/specs/kernel.rs` | 21 | 0 | 21 | 21 cast | Verus ghost/spec integer conversions (`as int`, `as u8`), SMT-checked (31 verified, 0 errors). |
| `tools/latprobe/src/main.rs` | 14 | 10 | 4 | 10 unsafe, 4 cast | Windows CLI latency probe (outside library pure kernel). |
| `src/device/config.rs` | 11 | 0 | 11 | 11 cast | `validate_vid_pid_args` verified (Kani + Proptest); `wr_enc_chunk` caps payload at `56 + 4 = 60 == MAX_PAYLOAD_LEN`. |
| `src/device/io.rs` | 9 | 8 | 1 | 8 unsafe, 1 cast | Windows `worker::set_time_critical` registered in `tcb.toml` (`TCB-WIN32-THREADPRIO-006`). |
| `src/device/keyboard.rs` | 9 | 0 | 9 | 9 cast | `KeyboardState` verified (Kani + Verus + Proptest); `ascii_key` LUT bounds guarded (`c >= 128`). |
| `src/mock.rs` | 7 | 0 | 7 | 5 cast, 2 lock | Exercised under Miri (`18/18 ok`, zero UB/leaks) and `mock_hw` (`25/25 ok`). |
| `src/protocol.rs` | 7 | 0 | 7 | 7 cast | `KeyboardReport::write_to`, `cfg::try_write`, `is_mdy_supported`, `parse_info_table`, `correct_factory_readback`, `led_mask`, `build_abs_cfg_frames`, `build_vid_pid_frames` verified (Kani + Verus + Proptest). |
| `src/device/mouse.rs` | 7 | 0 | 7 | 7 cast | `abs_coord_to_hid` & `segment_move_delta` verified (Kani + Verus + Proptest). Residual note: `get_curr_mouse_pos` narrows `i64 as i32`. |
| `src/usbreset.rs` | 6 | 6 | 0 | 6 unsafe | Windows `cfgmgr32` calls registered in `tcb.toml` (`TCB-WIN32-CFGMGR32-005`). |
| `src/device/mod.rs` | 6 | 0 | 6 | 6 cast | `Device::clone`/`Drop` verified by `bug_properties` & Miri. Residual note: `Device::random(i32::MIN, i32::MAX)` may wrap/overflow in debug on `(rand_u64() % span) as i32` when `span > i32::MAX`. |
| `src/sequence.rs` | 3 | 0 | 3 | 3 cast | Action count `usize as u32` (unit-tested & Miri-checked). |
| `tools/bench/src/main.rs` | 3 | 0 | 3 | 3 cast | CLI stats formatting. |
| `tools/featprobe/src/main.rs` | 3 | 3 | 0 | 3 assert | CLI hardware probe. |
| `src/profile.rs` | 2 | 0 | 2 | 2 cast | Resolution `u32 <-> i32` (unit-tested & Miri-checked). |
| `src/realdev.rs` | 2 | 0 | 2 | 2 cast | `vid_class` / `class_allowed` verified (Kani + Verus). |
| `tools/liveprobe/src/main.rs` | 2 | 0 | 2 | 2 cast | CLI hardware probe. |
| `src/humanized.rs` | 1 | 0 | 1 | 1 cast | ASCII-guarded `ch as u8`. |
| `src/lib.rs` | 1 | 0 | 1 | 1 cast | `vk_table::TRANSLATE[vk as usize]` total over `u8` (length 256). |

## 2. L0 Type-level Elimination

- Fixed 65-byte frame buffers (`&[u8; 65]` / `&mut [u8; 65]`) eliminate runtime length-mismatch panics across `protocol`.
- `ProtocolError::PayloadTooLong` & `ProtocolError::InvalidDeviceTable` turn formerly panicking frame writes / invalid pre-read tables into fallible `Result` values (`cfg::try_write`, `cfg::write`, `build_vid_pid_frames`).
- `Device(Arc<DeviceInner>)` moves `Drop` onto `DeviceInner` so `release_all()` runs solely when the last handle drops.
- `OpenMode` enum (`Scan`, `Port(u8)`, `VidPid { vid, pid }`) makes open filter precedence exhaustive at compile time.
- `HidTransport` trait isolates all Windows `unsafe` code inside `#[cfg(windows)]` modules (`src/hid.rs`, `src/usbreset.rs`, `src/device/io.rs`).

## 3. Orthogonal Verification Coverage Matrix

| Obligation | Symbol / Kernel | Kani (`tests/kani_proofs.rs`) | Verus (`verification/specs/kernel.rs`) | Proptest (`tests/bug_properties.rs`) | Miri | Status |
| --- | --- | --- | --- | --- | --- | --- |
| `CORE-001` | `protocol::KeyboardReport::write_to` | `verify_keyboard_report_write_to` (5.06s, 0/231 failed) | `lemma_filter_nonzero_len_and_elems`, `lemma_kb_report_invariants` | `prop_keyboard_report_compacts_sparse_usages` | covered via lib | `PROVED_UNDER_ASSUMPTIONS` (`TCB-MODEL-CORRESPONDENCE-007`) |
| `CORE-002` | `protocol::cfg::try_write` | `verify_cfg_try_write` (0.73s, `len <= 65`) | — | `prop_cfg_write_rejects_oversized_payload_without_panic` | covered via lib | `BOUNDED_COMPLETE` |
| `CORE-003` | `KeyboardState` | `verify_keyboard_state_6kro_sequence` (41.66s, 7 add + 2 rem) | `lemma_kb_empty_wf`, `lemma_kb_add_preserves_wf`, `lemma_kb_remove_preserves_wf`, `lemma_kb_sequence_wf` (unbounded seq) | `prop_keyboard_state_6kro_and_invalid_usages_no_panic` | covered via lib | `PROVED_UNDER_ASSUMPTIONS` (`TCB-MODEL-CORRESPONDENCE-007`) |
| `CORE-004` | `abs_coord_to_hid` | `verify_abs_coord_to_hid_bounds_and_bias` (1.15s, full `i32`), `verify_abs_coord_x_monotonic` (0.96s, 1920x1080), `verify_abs_coord_y_monotonic` (1.10s, 1920x1080) | `lemma_abs_coord_bounds_and_width_bias`, `lemma_abs_encode_monotonic`, `exec_abs_bias` (unbounded `int`) | `prop_abs_coord_bias_derived_from_width_both_axes` | covered via lib | `PROVED_UNDER_ASSUMPTIONS` (`TCB-MODEL-CORRESPONDENCE-007`) |
| `CORE-005` | `segment_move_delta` | `verify_segment_move_delta_step_and_conservation` (0.18s, full `i32`), `verify_segment_move_delta_full_sum_bounded` (1.58s, `[-1000,1000]`) | `lemma_segment_step_strict_decrease`, `lemma_segment_conservation`, `lemma_segment_count_bound` (≤261 steps, unbounded `int`) | `prop_move_r_segment_conservation_and_i32_extremes` | covered via lib | `PROVED_UNDER_ASSUMPTIONS` (`TCB-MODEL-CORRESPONDENCE-007`) |
| `CORE-006` | `validate_vid_pid_args`, `realdev::{vid_class, class_allowed}` | `verify_validate_vid_pid_args_rules` (1.77s, full `i32`), `verify_vid_class_inverse` (0.02s, full `u16`) | `lemma_vid_class_partition_and_inverse`, `exec_vid_class` | `prop_set_new_vid_pid_rejects_ffff_and_reserved` | covered via lib | `PROVED_UNDER_ASSUMPTIONS` (`TCB-MODEL-CORRESPONDENCE-007`) |
| `CORE-007` | `hid::parse_vid_pid_from_path` | `verify_parse_vid_pid_utf8_path_no_panic` (52.91s, `len <= 8` any UTF-8), `verify_parse_vid_pid_template_path_no_panic` (5.17s, 18B `vid_XXXXX&PID_YYYY` exact + overflow) | — | — (unit tests in `src/hid.rs`) | covered via lib | `BOUNDED_COMPLETE` |
| `CORE-008` | `protocol::{is_mdy_supported, parse_info_table, correct_factory_readback, led_mask, build_abs_cfg_frames, build_vid_pid_frames}` | `verify_protocol_pure_gates_and_frames` (2.37s, full `[u8; 65]`/`u16`) | `lemma_u16_le_roundtrip`, `lemma_vid_pid_table_roundtrip` | `prop_mdy_gate_34b_only`, `prop_vid_pid_frame_layout_and_independent_low_bytes`, `prop_factory_c216_readback_correction`, `prop_abs_cfg_polarity_and_inverted_slave_flag`, `prop_led_mask_at_byte_5_not_7` | covered via lib | `PROVED_UNDER_ASSUMPTIONS` (`TCB-MODEL-CORRESPONDENCE-007`) |
| `MEM-MIRI-001` | `msdk_rs` lib tests (`--features mock`) | — | — | — | `MIRIFLAGS="-Zmiri-disable-isolation" cargo +nightly miri test --lib --features mock` (18/18 passed, 3.98s, 0 UB, 0 leaks) | `TESTED` |

> Notes on Miri isolation: default Miri isolation rejects `clock_gettime(REALTIME)` (used by `device::rand_u64` for auth challenge nonce) and `std::fs::write` (used by `device::identity::tests::vid_class_and_ini_roundtrip`). All 18 library tests pass with `MIRIFLAGS="-Zmiri-disable-isolation"` **without** `-Zmiri-ignore-leaks`.

> Notes on Kani scope boundaries:
> - `verify_abs_coord_{x,y}_monotonic` fixes desktop `1920x1080` in CBMC because two symbolic 64-bit divisions exceed 60s under SAT bit-blasting; unbounded `(width, height) > 0` monotonicity is proved deductively in Verus `lemma_abs_encode_monotonic`.
> - `verify_parse_vid_pid_utf8_path_no_panic` bounds arbitrary UTF-8 input to `<= 8` bytes due to `core::str::from_utf8` symex cost (`run_utf8_validation`), complemented by `verify_parse_vid_pid_template_path_no_panic` (18B full `vid_XXXXX&PID_YYYY` exact parse & 5-digit overflow check).
> - `verify_segment_move_delta_full_sum_bounded` loops over `[-1000, 1000]`; arbitrary `i32` single-step decrease/conservation is proved in Kani and unbounded conservation + `<= 261` step bound is proved in Verus.

## 4. Win32 FFI TCB Boundary

All `unsafe` OS calls reside inside `#[cfg(windows)]` modules and are formally registered in [tcb.toml](tcb.toml):

- `TCB-WIN32-HID-001`: `HidD_GetAttributes`, `HidD_GetFeature`, `HidD_SetFeature`, `HidD_GetPreparsedData`, `HidP_GetCaps`, `HidD_FreePreparsedData`, `HidD_GetHidGuid`
- `TCB-WIN32-HANDLE-002`: `CreateFileW`, `CloseHandle`, `CreateEventW`, `GetCursorPos`, `GetLastError`
- `TCB-WIN32-OVERLAPPED-003`: `DeviceIoControl(IOCTL_HID_GET_FEATURE)`, `WaitForSingleObject`, `CancelIoEx`, `GetOverlappedResult` (residual risk noted if kernel driver ignores `CancelIoEx` past 100ms drain)
- `TCB-WIN32-SETUPAPI-004`: `SetupDiGetClassDevsW`, `SetupDiEnumDeviceInterfaces`, `SetupDiGetDeviceInterfaceDetailW`, `SetupDiDestroyDeviceInfoList`
- `TCB-WIN32-CFGMGR32-005`: `CM_Locate_DevNodeW`, `CM_Get_Parent`, `CM_Reenumerate_DevNode`
- `TCB-WIN32-THREADPRIO-006`: `GetCurrentThread`, `SetThreadPriority`, `GetCurrentProcess`, `SetProcessPriorityBoost`
- `TCB-MODEL-CORRESPONDENCE-007`: manual correspondence between `verification/specs/kernel.rs` Verus models and `src/` (keeps `Cargo.toml` free of `vstd`).

Native Windows runtime validation remains an ignored hardware smoke suite (`tests/native_hw.rs`). On macOS/Linux, these APIs are unreachable and cannot be proved by Miri or Kani CBMC (`PROVED_UNDER_ASSUMPTIONS`).
