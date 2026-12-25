# 市场真实设备目录（`src/realdev.rs`）

本文记录易键鼠（飞易来）单/双头盒子家族的 **14 条市场真实设备条目**、VID 尾数类规则、设备管理器命名规则、出厂默认目标及 12 条行业常见第三方品牌 VID 参考。

- 模块入口：`msdk_rs::realdev`（`KNOWN_REAL_DEVICES`、`BRAND_VIDS`、`identify`、`random_real_device`、`expected_device_name`、`vid_class`、`class_allowed`、`vid_class_hint`）。
- 协议依据：参见 [`docs/protocol.md §4`](protocol.md#4-设备表与配置族group--0xff)、厂商修改工具随附配置与内嵌模型表（PE 资源区 `0x1F6890–0x1F6A60`），以及《msdk 接口库说明书 2020.01.20》§5.1 / §12。

---

## 1. 数据可信度分级（`Confidence`）

| 等级 | 含义 | 可用性 |
| --- | --- | --- |
| `Verified` | 真机帧级抓包或字节级协议验证 | 可识别；`via_reset = false` 的可写入 |
| `Observed` | 厂商工具随附配置实机记录 | 可识别；`via_reset = false` 的可写入 |
| `Reference` | 规则原文示例 / 内嵌模型码 | 仅作 VID/PID 形态参考，**不可直接写入真机** |

> `via_reset = true` 的条目（C216 出厂默认族）会被 `set_new_vid_pid` 的保留值校验拒绝（返回 `-2` / `-20`），只能经 `reset_vid_pid()`（`M_ResetVidPid`）到达。

---

## 2. 完整 14 条市场真实设备目录

| # | 型号 | 主控 VID | 主控 PID | 被控 VID | 被控 PID | 产品名 | 证据来源 | 可信级 |
| ---: | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | 易键鼠 V6.4 双头（真机实测） | `0xC103` | `0x0103` | `0xC203` | `0x0203` | 键鼠V6.4 USB输入设备（被控：`USB Composite device`） | 真机抓包（固件 `0x7407`，`usagePage 0xFFA0`，65B feature report，序列号样本 `A286791`） | `Verified` |
| 2 | 易键鼠 V6.4 双头（V6.4-C104 批次） | `0xC104` | `0x0104` | `0xC204` | `0x0204` | 键鼠V6.4 USB输入设备（被控：`USB Composite device`） | 厂商修改工具 V7.2 随附配置记录（`键鼠V6.4 USB输入设备-4`） | `Observed` |
| 3 | 易键鼠双头出厂默认（恢复出厂目标） | `0xC216` | `0x0102` | `0xC216` | `0x0209` | 键鼠V6.4 USB输入设备（被控：`USB Composite device`） | 协议回退表 `(0xC216,0x0301)/(0xC216,0x0102)/(0xC216,0x0209)` 与说明书 §5.1 | `Verified` (`via_reset`) |
| 4 | 易键鼠单头出厂默认（恢复出厂目标） | `0xC216` | `0x0301` | — | — | 键鼠V6.4 USB输入设备 | 同上（注意 `0x0301` 是单头默认，非双头） | `Verified` (`via_reset`) |
| 5 | 厂商标识 C300 型（类 0 示例） | `0xC300` | — | — | — | 键鼠V6.4 USB输入设备 | 厂商 GUI 校验提示原文：`如C300或C30C` | `Reference` |
| 6 | 厂商标识 C301 型（类 1 示例） | `0xC301` | — | — | — | 键鼠V6.4 USB输入设备 | 厂商 GUI 校验提示原文：`如C301或C30A` | `Reference` |
| 7 | 厂商标识 C302 型（类 2 示例） | `0xC302` | — | — | — | 键鼠V6.4 USB输入设备 | 厂商 GUI 校验提示原文：`如C302或C30E` | `Reference` |
| 8 | 易键鼠 `mi_02` 系列 模型码 `0x0010` | — | `0x0010` | — | — | `USB Composite device` | 修改工具 V7.2 内嵌模型表（PE 资源区 `0x1F6890–0x1F6A60`） | `Reference` |
| 9 | 易键鼠 `mi_02` 系列 模型码 `0x0011` | — | `0x0011` | — | — | `USB Composite device` | 同上 | `Reference` |
| 10 | 易键鼠 `mi_02` 系列 模型码 `0x0012` | — | `0x0012` | — | — | `USB Composite device` | 同上 | `Reference` |
| 11 | 易键鼠 `mi_02` 系列 模型码 `0x0013` | — | `0x0013` | — | — | `USB Composite device` | 同上 | `Reference` |
| 12 | 易键鼠 `mi_02` 系列 模型码 `0x007C` | — | `0x007C` | — | — | `USB Composite device` | 同上 | `Reference` |
| 13 | 易键鼠 `mi_02` 系列 模型码 `0x007E` | — | `0x007E` | — | — | `USB Composite device` | 同上 | `Reference` |
| 14 | 易键鼠 `mi_02` 系列 模型码 `0x007F` | — | `0x007F` | — | — | `USB Composite device` | 同上 | `Reference` |

- **`mi_02` 条目说明**：第 8–14 项是内嵌模型表的设备类型 ID（12 字节 ID：模型码 + 零字节，模型 `"mi_02"` V1，固件 ≥ 6.0，生产日期要求 ≥ 7.0），并非线上主控端 PID；`writable()` 恒为 `false`。
- **`identify(vid, pid)` 规则**：主控 `(vid, pid)` **或**被控 `(slave_vid, slave_pid)` 全等命中均视为已识别（`discovery::list_unknown_boxes()` 依赖此规则）。

---

## 3. 出厂默认目标（`via_reset`）

| 盒子形态 | 端 | 默认 VID | 默认 PID | C216 有损回读值（原始表） |
| --- | --- | --- | --- | --- |
| 单头 | 主控端 | `0xC216` | `0x0301` | `0x0316` |
| 双头 | 主控端 | `0xC216` | `0x0102` | `0x0116` |
| 双头 | 被控端 | `0xC216` | `0x0209` | `0x0216` |

`protocol::correct_factory_readback` 负责将有损共享低字节回读修正为真实出厂值。

---

## 4. VID 尾数类规则（说明书 §5.1）

按 `(vid & 0x0F) % 3` 分为 3 类（`vid_class` / `class_allowed` / `vid_class_hint`）：

| 角色（标称口径） | 类 | 允许低半字节（`vid & 0x0F`） | 厂商 GUI 原文提示 |
| --- | ---: | --- | --- |
| 单头盒子主控端 | 0 | `0 3 6 9 C F` | `VID的尾数必须是0 3 6 9 C F中其中一个数，如C300或C30C` |
| 双头盒子主控端 | 1 | `1 4 7 A D`（第 6 槽填 `0xFF`） | `VID尾数必须是1 4 7 A D中其中一个数，如C301或C30A` |
| 双头盒子被控端 | 2 | `2 5 8 B E`（第 6 槽填 `0xFF`） | `VID尾数必须是2 5 8 B E中其中一个数，如C302或C30E` |

### 实现口径：按端同类（兼容两代设备）

市场实机中存在旧世代双头「主从同尾数类」：`C103/C203` 双双类 0、`C104/C204` 双双类 1。因此 `random_real_device(current, exclude_vid, seed)` 采用按端一致约束：
- 候选主控类 == `vid_class(current.master_vid)`；
- 当 `current.slave_vid` 已知且候选具备被控 VID 时，候选被控类 == `vid_class(current_slave_vid)`；
- `writable() == true` 且不等于 `exclude_vid`。

---

## 5. 设备名规则（说明书 §12）

可修改盒子写入 VID/PID 且开启绝对移动后，固件自动生成以下设备名（**前缀不可更改**），格式为 `前缀 + 4 位大写十六进制 PID`（`expected_device_name`）：

| 角色 | 前缀 | 示例 |
| --- | --- | --- |
| 单头盒子 (`DeviceRole::Single`) | `DPD` | `0x0301` → `DPD0301` |
| 双头主控端 (`DeviceRole::Master`) | `MPD` | `0x0102` → `MPD0102` |
| 双头被控端 (`DeviceRole::Slave`) | `SPD` | `0x0209` → `SPD0209` |

---

## 6. 物理插拔刷新 USB 描述符（固件行为必读）

实机验证确认：
1. 调用 `set_new_vid_pid` / `reset_vid_pid` / `apply_real_device` 后，**内部设备表立即更新**（写后回读校验通过，`info` 可立即读到新表值）。
2. **USB 描述符（设备管理器 / PnP 显示的 VID/PID）仅在盒子断电重上电后刷新**——软重枚举（`reboot_device` 调用的 `CM_Reenumerate_DevNode`）**不会**刷新描述符，厂商工具行为相同。
3. 因此改写后必须**物理插拔盒子（或重启主机）**；插拔前仍需按旧 VID/PID 打开设备。

---

## 7. 第三方品牌 VID 参考（`BRAND_VIDS`）

仅收录经 USB-IF / `usb.ids` 核对的 12 个常见外设品牌 VID（第三方品牌，非易键鼠自有）：

| VID | 品牌 | 尾数类 | 类 0 盒子可用* |
| --- | --- | ---: | :---: |
| `0x045E` | Microsoft | 2 | ✗ |
| `0x046D` | Logitech | 1 | ✗ |
| `0x09DA` | A4Tech | 1 | ✗ |
| `0x1532` | Razer | 2 | ✗ |
| `0x1B1C` | Corsair | 0 | ✓ |
| `0x1038` | SteelSeries | 2 | ✗ |
| `0x24AE` | Rapoo | 2 | ✗ |
| `0x03F0` | HP | 0 | ✓ |
| `0x17EF` | Lenovo | 0 | ✓ |
| `0x05AC` | Apple | 0 | ✓ |
| `0x413C` | Dell | 0 | ✓ |
| `0x04E8` | Samsung | 2 | ✗ |

\* 出厂 `0xC216` 尾数为 `6`（类 0），经 `apply_real_device` / `check_vid_class` 仅能改到类 0 品牌。

**使用边界**：
1. 改 VID/PID 仅属**标识级变更**，盒子的 HID 报告描述符（`usagePage 0xFFA0`、65B feature report）保持不变。
2. PID 需调用方自选（不得为 `0` 或 `0xFFFF`）。
3. 只有真正可修改的 34B 固件表设备才会写入生效；具体能力门控参见 [`docs/protocol.md §4.4`](protocol.md#44-m_setnewvidpid--m_resetvidpid-地面真值)。

---

## 8. 代码示例

```rust
use msdk_rs::realdev::{
    expected_device_name, identify, random_real_device, vid_class, CurrentIdentity, DeviceRole,
};

if let Some(d) = identify(0xC103, 0x0103) {
    println!("{} ({:?}): {}", d.model, d.confidence, d.evidence);
}

let current = CurrentIdentity { master_vid: 0xC103, slave_vid: Some(0xC203) };
if let Some(pick) = random_real_device(&current, None, None) {
    assert!(pick.writable());
    assert_eq!(vid_class(pick.vid.unwrap_or(0)), vid_class(current.master_vid));
}

assert_eq!(expected_device_name(DeviceRole::Master, 0x0102), "MPD0102");
assert_eq!(expected_device_name(DeviceRole::Slave, 0x0209), "SPD0209");
assert_eq!(expected_device_name(DeviceRole::Single, 0x0301), "DPD0301");
```

完整交互流程见 `examples/change_real_device.rs` 与 `examples/msdk_cli.rs`。
