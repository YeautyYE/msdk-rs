# 65 字节 HID Feature Report 协议规范与 API 映射

本文整合了易键鼠（飞易来）盒子真机帧级抓包基线、静态协议分析及硬件实测裁决的全部有效技术事实，作为 `msdk-rs` 原生协议层（`src/protocol.rs`、`src/device/`）的单一权威说明。

> **口径提示**
> - 本文只记录经过真机抓包或静态分析确认的字节布局；尚未在支持设备上实测的命令均标注 `⚠ 未在支持设备验证`，且在代码入口处保留能力门控。
> - `err=183`（`ERROR_ALREADY_EXISTS`）是部分 Windows HID 调用成功后残留的无害线程局部错误码；返回值成功即有效。
> - `GetFeature` 返回缓冲中仅有效负载区（按长度字节界定）属于设备数据，其后的旧缓冲残留字节均忽略。

---

## 1. 通用通信模型

### 1.1 HID 集合与报表通道

- 主控接口：`usagePage = 0xFFA0`、`usage = 1`；`Input = 1025`、`Output = 65`、`Feature = 65`。
- 唯一命令通道：固定 **65 字节** `Feature Report`（`[0] = 0x00` report id，后接 64 字节报表体）；全程不使用 `Input`/`Output` 报告。
- 一次事务 = 一次 `SetFeature(65B)` + 至少一次 `GetFeature(65B)`。

### 1.2 通用帧头与分包布局

```text
offset 0       : 0x00            HID report id（恒为 0）
offset 1       : group           通道号（见下表）
offset 2       : flags/seq       请求：多包续传/序号；响应：0xCC=忙(重读) | 0x20=续包
offset 3       : 0x00            保留
offset 4       : len (N)         本包负载字节数（<= MAX_PAYLOAD_LEN = 60）
offset 5..5+N  : payload         有效负载（不足 65B 的尾部补 0）
```

| `group` (`[1]`) | 通道 | 请求命令 | 应答 `[1]` 与格式 |
| --- | --- | --- | --- |
| `0x00` | 输入设备 | 键盘（`04 83` / `01 00`）、鼠标（`05 04`）、绝对鼠标（`07 06`） | 回显 `0x00`；通用 ACK `[4]=0x02, [5..8]=00 01 00` |
| `0x01` | 状态查询 | LED 组合查询（`01 F7`） | 回显 `0x01`；`[4]=0x03`，LED 位掩码在 **`[5]`** |
| `0xFF` | 设备/配置 | 握手 `01 55`、鉴权 `0A`、读表 `08 09` / `17 05`、写表 `0x21`/`0x22`、产品名 `0x23`/`0x24`、加密族 | 回显 `0xFF`；`[4]` = 负载长度 `N`，`[5..5+N]` = 负载 |

> **忙应答（`0xCC`）**：仅出现在 `GetFeature` 应答字节 `[2]`。收到 `0xCC` 时**只重读不重发**（最多重试 `8` 次，见 `src/device/io.rs`）；连续 400 包零间隔压测下 `0xCC` 实测为 `0` 次。

---

## 2. 会话建立与鉴权时序

`open()` 与 `Device::from_transport()` 依次执行以下 3 步（`src/device/mod.rs::init_session`）：

| 步骤 | 请求帧（前部字节） | 应答特征 | 解析规则 |
| --- | --- | --- | --- |
| 1. 设备信息块 | `00 FF 00 00 01 55` | `[4]=0x1C`（28B 负载） | `info_block_sn` 从 `[21..32]` 截取 ASCII 可打印序列号（实机样本 `A286791`；`[20]` 为前导 `0x46` `'F'`） |
| 2. 鉴权质询 | `00 FF 00 00 0A <10B 随机>` | `[4]>=0x13`（实机 `0x2D`） | `bl = ch[0] ^ ch[1]`；前 19B 逐字节 `^ MASK[i] ^ bl`；校验 `out[0..2] == "BC"`：`out[3]=='S'` → 可改产品名、`out[4]=='A'` → skip1、`out[5]=='E'` → 支持加密 |
| 3. 读设备表 | `00 FF 00 00 02 08 09` | `[4]=0x22`（34B）或 `0x20`（32B） | `parse_info_table` 解析主/被控 VID/PID 并判定 `is_mdy_supported` |

鉴权解混淆掩码（19B）：

```text
19 01 41 20 01 01 19 20 4B 43 46 41 52 55 44 41 49 47 00
```

信息块原始示例（`[0..33]`，测试样本：已自定义 VID/PID 的双头盒 `C103/0103`，固件 `0x7407`，非出厂默认 `C216/0102`）：

```text
00 FF 00 00 1C FF 20 03 08 16 C2 02 01 10 91 1F A3 52 8D 19 46 41 32 38 36 37 39 31 13 28 17 00 01
```

其中 `[28..32]`（`13 28 17 00`）为生产日期候选稳定字节（`production_date_raw()`）。

---

## 3. 核心数据帧布局

### 3.1 键盘报告（`group = 0x00`）

```text
按压/状态：00 00 00 00 <len=3+n> <0x80|(2+n)> <mod> 00 <k1> ... <kn>
全部释放：00 00 00 00 01 00 00 00 ...
```

- `mod`（`[6]`）：Boot 协议修饰键位图，仅限 HID usage `0xE0..=0xE7`（`bit0=LCtrl`, `bit1=LShift`, `bit2=LAlt`, `bit3=LGui`, `bit4=RCtrl`, `bit5=RShift`, `bit6=RAlt`, `bit7=RGui`）。`[7]` 恒为 `0`。
- **紧凑编码规则**：`KeyboardReport::write_to` 收集 `[u8; 6]` 中所有非零 usage 紧凑填入 `[8..14]`；若 6 个槽全为 `0`（如仅按修饰键），则 `n = 1`、`buf[4] = 0x04`、`buf[5] = 0x83`、`buf[8] = 0x00`。
- 典型黄金帧：
  - 单按 Delete (`0x4C`)：`00 00 00 00 04 83 00 00 4C 00 ...`
  - 单按右 Shift (`0xE5`)：`00 00 00 00 04 83 20 00 00 00 ...`
  - 稀疏双键 `[0, 0x04, 0, 0x05, 0, 0]` + LCtrl (`0x01`)：`00 00 00 00 05 84 01 00 04 05 00 ...`
  - 释放全部：`00 00 00 00 01 00 ...`
- 本地状态机 `KeyboardState` 严格拦截 `0` 与 `>= 0xE8`，防止移位溢出与零槽污染，最多 6 个唯一普通键（6KRO）。
- `vk_to_hid` 与 128 项编译期 `ascii_key` 查找表在主机侧完成 VK/ASCII → HID usage 映射；F13 (`0x7C`) 无 usage 映射时返回不发报。

### 3.2 相对鼠标报告（`group = 0x00`，`len = 5`）

```text
00 00 00 00 05 04 <buttons> <dx:i8> <dy:i8> <wheel:i8> 00 ...
```

- `buttons` (`[6]`)：`bit0 = 左`、`bit1 = 右`、`bit2 = 中`。
- `dx`/`dy` (`[7]`/`[8]`)：有符号 8 位位移，协议安全分段上限 `±126`（`segment_move_delta`），零人为延时。
- `wheel` (`[9]`)：有符号 8 位滚轮（`+1` 上 / `0xFF` 下）。
- 黄金帧示例：`move_r(100, 50)` → `00 00 00 00 05 04 00 64 32 00 ...`；`move_r(-50, -25)` → `00 00 00 00 05 04 00 CE E7 00 ...`。

### 3.3 绝对鼠标报告（`group = 0x00`，`len = 7`）

```text
00 00 00 00 07 06 00 <x_lo> <x_hi> <y_lo> <y_hi> 00 ...
```

- 黄金帧示例：`(300, 250) @ 1920×1080` → `00 00 00 00 07 06 00 03 14 A4 1D 00 ...`（`X = 0x1403 = 5123`、`Y = 0x1DA4 = 7588`）。
- 坐标换算公式（`abs_coord_to_hid`，**两轴偏置统一由宽度 `width` 推导**，区间严格落在 `0..=0x7FFF`）：

```text
q      = 0x7FFF / width
bias   = (q + (q % 4)) >> 2
coord' = clamp(round_floor(clamp(coord, 0, axis_res) * 0x7FFF / axis_res) + bias, 0, 0x7FFF)
```

- 原生 `move_to3` 与 `move_to3_d` 均使用单报文一步到位，全屏 8 点实测 0 误差（并支持可选主机侧 `calibration` 偏移补偿）。

### 3.4 LED 状态查询（`group = 0x01`）

```text
请求：00 01 00 00 01 F7 00 ...
应答：00 01 00 00 03 <led_mask> 00 <...>
```

- **真机裁决修正**：LED 位掩码在 **`resp[5]`**（`bit0 = NumLock`、`bit1 = CapsLock`、`bit2 = ScrollLock`），**而非早期草稿误记的 `resp[7]`**（`protocol::led_mask` 仅读 `response[5]`）。

---

## 4. 设备表与配置族（`group = 0xFF`）

### 4.1 34 字节设备表布局（`08 09` 读回，`resp[4] = 0x22`）

```text
resp[5..39]（共 34B，偏移相对表首 idx = resp 偏移 - 5）：
  idx  0..16  主控段 (16B): 01 <mv_lo> <mv_hi> <mp_lo> <mp_hi> <flag_m> FF×10
  idx 16..32  被控段 (16B): 01 <sv_lo> <sv_hi> <sp_lo> <sp_hi> <flag_s> FF×10
  idx 32..34  尾部   (2B) : 00 01
```

实机示例（已自定义双头盒 `C103/0103 + C203/0203`，非出厂默认）：

```text
01 03 C1 03 01 01 FF×10 | 01 03 C2 03 02 01 FF×10 | 00 01
```

> 字节序说明：`parse_info_table` 从 `resp[6..10]`（主控）和 `resp[22..26]`（被控）按小端 `u16::from_le_bytes` 读取。

### 4.2 `M_ChkSupportMdy` 地面真值

- **正确判据**：`protocol::is_mdy_supported(resp)` ⇔ **`resp[1] == 0xFF && resp[4] == 0x22`**（34 字节双头可修改表）。
- 早期静态分析误将「总长减 2 再比 `0x20`」写成「`0x20`（32B）= 可修改」，造成 off-by-2 误判；已通过真机帧级抓包互证定案：34B 表（`0x22`）才可通过门控，32B 表返回 `-2`。

### 4.3 `M_SetAbsCfg` 极性与四段事务

序列：`17 05` → sleep 50 ms → `0x21` 写帧（33B）→ sleep 50 ms → `0x22` 写帧（34B）→ sleep 50 ms → `08 09`。

| 目标状态 | `0x21` 主控 `flag_m` (`buf[10]`) | `0x21` 被控 `flag_s` (`buf[26]`) | `0x22` 标志 (`buf[10]`) | `0x21` 尾 (`buf[37]`) | `0x22` 尾 (`buf[37..39]`) |
| --- | --- | --- | --- | --- | --- |
| 开启 (`true`) | `0xFF` | `0x01`（与主控相反） | `0xFF` | `0x78` | `0x78 0xF3` |
| 关闭 (`false`) | `0x01` | `0xFF`（与主控相反） | `0x01` | `0x78` | `0x78 0xF3` |

### 4.4 `M_SetNewVidPid` / `M_ResetVidPid` 地面真值

- 事务序列（**无** `05 00` / `17 05` 事务标记）：`08 09` 预读（须为 34B）→ `0x21`（33B）→ sleep 50 ms → `0x22`（34B）→ sleep 50 ms → `08 09` 回读校验 `[5..9]` 与 `[21..25]`。
- `0x21` 帧载荷（33B）：预读主控段 16B（覆盖 `[1..5]` 为 `mv/mp` 小端）+ 预读被控段 16B 原样 + 尾字节 **`p21[32] = 0x00`**（对应 `buf[37] == 0x00`）。
- `0x22` 帧载荷（34B）：预读被控段 16B（覆盖 `[1..5]` 为 `sv/sp` 小端）+ 18B 固定尾部（`1C 00×7 FE×8 00 F0`）。
- **参数校验与错误码（`validate_vid_pid_args`）**：
  - `0` 表示保持当前值不变；
  - `mv` 越界、`0xFFFF` 或保留值 `0xC216`/`0xC217` → **`-2`**；
  - `mp` 越界或 `0xFFFF` → **`-11`**；
  - `sv` 越界、`0xFFFF` 或保留值 `0xC216`/`0xC217` → **`-20`**；
  - `sp` 越界或 `0xFFFF` → **`-21`**；
  - 能力门控未过 / 预读表非 34B → **`-2`**；
  - 写后回读失败或值不符 → **`-1`**。
- **C216 出厂默认与有损共享低字节回读修正（`correct_factory_readback`）**：
  - 出厂默认：双头主 `0xC216/0x0102` + 被 `0xC216/0209`；单头 `0xC216/0x0301`。
  - 固件表内 `0xC216` PID 低字节被覆盖为 VID 低字节 `0x16`（读回 `0x0116`/`0x0216`/`0x0316`）。`correct_factory_readback` 将这三组映射回真实出厂值（`identity()` 返回修正值，`get_vid_pid()` 保留原始表值）。
- **固件生效行为（重要）**：写入后**设备表立即更新**（写后回读校验通过），但 **USB 描述符需盒子断电重上电（物理插拔或主机重启）后才会刷新**；软重枚举（`CM_Reenumerate_DevNode`）不刷新 USB 描述符。

### 4.5 产品名、用户数据与加密族

- **`M_SetProdStr`（`⚠` 待更多支持固件验证）**：
  - 鉴权 S 位门控（不支持 → `-10`）；仅保留 `0x20..=0x7E` ASCII 可打印字符，有效长度须 `1..=16`（否则 `-2`）。
  - 主控：名称帧 `0x23`（35B，`[0x03, n, n, 0x03, ch0, 0, ...]`, `n = 2c + 2`）+ 回显比对 `resp[5..40]`（不符 `-20`）+ 50 ms + 40B ASCII 令牌帧（首 12B `/x59/x98/xA3`）。
  - 被控：名称帧 `0x24`（36B，首字节 `0x04`）+ 回显比对 `resp[6..41]`（多 1B 前缀，不符 `-30`）+ 50 ms + 52B ASCII 令牌帧（首 12B `/x75/xC9/x3B`）。
  - 注：`M_GetProdStr` 在参考 64 位导出表中不存在。
- **`M_SetUserData` / `M_VerifyUserData`（`⚠` 派生槽位未真机全验证）**：
  - 载荷上限 256B；密钥块（32B）拼 SN 前 4B 后做 CRC32 派生 2 字节写入 `0x21`/`0x22` 帧的槽位（`f21[12]/f21[28]/f22[12]`），外层包 `17 05` 标记。`verify_user_data` 对齐实测返回 `-4`。
- **密码/加密族（`⚠` 均受鉴权 E 位门控，不支持返 `-2`）**：
  - `chk_pw_stat`（18B）、`set_pw`（21B，1..=16B 密码 + `0x55` 填充）、`verify_pw`（20B）、`rd_enc_data`（`"DT"` 块头，≤1000B）、`wr_enc_data`（`"TD"` 块头，单块上限 **56B** 数据 + 4B 头 = 60B `MAX_PAYLOAD_LEN`，写后回读校验）。

---

## 5. 全量 67 个 `M_*` 接口映射表

> 参考 64 位接口共导出 66 个 `M_*`，加声明中缺失的 `M_GetProdStr` 合称 67 个。所有方法均位于 `msdk_rs::Device`（`open` / `drop` 除外）。

### 5.1 设备与配置（24 项）

| 厂商接口 | 原生方法 | 关键语义 | 验证状态 |
| --- | --- | --- | --- |
| `M_Open(Nbr)` | `open(OpenOptions { mode: Port(n), .. })` | 1-based 端口号 | ✅ |
| `M_Open_VidPid` | `open(OpenOptions { mode: VidPid { vid, pid }, .. })` | 覆盖默认 VID/PID 过滤 | ✅ |
| `M_ScanAndOpen` | `open(OpenOptions::default())` | 扫描首个主控头 | ✅ |
| `M_Close` | `drop(dev)`（RAII） | 仅最后一份 `Arc` 释放时 `release_all` | ✅ |
| `M_GetDevSn` | `serial()` | 信息块 `[21..32]` 缓存 | ✅ |
| `M_SetUserData` | `set_user_data(&[u8])` | ≤256B，CRC32 派生 | ⚠ 派生槽位未真机验证 |
| `M_VerifyUserData` | `verify_user_data(&[u8])` | 对齐实测返回 `-4` | ✅ |
| `M_ChkSupportMdy` | `chk_support_mdy()` | `group==0xFF && len==0x22` | ✅ 帧级互证 |
| `M_GetAbsCfg` | `get_abs_cfg()` | 会话绝对模式标志 | ✅ |
| `M_SetAbsCfg` | `set_abs_cfg(bool)` | 四段事务，开 `0xFF`/关 `0x01` | ✅ |
| `M_SetNewVidPid` | `set_new_vid_pid(mv, mp, sv, sp)` | 无 `05 00`/`17 05`，`p21[32]=0`，回读校验 | ✅ 真机写/恢复 |
| `M_ResetVidPid` | `reset_vid_pid()` | 出厂 `C216/0102` + `C216/0209` | ✅ 序列+黄金帧锁定 |
| `M_GetVidPid` | `get_vid_pid(VidPidField)` | 原始设备表值（未修正 C216） | ✅ |
| `M_ChkSupportProdStrMdy` | `chk_support_prod_str_mdy()` | 鉴权 S 位（别名 `chk_support_prod_str`） | ✅ |
| `M_GetProdStr` | *不实现* | 参考 64 位导出表中不存在 | — |
| `M_SetProdStr` | `set_prod_str(m0s1, &[u8])` | ≤16B ASCII + 双帧 + 回显校验 | ⚠ 仅静态一致，待支持盒验证 |
| `M_ChkSupportEnc` | `chk_support_enc()` | 鉴权 E 位 | ✅ |
| `M_ChkPwStat` | `chk_pw_stat()` | E 位门控 `-2` | ⚠ 未在支持盒验证 |
| `M_SetPw` | `set_pw(pw, max_attempts)` | E 位门控 `-2` | ⚠ 未在支持盒验证 |
| `M_VerifyPw` | `verify_pw(pw)` | E 位门控 `-2` | ⚠ 未在支持盒验证 |
| `M_WrEncData` | `wr_enc_data(&[u8])` | E 位门控 `-2`，≤56B/块 + 回读 | ⚠ 未在支持盒验证 |
| `M_RdEncData` | `rd_enc_data(&mut [u8])` | E 位门控 `-2`，≤1000B | ⚠ 未在支持盒验证 |
| `M_InitParam` | `init_param()` | 恢复默认 7 组延时对 | ✅ |
| `M_SetParam` | `set_param(idx, a, b)` | 会话存储（原生默认不套用人为延时） | ✅ |

### 5.2 键盘（15 项）

| 厂商接口 | 原生方法 | 关键语义 | 验证状态 |
| --- | --- | --- | --- |
| `M_KeyPress` / `Down` / `Up` / `State` | `key_press_hid` / `key_down_hid` / `key_up_hid` / `key_state_hid` | HID usage（6KRO） | ✅ |
| `M_KeyPress2` / `Down2` / `Up2` / `State2` | `key_press` / `key_down` / `key_up` / `key_state` | `Vk` 接口 | ✅ |
| `M_ReleaseAllKey` | `release_all_key()` | 幂等（空闲零发包） | ✅ |
| `M_NumLock` / `CapsLock` / `ScrollLockLedState` | `numlock_led` / `caps_lock_led` / `scroll_lock_led` | `01 F7`，掩码在 `resp[5]` | ✅ 真机位翻转 |
| `M_KeyInputString` | `key_input_string_ascii(&str)` | CapsLock 感知 + Shift 组合 | ✅ |
| `M_KeyInputStringGBK` | `key_input_string_gbk(&[u8])` | 全角 ASCII 折叠 | ✅ |
| `M_KeyInputStringUnicode` | `key_input_string_unicode(&str)` | Unicode 直通 | ✅ |

### 5.3 鼠标（25 项）

| 厂商接口 | 原生方法 | 关键语义 | 验证状态 |
| --- | --- | --- | --- |
| `M_LeftClick` / `LeftDoubleClick` | `left_click` / `left_double_click` | 零人为延时 | ✅ |
| `M_LeftDown` / `LeftUp` | `left_down` / `left_up` | `bit0` | ✅ |
| `M_RightClick` / `Down` / `Up` | `right_click` / `right_down` / `right_up` | `bit1` | ✅ |
| `M_MiddleClick` / `Down` / `Up` | `middle_click` / `middle_down` / `middle_up` | `bit2` | ✅ |
| `M_ReleaseAllMouse` | `release_all_mouse()` | 幂等 | ✅ |
| `M_MouseKeyState` | `mouse_key_state(MouseButton)` | 本地状态表 | ✅ |
| `M_MouseWheel` | `mouse_wheel(delta)` | 每步 `±1` | ✅ |
| `M_ResetMousePos` | `reset_mouse_pos()` | 关绝对模式 + 饱和回原点 | ✅ |
| `M_MoveR` | `move_r(dx, dy)` | `±126`/段，零延时 | ✅ |
| `M_MoveTo` | `move_to(x, y)` | `i64` 差值防溢出 | ✅ |
| `M_GetCurrMousePos` / `X` / `Y` | `get_curr_mouse_pos[_x/_y]` | 本地虚拟坐标基准 | ✅ |
| `M_MoveR2` / `M_MoveTo2` | `move_r2` / `move_to2` | 系统 `GetCursorPos` 基准 | ✅ |
| `M_GetCurrMousePos2` | `get_curr_mouse_pos2()` | 读取当前宿主光标 | ✅ |
| `M_ResolutionUsed` | `resolution_used(w, h)` | 纯主机侧 | ✅ |
| `M_MoveTo3` / `M_MoveTo3_D` | `move_to3` / `move_to3_d` | 单报文一步到位 | ✅ 全屏 8 点 0 误差 |

### 5.4 通用（3 项）

| 厂商接口 | 原生方法 | 验证状态 |
| --- | --- | --- |
| `M_Delay` | `delay(ms)` | ✅ |
| `M_DelayRandom` | `delay_random(min, max)` | ✅ |
| `M_RandDomNbr` | `random(min, max)` | ✅ |

### 5.5 GUI 扩展能力补齐（超出 67 导出）

| 能力 | 原生入口 | 说明 |
| --- | --- | --- |
| 设备信息聚合 | `Device::identity()` | 聚合修正后 VID/PID、SN、能力位、产品名 |
| 生产日期候选 | `Device::production_date_raw()` | 信息块 SN 后 4 稳定字节（⚠ 编码未定案） |
| 信息块原始帧 | `Device::info_block_raw()` | 65B 原始快照 |
| 单/双头判定 | `Device::is_dual_head()` | 被控段非 0 |
| 设备重启 | `Device::reboot_device(Duration)` | `CM_Reenumerate_DevNode` + 等待重现 + 重连（⚠ 不刷新 VID/PID 描述符） |
| 未识别盒子枚举 | `discovery::list_unknown_boxes()` | 符合 `0xFFA0`/VID 范围但不在目录内 |
| 配置 INI 互通 | `save_identity_ini` / `load_identity_ini` | 兼容厂商工具 INI 布局 |
| 真实设备改装 | `realdev::random_real_device` + `apply_real_device` | 14 条目录 + 尾数类规则 + 设备名规则 |

---

## 6. 单帧多命令批处理实测否决结论

为评估是否能通过「单帧内嵌多条子命令」摊薄每包 ~7.8 ms USB 硬件往返地板，已在真机（C103/0103，固件 `0x7407`）运行 `tools/latprobe --batch`：

| 实验 | 帧内容 | 实测落点/位移 | 判定 |
| --- | --- | --- | --- |
| T1 对照 | 单条绝对 `(700, 300)`，`len=7` | `(700, 300)` | 正常 |
| T2 | 双绝对 `(700,300)+(1100,300)`，`len=14` | `(700, 300)` | **仅执行首条** |
| T3 | 单绝对 + 8B 尾部填充，`len=15` | `(700, 300)` | 首条正常，尾部被静默丢弃 |
| T4 | 双绝对跨轴 `(700,300)+(500,700)`，`len=14` | `(700, 300)` | **仅执行首条** |
| R1 / R2 | 单帧相对 `dx=50` / `dx=100` | 113 px / 247 px | 正常（含 Windows 指针加速） |
| R3 | 两条 `dx=50` **分帧** | 227 px | ≈ 2 × 单条（均执行） |
| R4 | 两条 `dx=50` **合帧** | **113 px** | **仅执行首条** |

全部合帧均返回 `[2] = 0x00`（不报错、不置忙）。**结论：固件 `0x7407` 不按 `frame[4]` 循环解析子命令，软件层单帧批处理不可行**。`Sequence::play` 当前逐条执行；若未来固件升级支持多子命令，仅需在 `Sequence::play` 内部切换为合帧发送，公开 API 保持不变。
