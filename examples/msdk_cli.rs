//! # msdk_cli — 易键鼠盒子命令行演示工具（纯原生 HID，零闭源 DLL 依赖）
//!
//! 构建：`cargo build --release --example msdk_cli`
//! 沙盒模拟（跨平台）：`cargo run --features mock --example msdk_cli -- info`
//! （启用 `mock` feature 时默认使用内存固件模拟器；设 `MSDK_RS_MOCK=0` 可关闭。）

#![expect(
    clippy::print_stdout,
    clippy::print_stderr,
    clippy::exit,
    reason = "CLI example outputs to terminal"
)]

use std::path::PathBuf;
use std::time::Duration;

use msdk_rs::keys::{Hotkey, Key, MouseButton, Vk};
use msdk_rs::{realdev, Device, OpenOptions};

const DEFAULT_WIDTH: i32 = 2560;
const DEFAULT_HEIGHT: i32 = 1600;

struct Args {
    width: i32,
    height: i32,
    rest: Vec<String>,
}

type CliResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn main() {
    let args = parse_args(std::env::args().skip(1).collect());
    if let Err(e) = run(&args) {
        eprintln!("错误：{e}");
        std::process::exit(1);
    }
}

fn print_usage() {
    println!(
        r#"msdk_cli — 易键鼠盒子 CLI（msdk-rs 用法演示）

用法：msdk_cli [--width W] [--height H] <command> [args]

全局参数：
  --width <px>     被控机屏幕宽（默认 {DEFAULT_WIDTH}）
  --height <px>    被控机屏幕高（默认 {DEFAULT_HEIGHT}）
  -h, --help       显示本帮助

信息：
  list                              枚举在位盒子（确证 + 未识别）
  info                              完整设备信息（身份/能力/LED/光标/统计）
  leds                              读 Num/Caps/Scroll Lock LED
  realdev [list|brands|random]      身份候选 / 品牌 VID 表 / 随机切换真实设备
  ini <save|load> [path]            导出或读取厂商兼容 配置.ini

键盘：
  key press <key...>                单键或组合键（如 Ctrl Shift A，或 VK 0x41）
  key down <key> / key up <key>     按下保持 / 弹起
  key state <key>                   查询本会话按键状态
  key hotkey <combo>                组合键（如 Ctrl+Shift+Esc / Win+D）
  key type <text>                   键入 ASCII 字符串

鼠标：
  mouse pos                         当前系统光标位置
  mouse move <dx> <dy>              相对移动
  mouse abs <x> <y>                 绝对移动（使用 --width/--height）
  mouse click <btn> [n]             点击（left/right/middle，默认 1 次）
  mouse dblclick <btn>              双击
  mouse down <btn> / mouse up <btn> 按下 / 弹起
  mouse wheel <delta>               滚轮（正=上，负=下）
  mouse calibrate [x] [y]           绝对移动自动校准（默认屏幕中心）
  mouse absconfig <on|off>          盒子端绝对移动开关（M_SetAbsCfg）

设备管理：
  reboot                            USB 重新枚举 + 等待重现 + 重连（≤30s）
  setvidpid <vid> <pid> [sv] [sp]   设置新 VID/PID（16 进制；省略 sv/sp 保持当前）
  reset                             恢复出厂 VID/PID（双头 主 C216/0102 + 被 C216/0209）
  prodstr <name>                    设置主控端产品名（≤16 个 ASCII 可见字符）"#
    );
}

fn parse_args(raw: Vec<String>) -> Args {
    let (mut width, mut height, mut rest) = (DEFAULT_WIDTH, DEFAULT_HEIGHT, Vec::new());
    let mut it = raw.into_iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--width" | "-W" => width = next_pos(&mut it, &a),
            "--height" | "-H" => height = next_pos(&mut it, &a),
            "-h" | "--help" => {
                print_usage();
                std::process::exit(0);
            }
            _ => rest.push(a),
        }
    }
    Args {
        width,
        height,
        rest,
    }
}

fn next_pos(it: &mut impl Iterator<Item = String>, flag: &str) -> i32 {
    let v = it.next().unwrap_or_else(|| {
        eprintln!("错误：{flag} 需要正整数值");
        std::process::exit(2);
    });
    match v.parse::<i32>() {
        Ok(n) if n > 0 => n,
        _ => {
            eprintln!("错误：{flag} 需要正整数，得到 {v}");
            std::process::exit(2);
        }
    }
}

fn run(args: &Args) -> CliResult {
    let rest = &args.rest;
    match rest.first().map(String::as_str).unwrap_or("") {
        "list" => cmd_list(),
        "info" => {
            let (dev, vp) = open_any_box()?;
            cmd_info(&dev, vp)?;
        }
        "leds" => {
            let (dev, _) = open_any_box()?;
            println!(
                "NumLock   : {}\nCapsLock  : {}\nScrollLock: {}",
                dev.numlock_led()?,
                dev.caps_lock_led()?,
                dev.scroll_lock_led()?
            );
        }
        "key" => {
            let (dev, _) = open_any_box()?;
            cmd_key(&dev, &rest[1..])?;
        }
        "mouse" => {
            let (dev, _) = open_any_box()?;
            cmd_mouse(&dev, &rest[1..], args.width, args.height)?;
        }
        "reboot" => cmd_reboot()?,
        "realdev" => cmd_realdev(&rest[1..])?,
        "setvidpid" => cmd_setvidpid(&rest[1..])?,
        "reset" => cmd_reset()?,
        "prodstr" => cmd_prodstr(&rest[1..])?,
        "ini" => cmd_ini(&rest[1..])?,
        "" | "help" => print_usage(),
        other => return Err(format!("未知命令：{other}（`help` 看全部命令）").into()),
    }
    Ok(())
}

fn open_any_box() -> CliResult<(Device, (u16, u16))> {
    let dev = msdk_rs::open(OpenOptions::default())?;
    let id = dev.identity()?;
    eprintln!(
        "发现盒子: {:04X}:{:04X}（{}）",
        id.master_vid,
        id.master_pid,
        if id.is_dual_head { "双头" } else { "单头" }
    );
    Ok((dev, (id.master_vid, id.master_pid)))
}

fn cmd_list() {
    let boxes = msdk_rs::discovery::list_boxes();
    println!("确证的易键鼠盒子（0xFFA0 / usage 1）：{} 台", boxes.len());
    for b in &boxes {
        println!(
            "  {:04X}:{:04X}  ver={:04X}  report_len={}  path={}",
            b.vid, b.pid, b.version, b.feature_report_len, b.path
        );
    }
    let unknown = msdk_rs::discovery::list_unknown_boxes();
    if !unknown.is_empty() {
        println!("未识别盒子：{} 台", unknown.len());
        for u in &unknown {
            println!(
                "  {:04X}:{:04X}  ver={:04X}  report_len={}  path={}",
                u.vid, u.pid, u.version, u.feature_report_len, u.path
            );
        }
    }
    if boxes.is_empty() && unknown.is_empty() {
        println!("  （未发现盒子；请检查 USB 连接，或使用 `--features mock` 运行模拟器）");
    }
}

fn cmd_info(dev: &Device, (ov, op): (u16, u16)) -> CliResult {
    let id = dev.identity()?;
    println!("── 设备身份 ─────────────────────────────");
    println!(
        "主控端 VID/PID : {:04X}:{:04X}",
        id.master_vid, id.master_pid
    );
    println!(
        "被控端 VID/PID : {:04X}:{:04X}（{}）",
        id.slave_vid,
        id.slave_pid,
        if id.is_dual_head { "双头" } else { "单头" }
    );
    println!("序列号         : {}", id.serial);
    println!(
        "可改 VID/PID   : {}（34B 设备表 len=0x22 可改）",
        id.is_modifiable
    );
    println!("可改产品名     : {}（鉴权 S 位）", id.can_change_name);
    println!("支持加密       : {}（鉴权 E 位）", id.supports_enc);
    println!("生产日期候选   : {:02X?}", id.production_date_raw);
    if let Some(m) = id.model {
        println!("型号识别       : {m}");
    }
    if let Some(p) = &id.product_name {
        println!("产品名         : {p}");
    }
    if let Some(e) = msdk_rs::discovery::list_devices(Some(ov), Some(op))
        .into_iter()
        .find(|e| e.vid == ov && e.pid == op)
    {
        println!("固件版本       : {:04X}", e.version);
    }
    println!("── 实时状态 ─────────────────────────────");
    println!(
        "LED (N/C/S)    : {} / {} / {}",
        matches!(dev.numlock_led(), Ok(true)),
        matches!(dev.caps_lock_led(), Ok(true)),
        matches!(dev.scroll_lock_led(), Ok(true))
    );
    match dev.get_curr_mouse_pos2() {
        Ok((cx, cy)) => println!("系统光标       : ({cx}, {cy})"),
        Err(e) => println!("系统光标       : 读取失败（{e:?}）"),
    }
    let d = dev.diagnostics();
    println!(
        "绝对移动开关   : {}（本会话）",
        if d.abs_enabled { "开" } else { "关" }
    );
    println!(
        "传输统计       : ok={} busy={} io_err={} timeout={} keepalive={}",
        d.stats.commands_ok,
        d.stats.busy_retries,
        d.stats.io_errors,
        d.stats.timeouts,
        d.stats.keepalives
    );
    if let Some((t, msg)) = d.last_error {
        println!("最近命令失败   : t={t} {msg}");
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum KeyTok {
    Named(Key),
    RawVk(Vk),
}

impl KeyTok {
    fn vk(self) -> Vk {
        match self {
            Self::Named(k) => Vk::from(k),
            Self::RawVk(v) => v,
        }
    }
    fn label(self) -> String {
        match self {
            Self::Named(k) => k.name().to_owned(),
            Self::RawVk(v) => format!("VK {:#04X}", v.0),
        }
    }
}

fn parse_key(t: &str) -> CliResult<KeyTok> {
    if let Some(k) = Key::from_name(t).or_else(|| {
        let up = t.to_ascii_uppercase();
        (up != "WIN").then(|| Key::from_name(&up)).flatten()
    }) {
        return Ok(KeyTok::Named(k));
    }
    let alias = match t.to_ascii_uppercase().as_str() {
        "WIN" | "LWIN" => Some(Vk(0x5B)),
        "RWIN" => Some(Vk(0x5C)),
        "APPS" => Some(Vk(0x5D)),
        _ => None,
    };
    if let Some(v) = alias {
        return Ok(KeyTok::RawVk(v));
    }
    let raw = if let Some(h) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        parse_hex_u8(h)
    } else {
        parse_dec_u8(t)
    };
    raw.map(|v| KeyTok::RawVk(Vk(v)))
        .ok_or_else(|| format!("无法解析按键：{t}（键名或 VK 码，如 A / Ctrl / 0x41）").into())
}

#[expect(
    clippy::disallowed_methods,
    reason = "CLI key parser tries hex before decimal"
)]
fn parse_hex_u8(s: &str) -> Option<u8> {
    u8::from_str_radix(s, 16).ok()
}

#[expect(
    clippy::disallowed_methods,
    reason = "CLI key parser falls back to error message on invalid number"
)]
fn parse_dec_u8(s: &str) -> Option<u8> {
    s.parse::<u8>().ok()
}

#[expect(
    clippy::disallowed_methods,
    reason = "CLI optional coordinate falls back to screen center"
)]
fn parse_opt_i32(arg: Option<&String>) -> Option<i32> {
    arg?.parse::<i32>().ok()
}

#[expect(
    clippy::disallowed_methods,
    reason = "CLI optional click count falls back to 1"
)]
fn parse_opt_u32(arg: Option<&String>) -> Option<u32> {
    arg?.parse::<u32>().ok()
}

fn press_tokens(dev: &Device, toks: &[KeyTok]) -> CliResult {
    for &tok in toks {
        dev.key_press(tok.vk(), 1)?;
        println!("已按键: {}", tok.label());
    }
    Ok(())
}

fn is_modifier(k: Key) -> bool {
    matches!(
        k,
        Key::Ctrl | Key::Shift | Key::Alt | Key::RightCtrl | Key::RightShift | Key::RightAlt
    )
}

fn cmd_key_press(dev: &Device, args: &[String]) -> CliResult {
    if args.is_empty() {
        return Err("press 至少需要一个键".into());
    }
    let toks: Vec<KeyTok> = args
        .iter()
        .map(|t| parse_key(t))
        .collect::<CliResult<_>>()?;
    let named: Vec<Key> = toks
        .iter()
        .filter_map(|t| match t {
            KeyTok::Named(k) => Some(*k),
            _ => None,
        })
        .collect();
    if named.len() == toks.len() && named.iter().any(|k| is_modifier(*k)) {
        dev.press_keys(&named)?;
        println!(
            "组合键已触发: {}",
            named.iter().map(|k| k.name()).collect::<Vec<_>>().join("+")
        );
    } else {
        press_tokens(dev, &toks)?;
    }
    Ok(())
}

fn cmd_key(dev: &Device, rest: &[String]) -> CliResult {
    match rest.first().map(String::as_str).unwrap_or("") {
        "press" => cmd_key_press(dev, &rest[1..])?,
        sub @ ("down" | "up") => {
            let tok = parse_key(rest.get(1).ok_or("down/up 需要一个键参数")?)?;
            if sub == "down" {
                dev.key_down(tok.vk())?;
                println!("已按下（保持）: {}", tok.label());
            } else {
                dev.key_up(tok.vk())?;
                println!("已弹起: {}", tok.label());
            }
        }
        "state" => {
            let t = rest.get(1).ok_or("state 需要一个键参数")?;
            let on = dev.key_state(parse_key(t)?.vk())?;
            println!("{t} 当前状态: {on}（本会话）");
        }
        "hotkey" => {
            let combo = rest
                .get(1)
                .ok_or("hotkey 需要组合键参数（如 Ctrl+Shift+Esc）")?;
            let hk = Hotkey::parse(combo).ok_or_else(|| format!("无法解析组合键：{combo}"))?;
            dev.press_hotkey(&hk)?;
            println!("组合键已触发: {}", hk.describe());
        }
        "type" => {
            let text = rest.get(1).ok_or("type 需要字符串参数")?;
            dev.key_input_string_ascii(text)?;
            println!("已键入: {text}");
        }
        other => {
            return Err(
                format!("未知 key 子命令：{other}（press/down/up/state/hotkey/type）").into(),
            )
        }
    }
    Ok(())
}

fn parse_btn(t: &str) -> CliResult<MouseButton> {
    match t.to_ascii_lowercase().as_str() {
        "left" | "l" | "1" => Ok(MouseButton::Left),
        "right" | "r" | "2" => Ok(MouseButton::Right),
        "middle" | "mid" | "m" | "3" => Ok(MouseButton::Middle),
        _ => Err(format!("无法解析鼠标键：{t}（left/right/middle）").into()),
    }
}

fn arg_i32(rest: &[String], idx: usize, what: &str) -> CliResult<i32> {
    let s = rest.get(idx).ok_or_else(|| format!("缺少参数：{what}"))?;
    s.parse::<i32>()
        .map_err(|e| format!("{what} 需要整数，得到 {s} ({e})").into())
}

fn cmd_mouse_button(dev: &Device, sub: &str, rest: &[String]) -> CliResult {
    match sub {
        "click" => {
            let btn = parse_btn(rest.get(1).ok_or("mouse click 需要按键参数")?)?;
            let n = parse_opt_u32(rest.get(2)).unwrap_or(1).max(1);
            match btn {
                MouseButton::Left => dev.left_click(n)?,
                MouseButton::Right => dev.right_click(n)?,
                MouseButton::Middle => dev.middle_click(n)?,
            }
            println!("已点击: {btn:?} ×{n}");
        }
        "dblclick" => {
            let btn = parse_btn(rest.get(1).ok_or("mouse dblclick 需要按键参数")?)?;
            match btn {
                MouseButton::Left => dev.left_double_click(1)?,
                MouseButton::Right => dev.right_click(2)?,
                MouseButton::Middle => dev.middle_click(2)?,
            }
            println!("已双击: {btn:?}");
        }
        "down" | "up" => {
            let btn = parse_btn(rest.get(1).ok_or("down/up 需要按键参数")?)?;
            match (sub, btn) {
                ("down", MouseButton::Left) => dev.left_down()?,
                ("down", MouseButton::Right) => dev.right_down()?,
                ("down", MouseButton::Middle) => dev.middle_down()?,
                (_, MouseButton::Left) => dev.left_up()?,
                (_, MouseButton::Right) => dev.right_up()?,
                (_, MouseButton::Middle) => dev.middle_up()?,
            }
            println!("已{}: {btn:?}", if sub == "down" { "按下" } else { "弹起" });
        }
        _ => return Err(format!("未知 mouse 按键子命令：{sub}").into()),
    }
    Ok(())
}

fn cmd_mouse(dev: &Device, rest: &[String], width: i32, height: i32) -> CliResult {
    let sub = rest.first().map(String::as_str).unwrap_or("");
    match sub {
        "pos" => {
            let (x, y) = dev.get_curr_mouse_pos2()?;
            println!("系统光标: ({x}, {y})");
        }
        "move" => {
            let (dx, dy) = (arg_i32(rest, 1, "dx")?, arg_i32(rest, 2, "dy")?);
            let (x0, y0) = dev.get_curr_mouse_pos2()?;
            dev.move_r2(dx, dy)?;
            std::thread::sleep(Duration::from_millis(60));
            let (x1, y1) = dev.get_curr_mouse_pos2()?;
            println!("相对移动 ({dx}, {dy}): ({x0}, {y0}) → ({x1}, {y1})");
        }
        "abs" => {
            let (x, y) = (arg_i32(rest, 1, "x")?, arg_i32(rest, 2, "y")?);
            dev.resolution_used(width, height)?;
            dev.move_to3_d(x, y)?;
            std::thread::sleep(Duration::from_millis(60));
            let (ax, ay) = dev.get_curr_mouse_pos2()?;
            println!(
                "绝对移动: 目标 ({x}, {y}) [{width}×{height}], 实际 ({ax}, {ay}), 误差 ({}, {})",
                ax - x,
                ay - y
            );
        }
        "click" | "dblclick" | "down" | "up" => cmd_mouse_button(dev, sub, rest)?,
        "wheel" => {
            let delta = arg_i32(rest, 1, "delta")?;
            dev.mouse_wheel(delta)?;
            println!("滚轮: {delta:+}");
        }
        "calibrate" => {
            let x = parse_opt_i32(rest.get(1)).unwrap_or(width / 2);
            let y = parse_opt_i32(rest.get(2)).unwrap_or(height / 2);
            dev.resolution_used(width, height)?;
            let (ex, ey) = dev.auto_calibrate(x, y)?;
            println!(
                "校准: 目标 ({x}, {y}) 偏差 ({ex}, {ey})，当前偏移 {:?}",
                dev.calibration()
            );
        }
        "absconfig" => {
            let t = rest.get(1).ok_or("mouse absconfig 需要 on|off")?;
            let on = match t.to_ascii_lowercase().as_str() {
                "on" | "1" | "true" => true,
                "off" | "0" | "false" => false,
                _ => return Err(format!("absconfig 参数应为 on|off，得到 {t}").into()),
            };
            dev.set_abs_cfg(on)?;
            println!(
                "盒子端绝对移动: {}",
                if dev.get_abs_cfg()? { "开" } else { "关" }
            );
        }
        other => return Err(format!("未知 mouse 子命令：{other}").into()),
    }
    Ok(())
}

fn cmd_reboot() -> CliResult {
    let (dev, _) = open_any_box()?;
    let before = dev.identity()?;
    println!(
        "重启前: 主 {:04X}:{:04X} sn={}",
        before.master_vid, before.master_pid, before.serial
    );
    dev.reboot_device(Duration::from_secs(30))?;
    let after = dev.identity()?;
    println!(
        "重启成功: 主 {:04X}:{:04X} sn={}",
        after.master_vid, after.master_pid, after.serial
    );
    Ok(())
}

fn conf_label(c: realdev::Confidence) -> &'static str {
    match c {
        realdev::Confidence::Verified => "真机/协议验证",
        realdev::Confidence::Observed => "厂商工具实机记录",
        realdev::Confidence::Reference => "仅参考（不可直接写）",
    }
}

fn reboot_after_write(dev: &Device, new_vid: u16, cur_vid: u16) {
    if new_vid == cur_vid {
        match dev.reboot_device(Duration::from_secs(30)) {
            Ok(()) => println!("盒子已重启并重新打开（原 VID/PID）"),
            Err(e) => println!("提示：重连失败（{e}）"),
        }
    } else {
        println!("VID/PID 已变更：等待重枚举或插拔后按新 VID/PID 重新 open");
        drop(dev.reconnect());
    }
}

fn print_brands() {
    println!("第三方品牌 VID 参考表：");
    for &(vid, name, cls) in realdev::BRAND_VIDS {
        let note = if cls == realdev::vid_class(0xC216) {
            "（与出厂 C216 同尾数类）"
        } else {
            ""
        };
        println!("  {vid:04X}  {name:<24} 类 {cls}{note}");
    }
}

fn run_random_realdev() -> CliResult {
    let (dev, _) = open_any_box()?;
    let id = dev.identity()?;
    let cur = realdev::CurrentIdentity {
        master_vid: id.master_vid,
        slave_vid: id.is_dual_head.then_some(id.slave_vid),
    };
    let Some(t) = realdev::random_real_device(&cur, Some(id.master_vid), None) else {
        println!("当前尾数类下无可写入的真实设备候选（可尝试 reset 或 setvidpid）");
        return Ok(());
    };
    println!(
        "随机选中: {} → {:04X}:{:04X}（{}）",
        t.model,
        t.vid.unwrap_or(0),
        t.pid.unwrap_or(0),
        conf_label(t.confidence)
    );
    match dev.apply_real_device(t) {
        Ok(a) => {
            println!(
                "已写入: 主 {:04X}:{:04X} 被 {:04X}:{:04X}（{} / {}）",
                a.master_vid,
                a.master_pid,
                a.slave_vid,
                a.slave_pid,
                a.expected_master_name,
                a.expected_slave_name.as_deref().unwrap_or("-")
            );
            reboot_after_write(&dev, a.master_vid, id.master_vid);
        }
        Err(e) => println!("写入被拒: {e}"),
    }
    Ok(())
}

fn list_realdev_candidates() -> CliResult {
    let (dev, _) = open_any_box()?;
    let id = dev.identity()?;
    let mcls = realdev::vid_class(id.master_vid);
    println!(
        "当前盒子: {:04X}:{:04X}（{}） 可改={}",
        id.master_vid,
        id.master_pid,
        id.model.unwrap_or("未识别"),
        id.is_modifiable
    );
    println!("同尾数类 {mcls} 可写候选：");
    let mut count = 0usize;
    for d in realdev::KNOWN_REAL_DEVICES {
        let slave_ok = match (id.is_dual_head.then_some(id.slave_vid), d.slave_vid) {
            (Some(sv), Some(dv)) => realdev::vid_class(sv) == realdev::vid_class(dv),
            _ => true,
        };
        if !d.writable() || d.vid_class() != Some(mcls) || !slave_ok {
            continue;
        }
        count += 1;
        let mark = if d.vid == Some(id.master_vid) {
            " ← 当前"
        } else {
            ""
        };
        println!(
            "  {}  {:04X}:{:04X}  [{}]{mark}",
            d.model,
            d.vid.unwrap_or(0),
            d.pid.unwrap_or(0),
            conf_label(d.confidence)
        );
    }
    if count == 0 {
        println!("  （无）");
    }
    Ok(())
}

fn cmd_realdev(rest: &[String]) -> CliResult {
    match rest.first().map(String::as_str).unwrap_or("") {
        "brands" => print_brands(),
        "random" => run_random_realdev()?,
        "" | "list" => list_realdev_candidates()?,
        other => return Err(format!("未知 realdev 子命令：{other}（list/brands/random）").into()),
    }
    Ok(())
}

fn parse_hex16(t: &str, what: &str) -> CliResult<u16> {
    let s = t
        .strip_prefix("0x")
        .or_else(|| t.strip_prefix("0X"))
        .unwrap_or(t);
    u16::from_str_radix(s, 16)
        .map_err(|e| format!("{what} 需要 16 进制 VID/PID，得到 {t} ({e})").into())
}

fn cmd_setvidpid(rest: &[String]) -> CliResult {
    if rest.len() < 2 {
        return Err("setvidpid 至少需要 <vid> <pid>（可选 <svid> <spid>）".into());
    }
    let (mv, mp) = (
        parse_hex16(&rest[0], "mvid")?,
        parse_hex16(&rest[1], "mpid")?,
    );
    let (dev, _) = open_any_box()?;
    let id = dev.identity()?;
    let sv = rest
        .get(2)
        .map(|s| parse_hex16(s, "svid"))
        .transpose()?
        .unwrap_or(id.slave_vid);
    let sp = rest
        .get(3)
        .map(|s| parse_hex16(s, "spid"))
        .transpose()?
        .unwrap_or(id.slave_pid);
    println!(
        "当前: 主 {:04X}:{:04X} 被 {:04X}:{:04X}（可改={}）",
        id.master_vid, id.master_pid, id.slave_vid, id.slave_pid, id.is_modifiable
    );
    match dev.set_new_vid_pid(i32::from(mv), i32::from(mp), i32::from(sv), i32::from(sp)) {
        Ok(()) => {
            println!("已写入: 主 {mv:04X}:{mp:04X} 被 {sv:04X}:{sp:04X}");
            reboot_after_write(&dev, mv, id.master_vid);
        }
        Err(e) => println!("写入被拒: {e}（非 34B 设备表由固件门控返回 -2）"),
    }
    Ok(())
}

fn cmd_reset() -> CliResult {
    let (dev, _) = open_any_box()?;
    let id = dev.identity()?;
    match dev.reset_vid_pid() {
        Ok(()) => {
            println!("出厂帧已发送（主 C216/0102 + 被 C216/0209）");
            if id.master_vid != 0xC216 {
                reboot_after_write(&dev, 0xC216, id.master_vid);
            }
        }
        Err(e) => println!("恢复出厂被拒: {e}（非 34B 不可修改形态返回 -2 属预期）"),
    }
    Ok(())
}

fn cmd_prodstr(rest: &[String]) -> CliResult {
    let name = rest
        .first()
        .ok_or("prodstr 需要名称参数（≤16 个 ASCII 可见字符）")?;
    let (dev, _) = open_any_box()?;
    match dev.set_prod_str(0, name.as_bytes()) {
        Ok(()) => println!("主控端产品名已写入: {name}"),
        Err(e) => println!("写入失败: {e}"),
    }
    Ok(())
}

fn ini_path(arg: Option<&String>) -> PathBuf {
    arg.map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("msdk_rs_identity.ini"))
}

fn cmd_ini(rest: &[String]) -> CliResult {
    let p = ini_path(rest.get(1));
    match rest.first().map(String::as_str).unwrap_or("") {
        "save" => {
            let (dev, _) = open_any_box()?;
            dev.save_identity_ini(&p)?;
            let s = Device::load_identity_ini(&p)?;
            println!(
                "已保存并校验 {}: 主 {:04X}:{:04X} 被 {:04X}:{:04X}（序列号+1={} PID+1={}）",
                p.display(),
                s.master_vid,
                s.master_pid,
                s.slave_vid,
                s.slave_pid,
                s.serial_bump,
                s.pid_bump
            );
        }
        "load" => {
            let s = Device::load_identity_ini(&p)?;
            println!("── 配置.ini（{}）──", p.display());
            println!(
                "主控端: {}  {:04X}:{:04X}",
                s.master_name, s.master_vid, s.master_pid
            );
            println!(
                "被控端: {}  {:04X}:{:04X}",
                s.slave_name, s.slave_vid, s.slave_pid
            );
            println!("计数  : 序列号+1={}  PID+1={}", s.serial_bump, s.pid_bump);
        }
        _ => return Err("ini 需要 save|load 子命令".into()),
    }
    Ok(())
}
