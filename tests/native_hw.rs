//! 真机硬件测试（需要盒子在位；默认 `#[ignore]`）。
//!
//! 运行：`cargo test --release --test native_hw -- --ignored --nocapture --test-threads=1`
//! 会真实移动鼠标、按少量无害键、回读 LED。

use std::time::Duration;

use msdk_rs::keys::{Key, Vk};
use msdk_rs::{OpenMode, OpenOptions, VidPidField};

fn open() -> msdk_rs::Device {
    msdk_rs::open(OpenOptions {
        mode: OpenMode::Scan,
        ..OpenOptions::default()
    })
    .expect("打开盒子（检查 USB/hidserv）")
}

fn move_r_with_retry(dev: &msdk_rs::Device, before: (i32, i32)) -> (i32, i32) {
    let mut moved = (0i32, 0i32);
    for _ in 0..2 {
        dev.move_r(50, 25).expect("move_r");
        std::thread::sleep(Duration::from_millis(120));
        let after = dev.get_curr_mouse_pos2().expect("get_curr_mouse_pos2");
        moved = (after.0 - before.0, after.1 - before.1);
        if moved.0 > 0 && moved.1 > 0 {
            break;
        }
    }
    moved
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires physical msdk hardware"]
    fn hw_open_and_identity() {
        let dev = open();
        let sn = dev.serial().unwrap();
        assert!(!sn.is_empty(), "序列号为空");
        assert_ne!(dev.get_vid_pid(VidPidField::MasterVid).unwrap(), 0);
        assert_ne!(dev.get_vid_pid(VidPidField::MasterPid).unwrap(), 0);
        println!("serial={sn}");
    }

    #[test]
    #[ignore = "requires physical msdk hardware"]
    fn hw_keyboard_roundtrip() {
        let dev = open();
        let k = Vk::from(Key::F5);
        dev.key_down(k).unwrap();
        assert!(dev.key_state(k).unwrap(), "按下后状态应为 true");
        dev.key_up(k).unwrap();
        assert!(!dev.key_state(k).unwrap(), "弹起后状态应为 false");
        dev.release_all_key().unwrap();
    }

    #[test]
    #[ignore = "requires physical msdk hardware"]
    fn hw_mouse_relative_and_absolute() {
        let dev = open();
        dev.resolution_used(2560, 1600).unwrap();
        dev.move_to3_d(200, 200).unwrap();
        std::thread::sleep(Duration::from_millis(80));
        let before = dev.get_curr_mouse_pos2().unwrap();
        let moved = move_r_with_retry(&dev, before);
        assert!(
            moved.0 > 0 && moved.1 > 0,
            "相对移动无位移（尝试后 {moved:?}，基准 {before:?}）"
        );

        let (tx, ty) = (500, 400);
        dev.move_to3_d(tx, ty).unwrap();
        std::thread::sleep(Duration::from_millis(120));
        let cur = dev.get_curr_mouse_pos2().unwrap();
        assert!(
            (cur.0 - tx).abs() <= 3 && (cur.1 - ty).abs() <= 3,
            "绝对移动落点偏差过大 {cur:?}"
        );
        dev.release_all_mouse().unwrap();
    }

    #[test]
    #[ignore = "requires physical msdk hardware"]
    fn hw_led_toggle_loopback() {
        let dev = open();
        let orig = (
            dev.numlock_led().unwrap(),
            dev.caps_lock_led().unwrap(),
            dev.scroll_lock_led().unwrap(),
        );
        let caps0 = orig.1;
        dev.key_press(Vk(0x14), 1).unwrap();
        std::thread::sleep(Duration::from_millis(80));
        let caps1 = dev.caps_lock_led().unwrap();
        assert_ne!(caps0, caps1, "按 CapsLock 后 LED 位应翻转（初值 {caps0}）");
        dev.key_press(Vk(0x14), 1).unwrap();
        std::thread::sleep(Duration::from_millis(80));
        let caps2 = dev.caps_lock_led().unwrap();
        assert_eq!(caps0, caps2, "再按一次应还原（现 {caps2}，期望 {caps0}）");
        println!("led toggle ok: caps {caps0}->{caps1}->{caps2}");
    }

    #[test]
    #[ignore = "requires physical msdk hardware"]
    fn hw_abs_cfg_roundtrip() {
        let dev = open();
        dev.resolution_used(2560, 1600).unwrap();
        dev.set_abs_cfg(true).unwrap();
        assert!(dev.get_abs_cfg().unwrap());
        dev.move_to3_d(600, 450).unwrap();
        std::thread::sleep(Duration::from_millis(80));
        let cur = dev.get_curr_mouse_pos2().unwrap();
        assert!(
            (cur.0 - 600).abs() <= 3 && (cur.1 - 450).abs() <= 3,
            "开绝对模式后落点 {cur:?}"
        );
        dev.set_abs_cfg(false).unwrap();
        assert!(!dev.get_abs_cfg().unwrap());
        dev.move_to3_d(600, 450).unwrap();
        std::thread::sleep(Duration::from_millis(80));
        let cur = dev.get_curr_mouse_pos2().unwrap();
        assert!(
            (cur.0 - 600).abs() <= 3 && (cur.1 - 450).abs() <= 3,
            "关绝对模式后仍可绝对落点 {cur:?}"
        );
        println!("abs cfg ok");
    }

    #[test]
    #[ignore = "requires physical msdk hardware"]
    fn hw_lifecycle_stress() {
        for _ in 0..20 {
            let dev = open();
            assert!(dev.serial().is_ok());
            drop(dev);
        }
        println!("20 次生命周期循环完成");
    }
}
