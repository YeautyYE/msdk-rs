//! 键盘演示：VK 接口、HID usage 接口、组合键、按键状态与 ASCII 字符串输入。
//!
//! 运行：`cargo run --release --example keyboard`
//! 沙盒模拟：`cargo run --features mock --example keyboard`

#![expect(clippy::print_stdout, reason = "CLI example outputs to terminal")]

use msdk_rs::keys::{Key, Vk};
use msdk_rs::{MsdkResult, OpenOptions};

fn main() -> MsdkResult<()> {
    let dev = msdk_rs::open(OpenOptions::default())?;

    dev.key_press(Vk::from(Key::F5), 1)?;

    dev.key_down(Vk::from(Key::Ctrl))?;
    dev.key_down(Vk::from(Key::A))?;
    dev.key_up(Vk::from(Key::A))?;
    dev.key_up(Vk::from(Key::Ctrl))?;

    dev.key_press_hid(0x04, 1)?;

    dev.key_down(Vk::from(Key::Shift))?;
    println!("Shift 按下: {}", dev.key_state(Vk::from(Key::Shift))?);
    dev.key_up(Vk::from(Key::Shift))?;
    println!("Shift 弹起: {}", dev.key_state(Vk::from(Key::Shift))?);

    dev.key_input_string_ascii("Hello 123!")?;

    drop(dev.release_all());
    Ok(())
}
