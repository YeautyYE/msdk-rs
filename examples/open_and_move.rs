//! 打开盒子并演示基本键鼠操作（纯原生 HID，零闭源 DLL 依赖）。
//!
//! 运行：`cargo run --release --example open_and_move`
//! 沙盒模拟：`cargo run --features mock --example open_and_move`

#![expect(clippy::print_stdout, reason = "CLI example outputs to terminal")]

use std::time::Duration;

use msdk_rs::keys::{Key, Vk};
use msdk_rs::{MsdkResult, OpenOptions, VidPidField};

fn main() -> MsdkResult<()> {
    let dev = msdk_rs::open(OpenOptions::default())?;
    println!("盒子已打开。");

    if let Ok(sn) = dev.serial() {
        println!("序列号: {sn}");
    }
    let v = dev.get_vid_pid(VidPidField::MasterVid)?;
    let p = dev.get_vid_pid(VidPidField::MasterPid)?;
    println!("主控端 VID/PID: {v:04X}:{p:04X}");

    let key = Vk::from(Key::A);
    dev.key_down(key)?;
    std::thread::sleep(Duration::from_millis(50));
    dev.key_up(key)?;
    println!("按下→弹起 A");

    dev.move_r(100, 50)?;
    println!("相对移动 (+100, +50)");

    dev.resolution_used(2560, 1600)?;
    dev.move_to3_d(400, 300)?;
    println!("绝对移动 -> (400, 300)");

    drop(dev.release_all());
    Ok(())
}
