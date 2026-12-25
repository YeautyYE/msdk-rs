//! # 沙盒（mock 固件）全功能回归 —— 无需真机盒子
//!
//! 运行：`cargo test --features mock --test mock_hw`（或 `cargo test --all-features`）。
//!
//! 覆盖：
//! - 打开时序（信息块/鉴权/设备表）与身份、能力标志（与真机一致）；
//! - 键盘/鼠标/绝对移动/LED/绝对配置的**行为**与**黄金帧逐字节断言**（黄金帧来自真机抓包）；
//! - 生命周期（20 次开/关）、并发（多线程按键）、0xCC 忙故障注入、错误路径。
//!
//! mock 后端是**全局单例固件**：测试之间会 reset/串帧，故所有测试用 `TEST_LOCK`
//! 串行化（`--test-threads=1` 时无影响；默认并行下同样稳定）。

#![cfg(feature = "mock")]

use std::sync::Mutex;
use std::thread;
use std::time::Duration;

use msdk_rs::keys::{Key, Vk};
use msdk_rs::mock;
use msdk_rs::{OpenMode, OpenOptions, VidPidField};

#[cfg(test)]
mod tests {
    use super::*;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    fn setup() -> msdk_rs::Device {
        mock::set_enabled(true);
        mock::reset();
        msdk_rs::open(OpenOptions {
            mode: OpenMode::Scan,
            ..OpenOptions::default()
        })
        .expect("mock 打开失败")
    }

    #[test]
    fn mock_open_identity_and_flags() {
        let _g = TEST_LOCK.lock().unwrap();
        let dev = setup();
        assert_eq!(dev.serial().unwrap(), "A286791");
        assert_eq!(dev.get_vid_pid(VidPidField::MasterVid).unwrap(), 0xC103);
        assert_eq!(dev.get_vid_pid(VidPidField::MasterPid).unwrap(), 0x0103);
        assert_eq!(dev.get_vid_pid(VidPidField::SlaveVid).unwrap(), 0xC203);
        assert_eq!(dev.get_vid_pid(VidPidField::SlavePid).unwrap(), 0x0203);
        assert!(
            dev.chk_support_prod_str_mdy().unwrap(),
            "mock prodstr 标志应=可改(与真机一致)"
        );
        assert!(
            !dev.chk_support_enc().unwrap(),
            "mock enc 标志应=不支持(与真机一致)"
        );
        assert!(
            dev.chk_support_mdy().unwrap(),
            "mock mdy=可改(与真机一致：本机 C103 盒 34B 表，2026-10-02 帧级抓包定案)"
        );
    }

    #[test]
    fn mock_open_sequence_golden_frames() {
        let _g = TEST_LOCK.lock().unwrap();
        let dev = setup();
        let frames: Vec<[u8; 65]> = {
            let f = mock::firmware();
            f.lock().unwrap().frames.clone()
        };
        let _ = dev;
        assert_eq!(&frames[0][0..6], &[0, 0xFF, 0, 0, 0x01, 0x55]);
        assert_eq!(frames[1][0], 0);
        assert_eq!(frames[1][1], 0xFF);
        assert_eq!(frames[1][4], 0x0A);
        assert_eq!(&frames[2][0..8], &[0, 0xFF, 0, 0, 0x02, 0x08, 0x09, 0]);
    }

    #[test]
    fn mock_keyboard_roundtrip_and_state() {
        let _g = TEST_LOCK.lock().unwrap();
        let dev = setup();
        let k = Vk::from(Key::F5);
        dev.key_down(k).unwrap();
        assert!(dev.key_state(k).unwrap());
        dev.key_up(k).unwrap();
        assert!(!dev.key_state(k).unwrap());
        dev.key_down(Vk::from(Key::Shift)).unwrap();
        dev.key_down(Vk::from(Key::A)).unwrap();
        dev.release_all_key().unwrap();
        assert!(!dev.key_state(Vk::from(Key::A)).unwrap());
        let before = frame_count();
        dev.key_up(Vk::from(Key::B)).unwrap();
        assert_eq!(frame_count(), before);
    }

    #[test]
    fn mock_mouse_relative_absolute_and_system_cursor() {
        let _g = TEST_LOCK.lock().unwrap();
        let dev = setup();
        dev.resolution_used(2560, 1600).unwrap();
        dev.move_to3_d(500, 400).unwrap();
        let cur = mock_fw_cursor();
        assert_eq!(cur, (6402, 8194), "mock 收到绝对帧编码应为 DLL 同款 u16");
        dev.move_r(50, 25).unwrap();
        let cur2 = mock_fw_cursor();
        assert!(
            cur2.0 > cur.0 && cur2.1 > cur.1,
            "相对移动后 mock 光标应推进: {cur:?} -> {cur2:?}"
        );
        dev.release_all_mouse().unwrap();
    }

    #[test]
    fn mock_golden_frames_match_dll_capture() {
        let _g = TEST_LOCK.lock().unwrap();
        let dev = setup();
        let expect_key_down_a = [0, 0, 0, 0, 0x04, 0x83, 0x00, 0x00, 0x04, 0x00];
        let expect_release = [0, 0, 0, 0, 0x01, 0x00, 0, 0];
        let expect_led = [0, 0x01, 0, 0, 0x01, 0xF7, 0, 0];
        let mut seen = [false; 3];

        dev.key_down(Vk::from(Key::A)).unwrap();
        dev.key_up(Vk::from(Key::A)).unwrap();
        assert!(dev.numlock_led().is_ok());

        let f = mock::firmware();
        let f = f.lock().unwrap();
        for fr in f.frames.iter() {
            seen[0] |= fr[..10] == expect_key_down_a[..];
            seen[1] |= fr[..8] == expect_release[..];
            seen[2] |= fr[..8] == expect_led[..];
        }
        drop(f);
        assert!(seen[0], "未捕获键盘黄金帧 {expect_key_down_a:?}");
        assert!(seen[1], "未捕获释放黄金帧 {expect_release:?}");
        assert!(seen[2], "未捕获 LED 黄金帧 {expect_led:?}");
    }

    #[test]
    fn mock_abs_frame_bytes() {
        let _g = TEST_LOCK.lock().unwrap();
        let dev = setup();
        dev.resolution_used(1920, 1080).unwrap();
        {
            let f = mock::firmware();
            f.lock().unwrap().clear_frames();
        }
        dev.move_to3_d(300, 250).unwrap();
        {
            let f = mock::firmware();
            let f = f.lock().unwrap();
            let last = f.frames.last().unwrap();
            assert_eq!(
                &last[0..12],
                &[0, 0, 0, 0, 0x07, 0x06, 0x00, 0x03, 0x14, 0xA4, 0x1D, 0x00]
            );
        }
    }

    #[test]
    fn mock_led_toggle_from_box_key() {
        let _g = TEST_LOCK.lock().unwrap();
        let dev = setup();
        let caps0 = dev.caps_lock_led().unwrap();
        dev.key_press(Vk(0x14), 1).unwrap();
        let caps1 = dev.caps_lock_led().unwrap();
        assert_ne!(caps0, caps1, "mock CapsLock 按下应翻转 LED");
        dev.key_press(Vk(0x14), 1).unwrap();
        assert_eq!(dev.caps_lock_led().unwrap(), caps0);
    }

    #[test]
    fn mock_abs_cfg_roundtrip() {
        let _g = TEST_LOCK.lock().unwrap();
        let dev = setup();
        dev.set_abs_cfg(true).unwrap();
        assert!(dev.get_abs_cfg().unwrap());
        assert!(mock::firmware().lock().unwrap().abs_enabled);
        dev.set_abs_cfg(false).unwrap();
        assert!(!dev.get_abs_cfg().unwrap());
        assert!(!mock::firmware().lock().unwrap().abs_enabled);
    }

    #[test]
    fn mock_busy_cc_injection_is_absorbed() {
        let _g = TEST_LOCK.lock().unwrap();
        let dev = setup();
        {
            let f = mock::firmware();
            f.lock().unwrap().inject_busy(5);
        }
        dev.key_down(Vk::from(Key::A)).unwrap();
        dev.key_up(Vk::from(Key::A)).unwrap();
        {
            let f = mock::firmware();
            f.lock().unwrap().inject_busy(20);
        }
        let err = dev.key_down(Vk::from(Key::B)).unwrap_err();
        assert!(err.to_string().contains("忙"), "应报持续忙,实际 {err}");
    }

    #[test]
    fn mock_lifecycle_stress() {
        let _g = TEST_LOCK.lock().unwrap();
        for _ in 0..20 {
            let dev = setup();
            assert!(dev.serial().is_ok());
            drop(dev);
        }
    }

    fn keyboard_worker(dev: msdk_rs::Device, vk: Vk) {
        for _ in 0..50 {
            dev.key_press(vk, 1).unwrap();
            assert!(dev.key_state(vk).is_ok());
        }
    }

    #[test]
    fn mock_concurrent_keyboard() {
        let _g = TEST_LOCK.lock().unwrap();
        let dev = setup();
        let handles: Vec<_> = (0..8)
            .map(|i| {
                let dev = dev.clone();
                let vk = Vk(0x41 + (i as u8) % 6);
                thread::spawn(move || keyboard_worker(dev, vk))
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }
        assert!(dev.serial().is_ok());
        std::thread::sleep(Duration::from_millis(5));
    }

    #[test]
    fn mock_error_paths() {
        let _g = TEST_LOCK.lock().unwrap();
        let dev = setup();
        assert!(dev.key_down(Vk(0x7C)).is_err());
        assert!(dev.move_to3_d(10, 10).is_err());
        mock::firmware().lock().unwrap().set_mdy_supported(false);
        let e = dev.set_new_vid_pid(0, 0, 0, 0).unwrap_err();
        assert!(e.to_string().contains("-2"), "{e}");
        mock::firmware().lock().unwrap().set_mdy_supported(true);
        let e = dev.chk_pw_stat().unwrap_err();
        assert!(e.to_string().contains("-2"), "{e}");
        let e = dev.set_pw(b"12345678", 3).unwrap_err();
        assert!(e.to_string().contains("-2"), "{e}");
        let fresh = msdk_rs::open(OpenOptions {
            mode: OpenMode::Scan,
            ..OpenOptions::default()
        })
        .unwrap();
        assert!(fresh.get_curr_mouse_pos().is_err());
        assert!(fresh.resolution_used(0, 100).is_err());
        fresh.release_all().unwrap();
    }

    #[test]
    fn mock_reconnect_roundtrip() {
        let _g = TEST_LOCK.lock().unwrap();
        let dev = setup();
        assert_eq!(dev.serial().unwrap(), "A286791");
        dev.resolution_used(1920, 1080).unwrap();
        dev.reconnect().expect("mock 下重连应成功");
        assert_eq!(dev.serial().unwrap(), "A286791", "重连后会话信息应恢复");
        assert_eq!(dev.get_vid_pid(VidPidField::MasterVid).unwrap(), 0xC103);
        dev.move_r(10, 10).unwrap();
        dev.key_press(Vk::from(Key::F5), 1).unwrap();
        assert_eq!(dev.resolution(), (1920, 1080));
    }

    #[test]
    fn mock_hotkey_press_sends_right_modifier_frame() {
        let _g = TEST_LOCK.lock().unwrap();
        let dev = setup();
        let hk = msdk_rs::Hotkey::parse("Ctrl+Shift+A").expect("合法组合");
        {
            let f = mock::firmware();
            f.lock().unwrap().clear_frames();
        }
        dev.press_hotkey(&hk).unwrap();
        {
            let f = mock::firmware();
            let f = f.lock().unwrap();
            let down = f
                .frames
                .iter()
                .find(|fr| fr[4] == 0x04 && fr[6] == 0x03 && fr[8] == 0x04)
                .expect("应存在 Ctrl+Shift+A 的按下帧");
            assert_ne!(down[5] & 0x7F, 0);
            let last = f.frames.last().unwrap();
            assert!(last[4] == 0x01 || last[4] == 0x04, "弹起后应有非按下帧");
        }
        assert!(!dev.key_state(Vk::from(Key::A)).unwrap());
        assert!(!dev.key_state(Vk::from(Key::Ctrl)).unwrap());
        assert!(!dev.key_state(Vk::from(Key::Shift)).unwrap());
    }

    #[test]
    fn mock_calibration_offset_changes_absolute_frame() {
        let _g = TEST_LOCK.lock().unwrap();
        let dev = setup();
        dev.resolution_used(1920, 1080).unwrap();
        {
            let f = mock::firmware();
            f.lock().unwrap().clear_frames();
        }
        dev.move_to3_d(300, 250).unwrap();
        let base = *{
            let f = mock::firmware();
            f.lock().unwrap().frames.last().unwrap()
        };
        dev.set_calibration(10, 0).unwrap();
        assert_eq!(dev.calibration(), (10, 0));
        {
            let f = mock::firmware();
            f.lock().unwrap().clear_frames();
        }
        dev.move_to3_d(300, 250).unwrap();
        let shifted = *{
            let f = mock::firmware();
            f.lock().unwrap().frames.last().unwrap()
        };
        assert_ne!(&base[0..12], &shifted[0..12], "带校准的绝对帧应不同");
        let bx = u16::from_le_bytes([base[7], base[8]]);
        let sx = u16::from_le_bytes([shifted[7], shifted[8]]);
        assert!(sx > bx, "校准+10 应使编码 x 增大: {bx} -> {sx}");
        dev.clear_calibration().unwrap();
        assert_eq!(dev.calibration(), (0, 0));
        {
            let f = mock::firmware();
            f.lock().unwrap().clear_frames();
        }
        dev.move_to3_d(300, 250).unwrap();
        let back = *{
            let f = mock::firmware();
            f.lock().unwrap().frames.last().unwrap()
        };
        assert_eq!(&base[0..12], &back[0..12], "清除校准后帧应回到基线");
    }

    #[test]
    fn mock_diagnostics_and_io_stats() {
        let _g = TEST_LOCK.lock().unwrap();
        let dev = setup();
        dev.key_press(Vk::from(Key::A), 3).unwrap();
        let diag = dev.diagnostics();
        assert_eq!(diag.serial, "A286791");
        assert_eq!(diag.master_vid, 0xC103);
        assert_eq!(diag.master_pid, 0x0103);
        assert_eq!(diag.slave_vid, Some(0xC203));
        assert!(diag.stats.commands_ok > 0, "应有成功命令计数");
        assert!(
            diag.last_error.is_none(),
            "无失败时 last_error 应为 None,实际 {:?}",
            diag.last_error
        );
        assert_eq!(dev.io_stats(), diag.stats);
    }

    fn frame_count() -> usize {
        mock::firmware().lock().unwrap().frames.len()
    }

    fn mock_fw_cursor() -> (u32, u32) {
        mock::firmware().lock().unwrap().cursor
    }

    #[test]
    fn mock_identity_aggregate_matches_capture() {
        let _g = TEST_LOCK.lock().unwrap();
        let dev = setup();
        let id = dev.identity().expect("identity 应成功");
        assert_eq!((id.master_vid, id.master_pid), (0xC103, 0x0103));
        assert_eq!((id.slave_vid, id.slave_pid), (0xC203, 0x0203));
        assert_eq!(id.serial, "A286791");
        assert!(id.is_dual_head, "mock 为双头表");
        assert!(
            id.is_modifiable,
            "C103 形态：表应答 34B → 可修改（2026-10-02 帧级抓包定案，与真机一致）"
        );
        assert!(id.can_change_name, "S 位=true（与真机一致）");
        assert!(!id.supports_enc, "E 位=false（与真机一致）");
        assert_eq!(id.production_date_raw, [0x13, 0x28, 0x17, 0x00]);
        assert!(id.model.unwrap().contains("V6.4"));
        assert_eq!(id.product_name.as_deref(), Some("键鼠V6.4 USB输入设备"));
        assert_eq!(dev.production_date_raw().unwrap(), [0x13, 0x28, 0x17, 0x00]);
        assert!(dev.is_dual_head().unwrap());
    }

    #[test]
    fn mock_set_prod_str_writes_name_and_frames() {
        let _g = TEST_LOCK.lock().unwrap();
        let dev = setup();
        {
            let f = mock::firmware();
            f.lock().unwrap().clear_frames();
        }
        dev.set_prod_str(0, b"MPD0301")
            .expect("主控改名应成功（mock S=true）");
        let (frames, name_m, name_s) = {
            let f = mock::firmware();
            let g = f.lock().unwrap();
            (
                g.frames.clone(),
                g.prod_name_m.clone(),
                g.prod_name_s.clone(),
            )
        };
        assert_eq!(name_m, "MPD0301");
        assert_eq!(name_s, "USB Composite device", "被控名未动");
        let name_frame = frames
            .iter()
            .find(|fr| fr[1] == 0xFF && fr[4] == 35 && fr[5] == 0x03)
            .expect("应发出 35B 名称帧");
        let n = 2 * 7u8 + 2;
        assert_eq!(&name_frame[5..9], &[0x03, n, n, 0x03]);
        assert_eq!(&name_frame[9..23], b"M\x00P\x00D\x000\x003\x000\x001\x00");
        let token_frame = frames
            .iter()
            .find(|fr| fr[1] == 0xFF && fr[4] == 40)
            .expect("应发出 40B 令牌帧");
        assert_eq!(
            &token_frame[5..17],
            b"/x59/x98/xA3",
            "令牌＝DLL 0x17020 区域 ASCII 原文"
        );
        dev.set_prod_str(1, b"SPD0209").expect("被控改名应成功");
        let (frames2, name_s2) = {
            let f = mock::firmware();
            let g = f.lock().unwrap();
            (g.frames.clone(), g.prod_name_s.clone())
        };
        assert_eq!(name_s2, "SPD0209");
        assert!(
            frames2
                .iter()
                .any(|fr| fr[1] == 0xFF && fr[4] == 36 && fr[5] == 0x04),
            "被控名称帧 hdr=0x04"
        );
        assert!(
            frames2.iter().any(|fr| fr[1] == 0xFF && fr[4] == 52),
            "被控令牌帧 52B"
        );
    }

    #[test]
    fn mock_set_prod_str_validation_errors() {
        let _g = TEST_LOCK.lock().unwrap();
        let dev = setup();
        let e = dev.set_prod_str(0, &[0x1F, 0x1F]).unwrap_err();
        assert!(
            matches!(&e, msdk_rs::MsdkError::Api { code: -2, .. }),
            "{e:?}"
        );
        let e2 = dev.set_prod_str(0, &[b'A'; 17]).unwrap_err();
        assert!(
            matches!(&e2, msdk_rs::MsdkError::Api { code: -2, .. }),
            "{e2:?}"
        );
        let e3 = dev.set_prod_str(2, b"X").unwrap_err();
        assert!(
            matches!(&e3, msdk_rs::MsdkError::Api { code: -1, .. }),
            "{e3:?}"
        );
        dev.set_prod_str(0, &[b'A'; 16])
            .expect("16 字符是 DLL 上限，应成功");
    }

    #[test]
    fn mock_apply_real_device_gate_and_class_rules() {
        let _g = TEST_LOCK.lock().unwrap();
        let dev = setup();
        mock::firmware().lock().unwrap().set_mdy_supported(false);
        let c103 = msdk_rs::realdev::identify(0xC103, 0x0103).unwrap();
        let e = dev.apply_real_device(c103).unwrap_err();
        assert!(
            matches!(&e, msdk_rs::MsdkError::Api { code: -2, .. }),
            "{e:?}"
        );

        {
            mock::firmware().lock().unwrap().set_mdy_supported(true);
        }
        let c104 = msdk_rs::realdev::identify(0xC104, 0x0104).unwrap();
        let e2 = dev.apply_real_device(c104).unwrap_err();
        let m2 = e2.to_string();
        assert!(m2.contains("C104") && m2.contains("C103"), "{m2}");
        assert!(m2.contains("VID的尾数必须是0 3 6 9 C F"), "{m2}");

        let applied = dev.apply_real_device(c103).expect("同类条目应写入成功");
        assert_eq!((applied.master_vid, applied.master_pid), (0xC103, 0x0103));
        assert_eq!((applied.slave_vid, applied.slave_pid), (0xC203, 0x0203));
        assert_eq!(applied.expected_master_name, "MPD0103");
        assert_eq!(applied.expected_slave_name.as_deref(), Some("SPD0203"));
        assert!(!applied.via_reset);
    }

    #[test]
    fn mock_reset_vid_pid_writes_factory_defaults() {
        let _g = TEST_LOCK.lock().unwrap();
        let dev = setup();
        {
            mock::firmware().lock().unwrap().set_mdy_supported(true);
        }
        dev.reset_vid_pid().expect("mdy 盒子恢复出厂应成功");
        {
            let f = mock::firmware();
            let g = f.lock().unwrap();
            let w21 = g
                .frames
                .iter()
                .find(|fr| fr[1] == 0xFF && fr[4] == 33 && fr[6] == 0x16 && fr[7] == 0xC2)
                .expect("应有 0x21 主控写帧（C216 出厂值）");
            assert_eq!(&w21[5..11], &[0x01, 0x16, 0xC2, 0x02, 0x01, 0x01]);
            let w22 = g
                .frames
                .iter()
                .find(|fr| fr[1] == 0xFF && fr[4] == 34 && fr[6] == 0x16 && fr[7] == 0xC2)
                .expect("应有 0x22 被控写帧（C216/0209 出厂值）");
            assert_eq!(&w22[5..11], &[0x01, 0x16, 0xC2, 0x09, 0x02, 0x01]);
            drop(g);
            assert_eq!(
                mock::firmware().lock().unwrap().vid_pid().0,
                0xC216,
                "mock 主 VID 表形态应为 C216"
            );
        }
        let dev2 = msdk_rs::open(OpenOptions {
            mode: OpenMode::Scan,
            ..OpenOptions::default()
        })
        .expect("reset 后应重开（mock 模拟路径固定）");
        let id = dev2.identity().expect("reset 后 identity 应可读");
        assert_eq!(
            (id.master_vid, id.master_pid, id.slave_vid, id.slave_pid),
            (0xC216, 0x0102, 0xC216, 0x0209),
            "identity 应修正 C216 有损读回为出厂值"
        );
        dev2.release_all().unwrap();
        let factory = msdk_rs::realdev::identify(0xC216, 0x0102).unwrap();
        assert!(factory.via_reset);
        let applied = dev
            .apply_real_device(factory)
            .expect("via_reset 条目应走恢复出厂");
        assert!(applied.via_reset);
        assert_eq!((applied.master_vid, applied.master_pid), (0xC216, 0x0102));
        assert_eq!((applied.slave_vid, applied.slave_pid), (0xC216, 0x0209));
        assert_eq!(applied.expected_master_name, "MPD0102");
        assert_eq!(applied.expected_slave_name.as_deref(), Some("SPD0209"));
    }

    #[test]
    fn mock_reboot_device_degrades_to_reconnect() {
        let _g = TEST_LOCK.lock().unwrap();
        let dev = setup();
        dev.reboot_device(Duration::from_secs(10))
            .expect("mock 下 reboot_device 应退化为重连并成功");
        assert_eq!(dev.serial().unwrap(), "A286791", "重启后会话应恢复");
    }

    #[test]
    fn mock_save_load_identity_ini() {
        let _g = TEST_LOCK.lock().unwrap();
        let dev = setup();
        let p = std::env::temp_dir().join("msdk_rs_mock_identity.ini");
        dev.save_identity_ini(&p).expect("保存 配置.ini 应成功");
        let got = msdk_rs::Device::load_identity_ini(&p).expect("读回应成功");
        std::fs::remove_file(&p).expect("清理临时文件");
        assert_eq!((got.master_vid, got.master_pid), (0xC103, 0x0103));
        assert_eq!((got.slave_vid, got.slave_pid), (0xC203, 0x0203));
        assert_eq!(got.master_name, "键鼠V6.4 USB输入设备");
        assert_eq!(got.slave_name, "USB Composite device");
        assert_eq!((got.serial_bump, got.pid_bump), (0, 0));
    }

    #[test]
    fn mock_list_unknown_boxes_excludes_known() {
        let _g = TEST_LOCK.lock().unwrap();
        let unknown = msdk_rs::discovery::list_unknown_boxes();
        assert!(
            unknown.is_empty(),
            "C103/0103 已识别，不应出现在未识别列表: {unknown:?}"
        );
    }

    #[test]
    fn mock_open_vidpid_mode_uses_mode_filter() {
        let _g = TEST_LOCK.lock().unwrap();
        mock::set_enabled(true);
        mock::reset();
        let dev = msdk_rs::open(msdk_rs::OpenOptions {
            mode: msdk_rs::OpenMode::VidPid {
                vid: 0xC103,
                pid: 0x0103,
            },
            vid: Some(0xDEAD),
            pid: Some(0xBEEF),
            ..msdk_rs::OpenOptions::default()
        })
        .expect("VidPid 模式打开 mock 盒子应成功");
        assert_eq!(dev.serial().unwrap(), "A286791");
        assert_eq!(
            dev.get_vid_pid(msdk_rs::VidPidField::MasterVid).unwrap(),
            0xC103
        );
    }
}
