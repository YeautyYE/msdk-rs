//! # 历史与新增 Bug 的属性测试（Property-Based Tests）
//!
//! 将 14 类历史真值约束与本轮重构修复的 Bug 全部转化为 `proptest!` 不变量契约。
//!
//! 运行：`cargo test --test bug_properties --features mock`。

#![cfg(feature = "mock")]

use std::sync::{Arc, Mutex};

use msdk_rs::hid::{HidError, FEATURE_REPORT_LEN};
use msdk_rs::keys::MouseButton;
use msdk_rs::mock::{self, MockTransport};
use msdk_rs::protocol::{
    self, build_abs_cfg_frames, build_vid_pid_frames, cfg, correct_factory_readback,
    is_mdy_supported, led_mask, KeyboardReport, ProtocolError,
};
use msdk_rs::{
    abs_coord_to_hid, is_device_gone_code, realdev, segment_move_delta, validate_vid_pid_args,
    Device, HidTransport, KeyboardState, MsdkError, OpenMode, OpenOptions,
};
use proptest::prelude::*;

const TAIL_22: [u8; 18] = [
    0x1C, 0, 0, 0, 0, 0, 0, 0, 0xFE, 0xFE, 0xFE, 0xFE, 0xFE, 0xFE, 0xFE, 0xFE, 0x00, 0xF0,
];

static GLOBAL_MOCK_LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug)]
struct EmptyTableTransport;

fn fill_auth_resp(frame: &[u8; FEATURE_REPORT_LEN], resp: &mut [u8; FEATURE_REPORT_LEN]) {
    let bl = frame[6] ^ frame[7];
    resp[4] = 0x13;
    for (i, (&o, &m)) in [b'B', b'C', 0, b'S', b'A']
        .iter()
        .zip(mock::AUTH_MASK.iter())
        .enumerate()
    {
        resp[5 + i] = o ^ m ^ bl;
    }
}

impl HidTransport for EmptyTableTransport {
    fn transact(
        &self,
        frame: &[u8; FEATURE_REPORT_LEN],
    ) -> Result<[u8; FEATURE_REPORT_LEN], HidError> {
        let mut resp = [0u8; FEATURE_REPORT_LEN];
        if frame[1] != 0xFF {
            resp[4] = 0x02;
            resp[6] = 0x01;
            return Ok(resp);
        }
        resp[1] = 0xFF;
        match frame[4] {
            0x01 if frame[5] == 0x55 => {
                resp[4] = 0x1C;
                resp[21..28].copy_from_slice(b"EMPTY01");
            }
            0x0A => fill_auth_resp(frame, &mut resp),
            0x02 => {
                resp[4] = 0x22;
                resp[5..39].fill(0xFF);
            }
            _ => {
                resp[4] = 0x02;
                resp[6] = 0x01;
            }
        }
        Ok(resp)
    }
}

fn biased_u16() -> impl Strategy<Value = u16> {
    prop_oneof![
        4 => any::<u16>(),
        2 => prop_oneof![
            Just(0x0000u16),
            Just(0x0001u16),
            Just(0x0102u16),
            Just(0x0103u16),
            Just(0x0116u16),
            Just(0x0203u16),
            Just(0x0209u16),
            Just(0x0216u16),
            Just(0x0301u16),
            Just(0x0316u16),
            Just(0xC103u16),
            Just(0xC104u16),
            Just(0xC203u16),
            Just(0xC216u16),
            Just(0xC217u16),
            Just(0xFFFEu16),
            Just(0xFFFFu16),
        ],
    ]
}

fn biased_i32_extreme() -> impl Strategy<Value = i32> {
    prop_oneof![
        4 => any::<i32>(),
        3 => prop_oneof![
            Just(i32::MIN),
            Just(i32::MIN + 1),
            Just(-65536),
            Just(-32768),
            Just(-32767),
            Just(-127),
            Just(-126),
            Just(-1),
            Just(0),
            Just(1),
            Just(126),
            Just(127),
            Just(32767),
            Just(32768),
            Just(65535),
            Just(65536),
            Just(i32::MAX - 1),
            Just(i32::MAX),
        ],
    ]
}

fn biased_vid_pid_arg() -> impl Strategy<Value = i32> {
    prop_oneof![
        3 => any::<i32>(),
        4 => prop_oneof![
            Just(i32::MIN),
            Just(-2),
            Just(-1),
            Just(0),
            Just(1),
            Just(0x0103),
            Just(0xC103),
            Just(0xC203),
            Just(0xC215),
            Just(0xC216),
            Just(0xC217),
            Just(0xC218),
            Just(0xFFFE),
            Just(0xFFFF),
            Just(0x10000),
            Just(i32::MAX),
        ],
        2 => 0..=0x1_0002i32,
    ]
}

fn biased_usage() -> impl Strategy<Value = u8> {
    prop_oneof![
        2 => Just(0u8),
        3 => 0xE0u8..=0xE7u8,
        3 => 0xE8u8..=0xFFu8,
        4 => 0x01u8..=0xDFu8,
    ]
}

fn frame_bytes() -> impl Strategy<Value = [u8; 65]> {
    prop::collection::vec(any::<u8>(), 65).prop_map(|v| {
        let mut arr = [0u8; 65];
        arr.copy_from_slice(&v);
        arr
    })
}

fn collect_rel_deltas(frames: &[[u8; 65]]) -> Vec<(i8, i8)> {
    frames
        .iter()
        .filter(|fr| fr[1] == 0x00 && fr[4] == 0x05 && fr[5] == 0x04)
        .map(|fr| (fr[7] as i8, fr[8] as i8))
        .collect()
}

fn assert_rel_deltas_conserved(deltas: &[(i8, i8)], expected_x: i32, expected_y: i32) {
    assert!(deltas.len() <= 261, "步数超出上界 261: {}", deltas.len());
    for &(sx, sy) in deltas {
        assert!(
            sx.unsigned_abs() <= 126 && sy.unsigned_abs() <= 126,
            "单段位移超限: ({sx}, {sy})"
        );
        assert!(sx != 0 || sy != 0, "不应产生零位移段");
    }
    let sum_x: i32 = deltas.iter().map(|&(sx, _)| i32::from(sx)).sum();
    let sum_y: i32 = deltas.iter().map(|&(_, sy)| i32::from(sy)).sum();
    assert_eq!((sum_x, sum_y), (expected_x, expected_y));
}

fn expected_vid_pid_code(mv: i32, mp: i32, sv: i32, sp: i32) -> Option<i32> {
    if mv != 0 && (!(0..0xFFFF).contains(&mv) || mv == 0xC216 || mv == 0xC217) {
        return Some(-2);
    }
    if mp != 0 && !(0..0xFFFF).contains(&mp) {
        return Some(-11);
    }
    if sv != 0 && (!(0..0xFFFF).contains(&sv) || sv == 0xC216 || sv == 0xC217) {
        return Some(-20);
    }
    if sp != 0 && !(0..0xFFFF).contains(&sp) {
        return Some(-21);
    }
    None
}

fn is_key_release_frame(fr: &[u8; 65]) -> bool {
    fr[0..8] == [0, 0, 0, 0, 0x01, 0x00, 0, 0]
}

fn is_mouse_release_frame(fr: &[u8; 65]) -> bool {
    fr[0..10] == [0, 0, 0, 0, 0x05, 0x04, 0, 0, 0, 0]
}

fn assert_f21_layout(pre: &[u8; 65], mv: u16, mp: u16, f21: &[u8; 65]) {
    assert_eq!(&f21[0..5], &[0, 0xFF, 0, 0, 33]);
    assert_eq!(f21[5], 0x01);
    assert_eq!(&f21[6..8], &mv.to_le_bytes());
    assert_eq!(&f21[8..10], &mp.to_le_bytes());
    assert_eq!(&f21[10..21], &pre[10..21]);
    assert_eq!(&f21[21..37], &pre[21..37]);
    assert_eq!(f21[37], 0x00, "p21[32] 必须为 0x00");
    assert!(f21[38..].iter().all(|&b| b == 0));
}

fn assert_f22_layout(pre: &[u8; 65], sv: u16, sp: u16, f22: &[u8; 65]) {
    assert_eq!(&f22[0..5], &[0, 0xFF, 0, 0, 34]);
    assert_eq!(f22[5], 0x01);
    assert_eq!(&f22[6..8], &sv.to_le_bytes());
    assert_eq!(&f22[8..10], &sp.to_le_bytes());
    assert_eq!(&f22[10..21], &pre[26..37]);
    assert_eq!(&f22[21..39], &TAIL_22);
    assert!(f22[39..].iter().all(|&b| b == 0));
}

fn assert_vid_pid_frame_pair(
    pre: &[u8; 65],
    ids: (u16, u16, u16, u16),
    f21: &[u8; 65],
    f22: &[u8; 65],
) {
    assert_f21_layout(pre, ids.0, ids.1, f21);
    assert_f22_layout(pre, ids.2, ids.3, f22);
}

fn assert_kb_model_eq(st: &KeyboardState, modifier: u8, model_keys: &[u8]) {
    assert_eq!(st.modifier(), modifier);
    assert_eq!(st.len(), model_keys.len());
    assert!(st.len() <= 6);
    assert_eq!(st.is_empty(), modifier == 0 && model_keys.is_empty());
    let usages = st.usages();
    assert_eq!(&usages[..model_keys.len()], model_keys);
    assert!(usages[model_keys.len()..].iter().all(|&u| u == 0));
    assert!(!st.contains(0));
    for u in 0xE8u8..=0xFFu8 {
        assert!(!st.contains(u));
    }
    for (i, &u) in usages[..st.len()].iter().enumerate() {
        assert!(u != 0 && u < 0xE0);
        assert!(!usages[i + 1..st.len()].contains(&u));
    }
}

fn step_kb_model(modifier: &mut u8, keys: &mut Vec<u8>, is_add: bool, usage: u8) {
    if (0xE0..=0xE7).contains(&usage) {
        let bit = 1u8 << (usage - 0xE0);
        if is_add {
            *modifier |= bit;
        } else {
            *modifier &= !bit;
        }
        return;
    }
    if usage == 0 || usage >= 0xE0 {
        return;
    }
    if is_add {
        if keys.len() < 6 && !keys.contains(&usage) {
            keys.push(usage);
        }
    } else if let Some(idx) = keys.iter().position(|&k| k == usage) {
        keys.remove(idx);
    }
}

fn check_abs_coord_invariants(xs: (i32, i32), ys: (i32, i32), w: i32, h: i32, h2: i32) {
    let (x1, x2) = xs;
    let (y1, y2) = ys;
    if w <= 0 || h <= 0 {
        assert_eq!(abs_coord_to_hid(x1, y1, w, h), None);
        return;
    }
    let (ux1, uy1) = abs_coord_to_hid(x1, y1, w, h).expect("正宽高必须返回 Some");
    let (ux2, uy2) = abs_coord_to_hid(x2, y2, w, h).expect("正宽高必须返回 Some");
    assert!(ux1 <= 0x7FFF && uy1 <= 0x7FFF && ux2 <= 0x7FFF && uy2 <= 0x7FFF);

    let q = 0x7FFF / w;
    let bias = ((q + (q % 4)) >> 2).min(0x7FFF) as u16;
    assert_eq!(abs_coord_to_hid(0, 0, w, h), Some((bias, bias)));
    if h2 > 0 {
        let (_, uy_alt) = abs_coord_to_hid(0, 0, w, h2).expect("正宽高必须返回 Some");
        assert_eq!(uy_alt, bias, "Y 轴偏置必须仅由宽度 w 推导");
    }
    if x1 <= x2 {
        assert!(
            ux1 <= ux2,
            "X 轴应单调非减: ({x1},{x2})@{w} -> ({ux1},{ux2})"
        );
    }
    if y1 <= y2 {
        assert!(
            uy1 <= uy2,
            "Y 轴应单调非减: ({y1},{y2})@{h} -> ({uy1},{uy2})"
        );
    }
    assert_eq!(
        abs_coord_to_hid(x1.min(0), y1.min(0), w, h),
        Some((bias, bias))
    );
    let max_pair = abs_coord_to_hid(w, h, w, h).expect("边界有效");
    assert_eq!(abs_coord_to_hid(x1.max(w), y1.max(h), w, h), Some(max_pair));
}

fn press_initial_inputs(dev: &Device, raw_keys: &[u8], btns: u8) -> (Vec<u8>, Vec<MouseButton>) {
    let mut held_keys = Vec::new();
    for &u in raw_keys {
        dev.key_down_hid(u).expect("按下按键");
        if (0x01..=0xE7).contains(&u) && !held_keys.contains(&u) {
            held_keys.push(u);
        }
    }
    let mut held_btns = Vec::new();
    for (bit, btn) in [
        (0x01u8, MouseButton::Left),
        (0x02u8, MouseButton::Right),
        (0x04u8, MouseButton::Middle),
    ] {
        if btns & bit == 0 {
            continue;
        }
        match btn {
            MouseButton::Left => dev.left_down().expect("左键按下"),
            MouseButton::Right => dev.right_down().expect("右键按下"),
            MouseButton::Middle => dev.middle_down().expect("中键按下"),
        }
        held_btns.push(btn);
    }
    (held_keys, held_btns)
}

fn check_clone_drop_order(n: usize, seed: u64, raw_keys: &[u8], btns: u8) {
    let t = MockTransport::new();
    let fw = Arc::clone(t.firmware());
    let dev = Device::from_transport(Arc::new(t), OpenOptions::default()).expect("构造设备");
    let (held_keys, held_btns) = press_initial_inputs(&dev, raw_keys, btns);
    let (has_key, has_mouse) = (!held_keys.is_empty(), !held_btns.is_empty());
    fw.lock().expect("firmware mutex").clear_frames();

    let mut slots: Vec<Option<Device>> = (0..n - 1).map(|_| Some(dev.clone())).collect();
    slots.push(Some(dev));
    let mut order: Vec<usize> = (0..n).collect();
    let mut state = seed.max(1);
    for i in (1..n).rev() {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        order.swap(i, (state as usize) % (i + 1));
    }
    for &idx in &order[..n - 1] {
        drop(slots[idx].take());
        let frames = &fw.lock().expect("firmware mutex").frames;
        assert!(
            !frames.iter().any(is_key_release_frame) && !frames.iter().any(is_mouse_release_frame),
            "仍有活引用时提前发送了释放帧"
        );
        let alive = slots[order[n - 1]].as_ref().expect("最后一份仍存活");
        assert!(held_keys
            .iter()
            .all(|&u| alive.key_state_hid(u).expect("查询按键状态")));
        assert!(held_btns
            .iter()
            .all(|&b| alive.mouse_key_state(b).expect("查询鼠标状态")));
    }
    drop(slots[order[n - 1]].take());
    let g = fw.lock().expect("firmware mutex");
    let key_rel = g
        .frames
        .iter()
        .filter(|fr| is_key_release_frame(fr))
        .count();
    let mouse_rel = g
        .frames
        .iter()
        .filter(|fr| is_mouse_release_frame(fr))
        .count();
    assert_eq!(
        (key_rel, mouse_rel),
        (usize::from(has_key), usize::from(has_mouse))
    );
    assert_eq!(
        g.frames.len(),
        usize::from(has_key) + usize::from(has_mouse)
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(512))]

        #[test]
        fn prop_mdy_gate_34b_only(
            mut resp in frame_bytes(),
            b1 in prop_oneof![any::<u8>(), Just(0xFFu8), Just(0x00u8), Just(0x01u8)],
            b4 in prop_oneof![any::<u8>(), Just(0x20u8), Just(0x21u8), Just(0x22u8), Just(0x24u8)],
            alt2 in any::<u8>(),
            alt6 in any::<u8>(),
        ) {
            resp[1] = b1;
            resp[4] = b4;
            let expected = b1 == 0xFF && b4 == 0x22;
            prop_assert_eq!(is_mdy_supported(&resp), expected);
            resp[2] = alt2;
            resp[6] = alt6;
            prop_assert_eq!(is_mdy_supported(&resp), expected);
        }

        #[test]
        fn prop_vid_pid_frame_layout_and_independent_low_bytes(
            mut pre in frame_bytes(),
            b1 in prop_oneof![Just(0xFFu8), any::<u8>()],
            b4 in prop_oneof![Just(0x22u8), Just(0x20u8), any::<u8>()],
            mv in biased_u16(),
            mp in biased_u16(),
            sv in biased_u16(),
            sp in biased_u16(),
        ) {
            pre[1] = b1;
            pre[4] = b4;
            let res = build_vid_pid_frames(&pre, mv, mp, sv, sp);
            if !(b1 == 0xFF && b4 == 0x22) {
                prop_assert_eq!(res, Err(ProtocolError::InvalidDeviceTable));
            } else {
                let (f21, f22) = res.expect("34B 表必须成功构帧");
                assert_vid_pid_frame_pair(&pre, (mv, mp, sv, sp), &f21, &f22);
                let (alt21, alt22) =
                    build_vid_pid_frames(&pre, mv ^ 0x00FF, mp, sv ^ 0x00FF, sp).expect("构帧成功");
                prop_assert_eq!(&alt21[8..10], &f21[8..10]);
                prop_assert_eq!(&alt22[8..10], &f22[8..10]);
                prop_assert_ne!(alt21[6], f21[6]);
                prop_assert_ne!(alt22[6], f22[6]);
            }
        }

        #[test]
        fn prop_factory_c216_readback_correction(vid in biased_u16(), pid in biased_u16()) {
            let got = correct_factory_readback(vid, pid);
            let expected = match (vid, pid) {
                (0xC216, 0x0116) => 0x0102,
                (0xC216, 0x0216) => 0x0209,
                (0xC216, 0x0316) => 0x0301,
                _ => pid,
            };
            prop_assert_eq!(got, expected);
            prop_assert_eq!(correct_factory_readback(vid, got), got);
        }

        #[test]
        fn prop_abs_cfg_polarity_and_inverted_slave_flag(
            mv in biased_u16(),
            mp in biased_u16(),
            sv in biased_u16(),
            sp in biased_u16(),
            on in any::<bool>(),
        ) {
            let (f21, f22) = build_abs_cfg_frames(mv, mp, sv, sp, on);
            let (fm, fs) = if on { (0xFFu8, 0x01u8) } else { (0x01u8, 0xFFu8) };
            prop_assert_eq!(&f21[0..5], &[0, 0xFF, 0, 0, 33]);
            prop_assert_eq!(&f22[0..5], &[0, 0xFF, 0, 0, 34]);
            prop_assert_eq!((f21[5], f21[10], f21[21], f21[26], f21[37]), (0x01, fm, 0x01, fs, 0x78));
            prop_assert_eq!(&f21[6..8], &mv.to_le_bytes());
            prop_assert_eq!(&f21[8..10], &mp.to_le_bytes());
            prop_assert_eq!(&f21[22..24], &sv.to_le_bytes());
            prop_assert_eq!(&f21[24..26], &sp.to_le_bytes());
            prop_assert_eq!((f22[5], f22[10], f22[37], f22[38]), (0x01, fm, 0x78, 0xF3));
            prop_assert_eq!(&f22[6..8], &sv.to_le_bytes());
            prop_assert_eq!(&f22[8..10], &sp.to_le_bytes());
            prop_assert!(f22[21..37].iter().all(|&b| b == 0));
            prop_assert!(f21[38..].iter().all(|&b| b == 0) && f22[39..].iter().all(|&b| b == 0));
        }

        #[test]
        fn prop_abs_coord_bias_derived_from_width_both_axes(
            x1 in biased_i32_extreme(),
            x2 in biased_i32_extreme(),
            y1 in biased_i32_extreme(),
            y2 in biased_i32_extreme(),
            w in biased_i32_extreme(),
            h in biased_i32_extreme(),
            h2 in 1i32..=16384i32,
        ) {
            check_abs_coord_invariants((x1, x2), (y1, y2), w, h, h2);
        }

        #[test]
        fn prop_led_mask_at_byte_5_not_7(
            base in frame_bytes(),
            mut perturbed in frame_bytes(),
            alt7 in any::<u8>(),
        ) {
            let expect = base[5];
            prop_assert_eq!(led_mask(&base), expect);
            let mut only7 = base;
            only7[7] = alt7;
            prop_assert_eq!(led_mask(&only7), expect);
            perturbed[5] = expect;
            prop_assert_eq!(led_mask(&perturbed), expect);
        }

        #[test]
        fn prop_device_gone_error_classification_unified(
            code in prop_oneof![
                3 => any::<u32>(),
                3 => 0u32..=2000u32,
                2 => prop_oneof![
                    Just(2u32), Just(5u32), Just(31u32), Just(433u32), Just(1167u32), Just(1617u32),
                    Just(0u32), Just(87u32), Just(995u32), Just(997u32), Just(1618u32), Just(u32::MAX),
                ],
            ],
        ) {
            let expected = matches!(code, 2 | 5 | 31 | 433 | 1167 | 1617);
            prop_assert_eq!(is_device_gone_code(code), expected);
        }

        #[test]
        fn prop_open_mode_vid_pid_overrides_default_filter(
            opt_vid in biased_u16(),
            opt_pid in biased_u16(),
            mode_vid in biased_u16(),
            mode_pid in biased_u16(),
            cat_idx in 0usize..realdev::KNOWN_REAL_DEVICES.len(),
            use_slave in any::<bool>(),
        ) {
            let opts = OpenOptions {
                mode: OpenMode::VidPid { vid: mode_vid, pid: mode_pid },
                vid: Some(opt_vid),
                pid: Some(opt_pid),
                ..OpenOptions::default()
            };
            let dev = Device::from_transport(Arc::new(EmptyTableTransport), opts).expect("空表打开");
            let id = dev.identity().expect("空表 identity 回退");
            prop_assert_eq!((id.master_vid, id.master_pid), (mode_vid, mode_pid));
            if let Some(entry) = realdev::identify(mode_vid, mode_pid) {
                prop_assert_eq!(id.slave_vid, entry.slave_vid.unwrap_or(0));
                prop_assert_eq!(id.slave_pid, entry.slave_pid.unwrap_or(0));
            }

            if (mode_vid, mode_pid) != (mock::VID, mock::PID) {
                let _g = GLOBAL_MOCK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
                mock::set_enabled(true);
                mock::reset();
                let mismatch_opts = OpenOptions {
                    mode: OpenMode::VidPid { vid: mode_vid, pid: mode_pid },
                    vid: Some(mock::VID),
                    pid: Some(mock::PID),
                    ..OpenOptions::default()
                };
                prop_assert!(matches!(msdk_rs::open(mismatch_opts), Err(MsdkError::Open(_))));
            }
            {
                let _g = GLOBAL_MOCK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
                mock::set_enabled(true);
                mock::reset();
                let auto_dev = msdk_rs::open(OpenOptions::default()).expect("default auto-discovery");
                prop_assert_eq!(auto_dev.get_vid_pid(msdk_rs::VidPidField::MasterVid).expect("master vid"), i32::from(mock::VID));
            }

            let d = &realdev::KNOWN_REAL_DEVICES[cat_idx];
            let pair = if use_slave { d.slave_vid.zip(d.slave_pid) } else { d.vid.zip(d.pid) };
            if let Some((v, p)) = pair {
                let found = realdev::identify(v, p).expect("主控与被控端都应被识别");
                prop_assert!(
                    found.matches(v, p) || (found.slave_vid == Some(v) && found.slave_pid == Some(p))
                );
            }
        }

        #[test]
        fn prop_keyboard_report_compacts_sparse_usages(
            modifier in any::<u8>(),
            usages in prop::array::uniform6(prop_oneof![2 => Just(0u8), 3 => 1u8..=0xFFu8]),
            fill in any::<u8>(),
        ) {
            let mut buf = [fill; 65];
            KeyboardReport { modifier, usages }.write_to(&mut buf);
            let nz: Vec<u8> = usages.into_iter().filter(|&u| u != 0).collect();
            let n = nz.len().max(1);
            prop_assert_eq!(&buf[0..4], &[0, 0, 0, 0]);
            prop_assert_eq!(buf[4], (3 + n) as u8);
            prop_assert_eq!(buf[5], 0x80 | (2 + n) as u8);
            prop_assert_eq!(buf[6], modifier);
            prop_assert_eq!(buf[7], 0);
            if nz.is_empty() {
                prop_assert_eq!(buf[8], 0);
                prop_assert!(buf[9..].iter().all(|&b| b == 0));
            } else {
                prop_assert_eq!(&buf[8..8 + nz.len()], nz.as_slice());
                prop_assert!(buf[8 + nz.len()..].iter().all(|&b| b == 0));
            }
        }

        #[test]
        fn prop_cfg_write_rejects_oversized_payload_without_panic(
            payload in prop_oneof![
                3 => 0usize..=256usize,
                2 => prop_oneof![Just(59usize), Just(60usize), Just(61usize), Just(65usize), Just(128usize), Just(255usize)],
            ].prop_flat_map(|n| prop::collection::vec(any::<u8>(), n)),
            sentinel in any::<u8>(),
        ) {
            let mut b1 = [sentinel; 65];
            let mut b2 = [sentinel; 65];
            let r1 = cfg::try_write(&mut b1, &payload);
            let r2 = cfg::write(&mut b2, &payload);
            if payload.len() <= protocol::MAX_PAYLOAD_LEN {
                prop_assert_eq!(r1, Ok(()));
                prop_assert!(r2.is_ok());
                prop_assert_eq!(b1, b2);
                prop_assert_eq!(&b1[0..5], &[0, 0xFF, 0, 0, payload.len() as u8]);
                prop_assert_eq!(&b1[5..5 + payload.len()], payload.as_slice());
                prop_assert!(b1[5 + payload.len()..].iter().all(|&b| b == 0));
            } else {
                prop_assert_eq!(
                    r1,
                    Err(ProtocolError::PayloadTooLong { len: payload.len(), max: 60 })
                );
                prop_assert!(matches!(r2, Err(MsdkError::Protocol(_))));
                prop_assert!(b1.iter().all(|&b| b == sentinel));
                prop_assert!(b2.iter().all(|&b| b == sentinel));
            }
        }

        #[test]
        fn prop_keyboard_state_6kro_and_invalid_usages_no_panic(
            ops in prop::collection::vec((any::<bool>(), biased_usage()), 0..=128),
        ) {
            let mut st = KeyboardState::default();
            let mut ref_mod = 0u8;
            let mut ref_keys = Vec::<u8>::new();
            for (is_add, u) in ops {
                if is_add {
                    st.add(u);
                    step_kb_model(&mut ref_mod, &mut ref_keys, true, u);
                } else {
                    let empty_ret = st.remove(u);
                    step_kb_model(&mut ref_mod, &mut ref_keys, false, u);
                    prop_assert_eq!(empty_ret, st.is_empty());
                }
                assert_kb_model_eq(&st, ref_mod, &ref_keys);
            }
            for bit in 0..8u8 {
                if ref_mod & (1 << bit) != 0 {
                    let empty_ret = st.remove(0xE0 + bit);
                    prop_assert_eq!(empty_ret, st.is_empty());
                }
            }
            for k in ref_keys {
                let empty_ret = st.remove(k);
                prop_assert_eq!(empty_ret, st.is_empty());
            }
            prop_assert!(st.is_empty());
            prop_assert_eq!((st.modifier(), st.len(), st.usages()), (0, 0, [0; 6]));
        }

        #[test]
        fn prop_move_r_segment_conservation_and_i32_extremes(
            x0 in biased_i32_extreme(),
            y0 in biased_i32_extreme(),
            x1 in biased_i32_extreme(),
            y1 in biased_i32_extreme(),
            dx in biased_i32_extreme(),
            dy in biased_i32_extreme(),
        ) {
            let segs: Vec<(i8, i8)> = segment_move_delta(dx, dy).collect();
            assert_rel_deltas_conserved(&segs, dx.clamp(-32767, 32767), dy.clamp(-32767, 32767));

            let t = MockTransport::new();
            let fw = Arc::clone(t.firmware());
            let dev = Device::from_transport(Arc::new(t), OpenOptions::default()).expect("打开");

            fw.lock().unwrap().clear_frames();
            dev.move_to(x0, y0).expect("首次 move_to");
            let d0 = collect_rel_deltas(&fw.lock().unwrap().frames);
            assert_rel_deltas_conserved(&d0, x0.clamp(-32767, 32767), y0.clamp(-32767, 32767));

            fw.lock().unwrap().clear_frames();
            dev.move_to(x1, y1).expect("二次 move_to");
            let exp1_x = i64::from(x1).saturating_sub(i64::from(x0)).clamp(-32767, 32767) as i32;
            let exp1_y = i64::from(y1).saturating_sub(i64::from(y0)).clamp(-32767, 32767) as i32;
            let d1 = collect_rel_deltas(&fw.lock().unwrap().frames);
            assert_rel_deltas_conserved(&d1, exp1_x, exp1_y);

            fw.lock().unwrap().clear_frames();
            dev.reset_mouse_pos().expect("reset_mouse_pos");
            let exp_rx = i64::from(x1).saturating_neg().clamp(-32767, 32767) as i32;
            let exp_ry = i64::from(y1).saturating_neg().clamp(-32767, 32767) as i32;
            let dr = collect_rel_deltas(&fw.lock().unwrap().frames);
            assert_rel_deltas_conserved(&dr, exp_rx, exp_ry);
            prop_assert_eq!(dev.get_curr_mouse_pos().expect("读取位置"), (0, 0));
        }

        #[test]
        fn prop_device_clone_drop_does_not_release_while_live(
            n in 1usize..=16usize,
            seed in any::<u64>(),
            keys in prop::collection::vec(0x04u8..=0xE7u8, 0..=6),
            btns in 0u8..=0x07u8,
        ) {
            check_clone_drop_order(n, seed, &keys, btns);
        }

        #[test]
        fn prop_set_new_vid_pid_rejects_ffff_and_reserved(
            mv in biased_vid_pid_arg(),
            mp in biased_vid_pid_arg(),
            sv in biased_vid_pid_arg(),
            sp in biased_vid_pid_arg(),
        ) {
            let got = validate_vid_pid_args(mv, mp, sv, sp);
            match expected_vid_pid_code(mv, mp, sv, sp) {
                None => prop_assert_eq!(got, Ok(())),
                Some(code) => prop_assert!(
                    matches!(got, Err(MsdkError::Api { code: c, .. }) if c == code),
                    "args=({mv:#x},{mp:#x},{sv:#x},{sp:#x}) 期望错误码 {code}，实际 {got:?}"
                ),
            }
        }
    }

    #[test]
    fn vid_pid_write_emits_no_transaction_markers() {
        let t = MockTransport::new();
        let fw = Arc::clone(t.firmware());
        let dev = Device::from_transport(Arc::new(t), OpenOptions::default()).expect("打开");
        fw.lock().unwrap().clear_frames();
        dev.set_new_vid_pid(0xC103, 0x0105, 0xC203, 0x0205)
            .expect("同尾数类写入应成功");
        let frames = fw.lock().unwrap().frames.clone();
        assert!(
            !frames.iter().any(|fr| fr[1] == 0xFF
                && fr[4] == 2
                && matches!(&fr[5..7], [0x05, 0x00] | [0x17, 0x05])),
            "VID/PID 写序列不得发送 05 00 / 17 05 事务标记"
        );
        let f21 = frames
            .iter()
            .find(|fr| fr[1] == 0xFF && fr[4] == 33)
            .expect("应发出 0x21 写帧");
        assert_eq!(f21[37], 0x00, "p21[32] 必须为 0x00");
    }
}
