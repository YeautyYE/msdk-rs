# 隐式不变量与形式化验证台账（`msdk-rs`）

> 所有纯函数核的证明均直接作用于生产代码（无 `#[cfg(not(kani))]` 分叉）。零 `assume(false)` / `admit()` / `external_body` 绕过。

## 1. 自动化扫描摘要（`invariant_hunt.py --scan --json`）

- **扫描文件数**：38
- **原始热点总数**：179（`tier1=75`、`tier2=104`；启发式标注 `unguarded=179` 是因为扫描器仅检查同文件单测，跨文件 Kani / Verus / Proptest 覆盖在下表逐项映射）。
- **按类别分布**：
  - `narrowing-as-cast`：102（其中 21 处为 `verification/specs/kernel.rs` 中的 Verus ghost/spec 类型转换）
  - `unsafe-safety-invariant`：72（位于 `src/hid.rs`、`src/usbreset.rs`、`src/device/io.rs` 的 Win32 FFI，以及 `tools/latprobe/src/main.rs`）
  - `runtime-assert-or-unreachable`：3（`tools/featprobe/src/main.rs`）
  - `concurrency-lock-or-select`：2（`src/mock.rs` 中的 `Arc<Mutex<Firmware>>`）

| 文件 | 总数 | T1 | T2 | 类别明细 | 守护 / TCB 状态 |
| --- | ---: | ---: | ---: | --- | --- |
| `src/hid.rs` | 65 | 48 | 17 | 48 unsafe, 17 cast | 纯解析函数 `parse_vid_pid_from_path` 已通过 Kani + Proptest 验证；Win32 `win_hid` 已登记至 `tcb.toml`（`TCB-WIN32-HID-001`、`TCB-WIN32-HANDLE-002`、`TCB-WIN32-OVERLAPPED-003`、`TCB-WIN32-SETUPAPI-004`）。 |
| `verification/specs/kernel.rs` | 21 | 0 | 21 | 21 cast | Verus ghost/spec 整数转换（`as int`、`as u8`），已由 SMT 校验（31 verified, 0 errors）。 |
| `tools/latprobe/src/main.rs` | 14 | 10 | 4 | 10 unsafe, 4 cast | Windows 命令行延迟探针（位于库纯函数核之外）。 |
| `src/device/config.rs` | 11 | 0 | 11 | 11 cast | `validate_vid_pid_args` 已通过 Kani + Proptest 验证；`wr_enc_chunk` 将负载上限限定在 `56 + 4 = 60 == MAX_PAYLOAD_LEN`。 |
| `src/device/io.rs` | 9 | 8 | 1 | 8 unsafe, 1 cast | Windows `worker::set_time_critical` 已登记至 `tcb.toml`（`TCB-WIN32-THREADPRIO-006`）。 |
| `src/device/keyboard.rs` | 9 | 0 | 9 | 9 cast | `KeyboardState` 已通过 Kani + Verus + Proptest 验证；`ascii_key` 查表越界由 `c >= 128` 分支守护。 |
| `src/mock.rs` | 7 | 0 | 7 | 5 cast, 2 lock | 已通过 Miri（`18/18 ok`，零 UB、零泄漏）与 `mock_hw`（`25/25 ok`）检验。 |
| `src/protocol.rs` | 7 | 0 | 7 | 7 cast | `KeyboardReport::write_to`、`cfg::try_write`、`is_mdy_supported`、`parse_info_table`、`correct_factory_readback`、`led_mask`、`build_abs_cfg_frames`、`build_vid_pid_frames` 已通过 Kani + Verus + Proptest 验证。 |
| `src/device/mouse.rs` | 7 | 0 | 7 | 7 cast | `abs_coord_to_hid` 与 `segment_move_delta` 已通过 Kani + Verus + Proptest 验证。残余说明：`get_curr_mouse_pos` 将 `i64 as i32` 窄化。 |
| `src/usbreset.rs` | 6 | 6 | 0 | 6 unsafe | Windows `cfgmgr32` 调用已登记至 `tcb.toml`（`TCB-WIN32-CFGMGR32-005`）。 |
| `src/device/mod.rs` | 6 | 0 | 6 | 6 cast | `Device::clone`/`Drop` 已通过 `bug_properties` 与 Miri 验证。残余说明：`Device::random(i32::MIN, i32::MAX)` 在 `span > i32::MAX` 时 `(rand_u64() % span) as i32` 可能在 debug/运算语义下产生窄化回绕。 |
| `src/sequence.rs` | 3 | 0 | 3 | 3 cast | 动作计数 `usize as u32`（已通过单测与 Miri 检验）。 |
| `tools/bench/src/main.rs` | 3 | 0 | 3 | 3 cast | CLI 统计格式化。 |
| `tools/featprobe/src/main.rs` | 3 | 3 | 0 | 3 assert | CLI 真机探测工具。 |
| `src/profile.rs` | 2 | 0 | 2 | 2 cast | 分辨率 `u32 <-> i32` 转换（已通过单测与 Miri 检验）。 |
| `src/realdev.rs` | 2 | 0 | 2 | 2 cast | `vid_class` / `class_allowed` 已通过 Kani + Verus 验证。 |
| `tools/liveprobe/src/main.rs` | 2 | 0 | 2 | 2 cast | CLI 真机探测工具。 |
| `src/humanized.rs` | 1 | 0 | 1 | 1 cast | 经 ASCII 判定的 `ch as u8`。 |
| `src/lib.rs` | 1 | 0 | 1 | 1 cast | `vk_table::TRANSLATE[vk as usize]` 对 `u8` 全域总定义（长度 256）。 |

## 2. L0 类型级消除

- 固定 65 字节帧缓冲（`&[u8; 65]` / `&mut [u8; 65]`）在编译期消除了 `protocol` 中的长度不匹配 panic。
- `ProtocolError::PayloadTooLong` 与 `ProtocolError::InvalidDeviceTable` 将原本可能 panic 的写帧与非法预读表转为可失败 `Result`（`cfg::try_write`、`cfg::write`、`build_vid_pid_frames`）。
- `Device(Arc<DeviceInner>)` 将 `Drop` 下沉至 `DeviceInner`，确保 `release_all()` 仅在最后一份句柄释放时执行。
- `OpenMode` 枚举（`Scan`、`Port(u8)`、`VidPid { vid, pid }`）在编译期穷举打开过滤优先级。
- `HidTransport` trait 将全部 Windows `unsafe` 代码隔离在 `#[cfg(windows)]` 模块（`src/hid.rs`、`src/usbreset.rs`、`src/device/io.rs`）内。

## 3. 正交验证覆盖矩阵

| 义务编号 | 符号 / 内核 | Kani（`tests/kani_proofs.rs`） | Verus（`verification/specs/kernel.rs`） | Proptest（`tests/bug_properties.rs`） | Miri | 状态 |
| --- | --- | --- | --- | --- | --- | --- |
| `CORE-001` | `protocol::KeyboardReport::write_to` | `verify_keyboard_report_write_to`（5.06s，0/231 failed） | `lemma_filter_nonzero_len_and_elems`、`lemma_kb_report_invariants` | `prop_keyboard_report_compacts_sparse_usages` | 经 lib 覆盖 | `PROVED_UNDER_ASSUMPTIONS`（`TCB-MODEL-CORRESPONDENCE-007`） |
| `CORE-002` | `protocol::cfg::try_write` | `verify_cfg_try_write`（0.73s，`len <= 65`） | — | `prop_cfg_write_rejects_oversized_payload_without_panic` | 经 lib 覆盖 | `BOUNDED_COMPLETE` |
| `CORE-003` | `KeyboardState` | `verify_keyboard_state_6kro_sequence`（41.66s，7 add + 2 rem） | `lemma_kb_empty_wf`、`lemma_kb_add_preserves_wf`、`lemma_kb_remove_preserves_wf`、`lemma_kb_sequence_wf`（无界序列） | `prop_keyboard_state_6kro_and_invalid_usages_no_panic` | 经 lib 覆盖 | `PROVED_UNDER_ASSUMPTIONS`（`TCB-MODEL-CORRESPONDENCE-007`） |
| `CORE-004` | `abs_coord_to_hid` | `verify_abs_coord_to_hid_bounds_and_bias`（1.15s，全 `i32`）、`verify_abs_coord_x_monotonic`（0.96s，1920x1080）、`verify_abs_coord_y_monotonic`（1.10s，1920x1080） | `lemma_abs_coord_bounds_and_width_bias`、`lemma_abs_encode_monotonic`、`exec_abs_bias`（无界 `int`） | `prop_abs_coord_bias_derived_from_width_both_axes` | 经 lib 覆盖 | `PROVED_UNDER_ASSUMPTIONS`（`TCB-MODEL-CORRESPONDENCE-007`） |
| `CORE-005` | `segment_move_delta` | `verify_segment_move_delta_step_and_conservation`（0.18s，全 `i32`）、`verify_segment_move_delta_full_sum_bounded`（1.58s，`[-1000,1000]`） | `lemma_segment_step_strict_decrease`、`lemma_segment_conservation`、`lemma_segment_count_bound`（≤261 步，无界 `int`） | `prop_move_r_segment_conservation_and_i32_extremes` | 经 lib 覆盖 | `PROVED_UNDER_ASSUMPTIONS`（`TCB-MODEL-CORRESPONDENCE-007`） |
| `CORE-006` | `validate_vid_pid_args`、`realdev::{vid_class, class_allowed}` | `verify_validate_vid_pid_args_rules`（1.77s，全 `i32`）、`verify_vid_class_inverse`（0.02s，全 `u16`） | `lemma_vid_class_partition_and_inverse`、`exec_vid_class` | `prop_set_new_vid_pid_rejects_ffff_and_reserved` | 经 lib 覆盖 | `PROVED_UNDER_ASSUMPTIONS`（`TCB-MODEL-CORRESPONDENCE-007`） |
| `CORE-007` | `hid::parse_vid_pid_from_path` | `verify_parse_vid_pid_utf8_path_no_panic`（52.91s，`len <= 8` 任意 UTF-8）、`verify_parse_vid_pid_template_path_no_panic`（5.17s，18B `vid_XXXXX&PID_YYYY` 精确解析与溢出） | — | —（单测见 `src/hid.rs`） | 经 lib 覆盖 | `BOUNDED_COMPLETE` |
| `CORE-008` | `protocol::{is_mdy_supported, parse_info_table, correct_factory_readback, led_mask, build_abs_cfg_frames, build_vid_pid_frames}` | `verify_protocol_pure_gates_and_frames`（2.37s，全 `[u8; 65]`/`u16`） | `lemma_u16_le_roundtrip`、`lemma_vid_pid_table_roundtrip` | `prop_mdy_gate_34b_only`、`prop_vid_pid_frame_layout_and_independent_low_bytes`、`prop_factory_c216_readback_correction`、`prop_abs_cfg_polarity_and_inverted_slave_flag`、`prop_led_mask_at_byte_5_not_7` | 经 lib 覆盖 | `PROVED_UNDER_ASSUMPTIONS`（`TCB-MODEL-CORRESPONDENCE-007`） |
| `MEM-MIRI-001` | `msdk_rs` 库单测（`--features mock`） | — | — | — | `MIRIFLAGS="-Zmiri-disable-isolation" cargo +nightly miri test --lib --features mock`（18/18 passed，3.98s，零 UB、零泄漏） | `TESTED` |

> **Miri 隔离说明**：默认 isolation 会拒绝 `clock_gettime(REALTIME)`（`device::rand_u64` 生成鉴权随机数）与 `std::fs::write`（`device::identity::tests::vid_class_and_ini_roundtrip`）。在 `MIRIFLAGS="-Zmiri-disable-isolation"` 下（**未**开启 `-Zmiri-ignore-leaks`），全部 18 项库测试均通过。

> **Kani 范围边界说明**：
> - `verify_abs_coord_{x,y}_monotonic` 在 CBMC 中固定分辨率 `1920x1080`，因为两组符号化 64 位除法在 SAT bit-blasting 下超过 60s；无界 `(width, height) > 0` 的单调性已由 Verus `lemma_abs_encode_monotonic` 演绎证明。
> - `verify_parse_vid_pid_utf8_path_no_panic` 因 `core::str::from_utf8`（`run_utf8_validation`）符号执行开销将任意 UTF-8 输入限定为 `<= 8` 字节，另由 `verify_parse_vid_pid_template_path_no_panic` 补充覆盖完整 18 字节 `vid_XXXXX&PID_YYYY` 解析及 5 位溢出分支。
> - `verify_segment_move_delta_full_sum_bounded` 在 `[-1000, 1000]` 区间内验证完整累加和；任意 `i32` 单步严格递减与守恒已在 Kani 证明，无界守恒与 `<= 261` 步上界已在 Verus 证明。

## 4. Win32 FFI 可信计算基（TCB）边界

所有 `unsafe` OS 调用均位于 `#[cfg(windows)]` 模块内，并在 [tcb.toml](tcb.toml) 中正式登记：

- `TCB-WIN32-HID-001`：`HidD_GetAttributes`、`HidD_GetFeature`、`HidD_SetFeature`、`HidD_GetPreparsedData`、`HidP_GetCaps`、`HidD_FreePreparsedData`、`HidD_GetHidGuid`
- `TCB-WIN32-HANDLE-002`：`CreateFileW`、`CloseHandle`、`CreateEventW`、`GetCursorPos`、`GetLastError`
- `TCB-WIN32-OVERLAPPED-003`：`DeviceIoControl(IOCTL_HID_GET_FEATURE)`、`WaitForSingleObject`、`CancelIoEx`、`GetOverlappedResult`（若内核驱动在 100 ms 排空后仍忽略 `CancelIoEx`，存在登记的残余风险）
- `TCB-WIN32-SETUPAPI-004`：`SetupDiGetClassDevsW`、`SetupDiEnumDeviceInterfaces`、`SetupDiGetDeviceInterfaceDetailW`、`SetupDiDestroyDeviceInfoList`
- `TCB-WIN32-CFGMGR32-005`：`CM_Locate_DevNodeW`、`CM_Get_Parent`、`CM_Reenumerate_DevNode`
- `TCB-WIN32-THREADPRIO-006`：`GetCurrentThread`、`SetThreadPriority`、`GetCurrentProcess`、`SetProcessPriorityBoost`
- `TCB-MODEL-CORRESPONDENCE-007`：`verification/specs/kernel.rs` 的 Verus 规约模型与 `src/` 生产代码之间的人工对应假设（使 `Cargo.toml` 无需引入 `vstd` 依赖）。

Windows 原生真机行为仍通过标注 `#[ignore]` 的冒烟测试集（`tests/native_hw.rs`）验证。在 macOS/Linux 上这些 API 不可达，无法由 Miri 或 Kani CBMC 直接证明（状态标为 `PROVED_UNDER_ASSUMPTIONS`）。
