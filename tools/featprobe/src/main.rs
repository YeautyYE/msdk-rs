//! 新功能真机验证探针（featprobe）：discovery / diagnostics / sequence / hotkey /
//! profile / calibrate / reconnect 全部能力。
//!
//! 运行：`cargo run --release --manifest-path tools/featprobe/Cargo.toml -- [--only NAME]`
//!
//! 注意：会真实移动被控机鼠标并按键，请确认分辨率与屏幕一致。
//!
//! `--only` 可选值：discovery | diag | seq | hotkey | profile | calibrate | reconnect。
//! 不加参数 = 全部连跑。

use std::time::Instant;

use msdk_rs::discovery::{list_boxes, list_devices};
use msdk_rs::keys::{Key, Vk};
use msdk_rs::profile::DeviceProfile;
use msdk_rs::sequence::SequenceBuilder;
use msdk_rs::{open, Hotkey, OpenOptions};

fn parse_only() -> Option<String> {
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        if let Some(v) = arg.strip_prefix("--only=") {
            return Some(v.to_owned());
        }
        if arg == "--only" {
            return it.next();
        }
        if !arg.starts_with('-') {
            return Some(arg);
        }
    }
    None
}

fn main() {
    if std::env::args().any(|a| a == "-h" || a == "--help") {
        println!(
            "msdk-featprobe — 功能探测工具\n\
             用法: msdk-featprobe [--only discovery|diag|seq|hotkey|profile|calibrate|reconnect]"
        );
        return;
    }
    if !cfg!(windows) {
        println!(
            "提示: msdk-featprobe 为 Windows 真机探针工具，请在 Windows 主机上连接盒子后运行。"
        );
        return;
    }
    let only = parse_only();
    let mut failed = false;
    let mut run = |name: &str, f: fn() -> Result<(), Box<dyn std::error::Error>>| {
        let should_run = match only.as_deref() {
            Some(o) => o == name,
            None => true,
        };
        if !should_run {
            return;
        }
        println!("\n===== {name} =====");
        if let Err(e) = f() {
            eprintln!("[FAIL] {name}: {e}");
            failed = true;
        }
    };
    run("discovery", run_discovery);
    run("diag", run_diag);
    run("seq", run_seq);
    run("hotkey", run_hotkey);
    run("profile", run_profile);
    run("calibrate", run_calibrate);
    run("reconnect", run_reconnect);
    if failed {
        std::process::exit(1);
    }
}

fn open_dev() -> msdk_rs::Device {
    open(OpenOptions::default()).unwrap_or_else(|e| {
        eprintln!("打开盒子失败: {e}");
        std::process::exit(1);
    })
}

fn run_discovery() -> Result<(), Box<dyn std::error::Error>> {
    let all = list_devices(None, None);
    println!("在线 HID 设备接口: {} 个", all.len());
    for d in all {
        println!(
            "  path={}  VID={:04X} PID={:04X} version={:04X} usagePage={:04X} usage={} feat={}",
            d.path, d.vid, d.pid, d.version, d.usage_page, d.usage, d.feature_report_len
        );
    }
    let boxes = list_boxes();
    println!("易键鼠盒子(usagePage=FFA0): {} 台", boxes.len());
    for b in &boxes {
        println!(
            "  -> VID={:04X} PID={:04X} version={:04X}",
            b.vid, b.pid, b.version
        );
    }
    if boxes.is_empty() {
        println!("  [FAIL] 未发现盒子");
    }
    Ok(())
}

fn run_diag() -> Result<(), Box<dyn std::error::Error>> {
    let dev = open_dev();
    let d = dev.diagnostics();
    println!(
        "serial={} master={:04X}/{:04X} slave={:?}/{:?}",
        d.serial, d.master_vid, d.master_pid, d.slave_vid, d.slave_pid
    );
    println!(
        "abs_enabled={} resolution={:?} calibration={:?}",
        d.abs_enabled, d.resolution, d.calibration
    );
    println!(
        "stats: ok={} busy={} io_err={} timeouts={} keepalives={}",
        d.stats.commands_ok,
        d.stats.busy_retries,
        d.stats.io_errors,
        d.stats.timeouts,
        d.stats.keepalives
    );
    println!("last_error={:?}", d.last_error);
    println!("[OK] diagnostics");
    let _ = dev.release_all();
    Ok(())
}

fn run_seq() -> Result<(), Box<dyn std::error::Error>> {
    let dev = open_dev();
    dev.resolution_used(2560, 1600)?;
    let (hx, hy) = dev.get_curr_mouse_pos2()?;
    let mut sb = SequenceBuilder::new();
    sb.with_name("featprobe-demo")
        .key_press(Vk::from(Key::A), 2)
        .left_click(1)
        .delay_ms(30)
        .move_r(40, 0)
        .key_press(Vk::from(Key::B), 1);
    let seq = sb.build();
    println!("序列 '{}' 动作数={}", seq.name(), seq.len());
    let t = Instant::now();
    let rep = dev.play(&seq)?;
    println!(
        "play: succeeded={}/{} failed_at={:?} elapsed={:?} ({:?})",
        rep.succeeded,
        rep.actions,
        rep.failed_at,
        rep.elapsed,
        t.elapsed()
    );
    if rep.failed_at.is_some() {
        let _ = dev.release_all();
        return Err(format!("序列部分失败: failed_at={:?}", rep.failed_at).into());
    }
    let (cx, cy) = dev.get_curr_mouse_pos2()?;
    let _ = dev.move_r(hx - cx, hy - cy);
    println!("[OK] sequence (光标归位至 ({hx},{hy}))");
    let _ = dev.release_all();
    Ok(())
}

fn run_hotkey() -> Result<(), Box<dyn std::error::Error>> {
    let dev = open_dev();
    let hk = Hotkey::parse("Ctrl+Shift+F12").ok_or("解析组合键失败")?;
    println!("hotkey = {}", hk.describe());
    dev.press_hotkey(&hk)?;
    println!("[OK] press_hotkey({hk}) —— 目标机应收到 Ctrl+Shift+F12");
    let _ = dev.release_all();
    Ok(())
}

fn run_profile() -> Result<(), Box<dyn std::error::Error>> {
    let dev = open_dev();
    let p = DeviceProfile::capture(&dev)?;
    println!("capture:\n{}", p.to_string());
    let path = std::env::temp_dir().join(format!("msdk_featprobe_{}.prof", std::process::id()));
    p.save(&path)?;
    let loaded = DeviceProfile::load(&path)?;
    let _ = std::fs::remove_file(&path);
    if loaded != p {
        let _ = dev.release_all();
        return Err("profile save/load roundtrip 不一致".into());
    }
    println!("save/load roundtrip OK: {}", path.display());
    loaded.apply(&dev)?;
    println!("[OK] profile apply");
    let _ = dev.release_all();
    Ok(())
}

fn run_calibrate() -> Result<(), Box<dyn std::error::Error>> {
    let dev = open_dev();
    dev.resolution_used(2560, 1600)?;
    let (cx0, cy0) = dev.get_curr_mouse_pos2()?;
    let (tx, ty) = (1280, 800);
    println!("当前光标=({cx0},{cy0}) 目标=({tx},{ty})");
    let (ex, ey) = dev.measure_absolute_error(tx, ty)?;
    println!("绝对移动误差(实际-目标)=({ex},{ey}) px");
    if ex.abs() > 4 || ey.abs() > 4 {
        println!("  -> 误差较大，尝试 auto_calibrate 应用偏移");
        let (ex2, ey2) = dev.auto_calibrate(tx, ty)?;
        println!(
            "  auto_calibrate 后偏差=({ex2},{ey2}) 当前校准={:?}",
            dev.calibration()
        );
        dev.clear_calibration()?;
        println!("  (已清除校准，恢复默认)");
    } else {
        println!("  -> 误差在容差内，无需校准");
    }
    println!("[OK] calibrate");
    let _ = dev.release_all();
    Ok(())
}

fn run_reconnect() -> Result<(), Box<dyn std::error::Error>> {
    let dev = open_dev();
    let serial_before = dev.serial()?;
    let t = Instant::now();
    dev.reconnect()?;
    println!("reconnect 成功，耗时 {:?}", t.elapsed());
    let serial_after = dev.serial()?;
    if serial_after != serial_before {
        let _ = dev.release_all();
        return Err(format!("重连后序列号不一致: {serial_before} != {serial_after}").into());
    }
    println!("[OK] reconnect (serial={serial_after})");
    let _ = dev.release_all();
    Ok(())
}
