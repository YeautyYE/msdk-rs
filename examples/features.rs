//! 新功能层示例：发现 / 诊断 / 序列 / 组合键 / 校准 / 快照 / 重连。
//!
//! 运行：`cargo run --example features`
//! 沙盒模拟：`cargo run --features mock --example features`

#![expect(clippy::print_stdout, reason = "CLI example outputs to terminal")]

use msdk_rs::discovery::{list_boxes, list_devices};
use msdk_rs::keys::{Key, Vk};
use msdk_rs::profile::DeviceProfile;
use msdk_rs::sequence::SequenceBuilder;
use msdk_rs::{open, Hotkey, MsdkResult, OpenOptions};

fn main() -> MsdkResult<()> {
    println!("在线 HID 接口: {}", list_devices(None, None).len());
    for b in list_boxes() {
        println!(
            "  盒子 VID={:04X} PID={:04X} 固件={:04X}",
            b.vid, b.pid, b.version
        );
    }

    let dev = open(OpenOptions::default())?;
    let d = dev.diagnostics();
    println!(
        "已连接 serial={} 主控={:04X}/{:04X} ok={} last_error={:?}",
        d.serial, d.master_vid, d.master_pid, d.stats.commands_ok, d.last_error
    );

    dev.resolution_used(2560, 1600)?;
    let mut builder = SequenceBuilder::new();
    builder
        .with_name("demo")
        .key_press(Vk::from(Key::A), 2)
        .left_click(1)
        .move_to3(800, 600)
        .delay_ms(20)
        .type_ascii("Hello");
    let seq = builder.build();
    let rep = dev.play(&seq)?;
    println!(
        "序列 '{}': {}/{} 成功, 耗时 {:?}",
        seq.name(),
        rep.succeeded,
        rep.actions,
        rep.elapsed
    );

    let hk = Hotkey::parse("Ctrl+Shift+Esc").expect("组合键解析失败");
    println!("触发 {}", hk.describe());
    dev.press_hotkey(&hk)?;
    dev.press_keys(&[Key::Ctrl, Key::Alt, Key::Delete])?;

    dev.set_calibration(0, 0)?;
    let (ex, ey) = dev.measure_absolute_error(1280, 800)?;
    println!("绝对移动误差 = ({ex}, {ey}) px");

    let prof = DeviceProfile::capture(&dev)?;
    let path = std::env::temp_dir().join("msdk_demo.prof");
    prof.save(&path)?;
    let loaded = DeviceProfile::load(&path)?;
    loaded.apply(&dev)?;
    drop(std::fs::remove_file(&path));
    println!("快照已保存/加载/应用并清理临时文件");

    dev.reconnect()?;
    println!("重连成功, serial={}", dev.serial()?);

    dev.release_all()?;
    Ok(())
}
