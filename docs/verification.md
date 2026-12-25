# 质量保证、属性测试与形式化验证

`msdk-rs` 将协议编码、键盘状态机、坐标映射、参数校验与句柄生命周期等核心逻辑抽离为纯函数/纯类型，并通过多层防线保证正确性与内存安全：

1. **单元测试与黄金帧回归**（`src/*` + `tests/mock_hw.rs`）
2. **14 类属性测试**（`tests/bug_properties.rs`，`proptest`）
3. **动态 UB 与泄漏检查**（`cargo +nightly miri test --lib --features mock`）
4. **有界模型检验与无界演绎证明**（Kani `tests/kani_proofs.rs` + Verus `verification/specs/kernel.rs`）
5. **TCB 假设台账与不变量清单**（`verification/tcb.toml` + `verification/invariants.md`）

> 诚实原则：所有状态严格区分 `PROVED` / `PROVED_UNDER_ASSUMPTIONS` / `BOUNDED_COMPLETE` / `TESTED` / `UNSUPPORTED`；零 `assume(false)` / `admit()` / `external_body` 绕过核心义务。

---

## 1. 14 类属性测试清单（`tests/bug_properties.rs`）

统一配置 `ProptestConfig::with_cases(512)`（14 条属性累计 **7,168+** 组随机用例，另加 1 条确定性事务标记检查 `vid_pid_write_emits_no_transaction_markers`，实测 **`15 passed; 0 failed`**）。

| # | 属性测试函数 | 验证不变量 | 用例数 / 状态 |
| ---: | --- | --- | --- |
| 1 | `prop_mdy_gate_34b_only` | `is_mdy_supported(resp)` ⇔ `resp[1] == 0xFF && resp[4] == 0x22`（34B 双头表） | 512 cases / `TESTED` |
| 2 | `prop_vid_pid_frame_layout_and_independent_low_bytes` | `0x21`/`0x22` 布局与独立低字节、无 `05 00`/`17 05`、`p21[32] == 0` | 512 cases + 确定性检查 / `TESTED` |
| 3 | `prop_factory_c216_readback_correction` | `correct_factory_readback` 仅修正 `0xC216` 三组共享低字节组合 | 512 cases / `TESTED` |
| 4 | `prop_abs_cfg_polarity_and_inverted_slave_flag` | `build_abs_cfg_frames` 开=`0xFF`/关=`0x01`，且 `0x21` 被控标志相反 | 512 cases / `TESTED` |
| 5 | `prop_abs_coord_bias_derived_from_width_both_axes` | `abs_coord_to_hid` 两轴偏置同源宽度、单调非减、值域 `0..=0x7FFF` | 512 cases / `TESTED` |
| 6 | `prop_led_mask_at_byte_5_not_7` | `led_mask` 仅读 `[5]`，扰动 `[7]` 或其他字节结果不变 | 512 cases / `TESTED` |
| 7 | `prop_device_gone_error_classification_unified` | `is_device_gone_code` 对 `2/5/31/433/1167/1617` 统一分类 | 512 cases / `TESTED` |
| 8 | `prop_open_mode_vid_pid_overrides_default_filter` | `OpenMode::VidPid` 覆盖外层过滤、`OpenOptions::default()` 自动发现、且 `realdev::identify` 兼容主/被控端 | 512 cases / `TESTED` |
| 9 | `prop_keyboard_report_compacts_sparse_usages` | `KeyboardReport::write_to` 非零紧凑编码、全零 `n=1, buf[8]=0` | 512 cases / `TESTED` |
| 10 | `prop_cfg_write_rejects_oversized_payload_without_panic` | `cfg::try_write` / `cfg::write` 任意长度零 panic，`> 60` 返 `Err` | 512 cases / `TESTED` |
| 11 | `prop_keyboard_state_6kro_and_invalid_usages_no_panic` | `KeyboardState` 零移位溢出、`len <= 6`、无重复无零槽、仅 `0xE0..=0xE7` 入修饰位 | 512 cases / `TESTED` |
| 12 | `prop_move_r_segment_conservation_and_i32_extremes` | `segment_move_delta` / `move_to` / `reset_mouse_pos` 极端 `i32` 零溢出、`|s|<=126`、守恒 | 512 cases / `TESTED` |
| 13 | `prop_device_clone_drop_does_not_release_while_live` | 任意 `clone()` 与 Drop 顺序，只要仍有活引用就绝不发 `release_all` | 512 cases / `TESTED` |
| 14 | `prop_set_new_vid_pid_rejects_ffff_and_reserved` | `validate_vid_pid_args` 对 `0xFFFF`/`0xC216`/`0xC217`/越界返精确错误码，0 合法跳过 | 512 cases / `TESTED` |

---

## 2. 形式化验证架构与结果

### 2.1 Kani 有界模型检验（`tests/kani_proofs.rs`，`13 / 13` 通过）

直接调用 `msdk_rs::*` 公开纯函数（零 `#[cfg(not(kani))]` 生产算法分叉）：

| # | Harness | 验证范围 |
| ---: | --- | --- |
| 1 | `verify_keyboard_report_write_to` | 非零保序、`buf[4] == 3 + n`、`buf[5] == 0x80 \| (2 + n)` |
| 2 | `verify_cfg_try_write` | `len <= 65`，`<= 60` 精确写入、`> 60` 返 `Err` |
| 3 | `verify_keyboard_state_6kro_sequence` | 7 次任意 `add` + 2 次任意 `remove`，无溢出、无重复、无零槽 |
| 4 | `verify_abs_coord_to_hid_bounds_and_bias` | 全域 `i32`，输出 `0..=0x7FFF`、两轴同源宽度偏置 |
| 5 | `verify_abs_coord_x_monotonic` | `1920×1080`（全域 `(w,h)` 见 Verus `lemma_abs_encode_monotonic`） |
| 6 | `verify_abs_coord_y_monotonic` | `1920×1080` |
| 7 | `verify_segment_move_delta_step_and_conservation` | 全域 `i32` 单步 `|s| <= 126`、严格递减与守恒 |
| 8 | `verify_segment_move_delta_full_sum_bounded` | `[-1000, 1000]`（无界/≤261 步见 Verus） |
| 9 | `verify_validate_vid_pid_args_rules` | 全域 `i32`，精确错误码 `-2/-11/-20/-21` |
| 10 | `verify_vid_class_inverse` | 全域 `u16`，模 3 划分与允许表互逆 |
| 11 | `verify_parse_vid_pid_utf8_path_no_panic` | `len <= 8` 任意 UTF-8 零 panic 零越界 |
| 12 | `verify_parse_vid_pid_template_path_no_panic` | 18B `vid_XXXXX&PID_YYYY` 精确解析与 5 位溢出拒收 |
| 13 | `verify_protocol_pure_gates_and_frames` | 全域 `[u8; 65]` / `u16` 门控、修正、LED 掩码与配置帧 |

### 2.2 Verus 无界演绎证明（`verification/specs/kernel.rs`，`31 verified, 0 errors`）

零 `assume`/`admit`/`external_body` 绕过核心逻辑，证明 6 大无界不变量：
- 6KRO 槽位紧凑/唯一性/无零槽归纳不变量
- 相对位移分片守恒与 `<= 261` 步终止性（`decreases`）
- 绝对坐标映射区间上界、单调非减与两轴同源宽度偏置
- VID 类模 3 划分与允许尾数表互逆性
- 34B 设备表主/被控写入与解析往返（round-trip）
- `KeyboardReport` 紧凑收集保真性与帧长度不变量

### 2.3 Miri 动态 UB 检查

`MIRIFLAGS="-Zmiri-disable-isolation" cargo +nightly miri test --lib --features mock` → **`18 passed; 0 failed`**（零 UB、零泄漏；未使用 `-Zmiri-ignore-leaks`）。关闭隔离系因 `device::rand_u64` 读取 `SystemTime::now()` 与 INI 单测读写临时文件。

### 2.4 TCB（受信任计算基）边界

所有无法在用户态纯 Rust 中形式化的外部系统调用与独立 Verus 模型对应假设均登记在 [`verification/tcb.toml`](../verification/tcb.toml)（7 项假设）：
- Windows `HidD_*` / `HidP_GetCaps` / `SetupDi*` / `CreateFileW` / `CloseHandle`
- Windows `DeviceIoControl(IOCTL_HID_GET_FEATURE)` + `OVERLAPPED` + `CancelIoEx`
- Windows `CM_Reenumerate_DevNode`（软重枚举）与线程优先级 API
- `verification/specs/kernel.rs` 独立模型与 `src/` 算法手工对应边界

涉及上述边界的结论诚实标为 `PROVED_UNDER_ASSUMPTIONS`。

### 2.5 已记录的低优先级残余观察（非协议核）

- `Device::random(i32::MIN, i32::MAX)` 在 `span > i32::MAX` 时 debug 模式下有符号加法可能溢出（仅随机抖动辅助函数）。
- `get_curr_mouse_pos` 将内部 `i64` 坐标窄化为 `i32`。

---

## 3. 复现命令

```bash
# Mock 集成与 14 类属性测试（全平台）
cargo test --lib --features mock
cargo test --test mock_hw --features mock
cargo test --test bug_properties --features mock

# Miri 动态 UB 检查
MIRIFLAGS="-Zmiri-disable-isolation" cargo +nightly miri test --lib --features mock

# Kani 与 Verus（需本机安装对应工具链）
cargo kani --tests --features mock
verus verification/specs/kernel.rs
```
