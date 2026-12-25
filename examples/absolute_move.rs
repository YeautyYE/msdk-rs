//! 绝对移动 + LED 查询演示。
//!
//! 运行：`cargo run --release --example absolute_move`
//! 沙盒模拟：`cargo run --features mock --example absolute_move`

#![expect(clippy::print_stdout, reason = "CLI example outputs to terminal")]

use std::time::Duration;

use msdk_rs::{MsdkError, MsdkResult, OpenOptions};

fn main() -> MsdkResult<()> {
    let dev = msdk_rs::open(OpenOptions::default())?;

    let (w, h) = (2560i32, 1600i32);
    if !dev.resolution_used(w, h)? {
        return Err(MsdkError::api("M_ResolutionUsed", -10));
    }

    dev.move_to3_d(w / 2, h / 2)?;
    std::thread::sleep(Duration::from_millis(80));
    println!("绝对移动后系统光标: {:?}", dev.get_curr_mouse_pos2()?);
    println!(
        "LED: NumLock={} CapsLock={} ScrollLock={}",
        dev.numlock_led()?,
        dev.caps_lock_led()?,
        dev.scroll_lock_led()?
    );

    drop(dev.release_all());
    Ok(())
}
