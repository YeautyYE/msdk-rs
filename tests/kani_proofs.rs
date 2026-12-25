//! Kani formal verification harnesses for `msdk-rs` pure protocol and state kernels.
//!
//! Run with: `cargo kani --tests --features mock`
//! No production code is modified or forked via `#[cfg(kani)]` (SRC001–SRC006).

#[cfg(kani)]
mod proofs {
    use msdk_rs::protocol::{
        self, build_abs_cfg_frames, build_vid_pid_frames, cfg, correct_factory_readback,
        is_mdy_supported, led_mask, parse_info_table, KeyboardReport, ProtocolError,
        MAX_PAYLOAD_LEN,
    };
    use msdk_rs::realdev::{class_allowed, vid_class};
    use msdk_rs::{
        abs_coord_to_hid, parse_vid_pid_from_path, segment_move_delta, validate_vid_pid_args,
        KeyboardState, MsdkError,
    };

    fn check_keyboard_state_wf(st: &KeyboardState) {
        let len = st.len();
        let usages = st.usages();
        kani::assert(len <= 6, "[PROP:KB-STATE-LEN] len must stay <= 6");
        let mut i = 0usize;
        while i < 6 {
            if i < len {
                kani::assert(
                    usages[i] != 0 && usages[i] < 0xE0,
                    "[PROP:KB-STATE-VALID-SLOT] active slot must be in 1..0xE0",
                );
                let mut j = i + 1;
                while j < 6 {
                    if j < len {
                        kani::assert(
                            usages[i] != usages[j],
                            "[PROP:KB-STATE-UNIQUE] active slots must be pairwise distinct",
                        );
                    }
                    j += 1;
                }
            } else {
                kani::assert(
                    usages[i] == 0,
                    "[PROP:KB-STATE-COMPACT] tail slots must be zero",
                );
            }
            i += 1;
        }
        kani::assert(
            !st.contains(0) && !st.contains(0xE8) && !st.contains(0xFF),
            "[PROP:KB-STATE-INVALID-FALSE] 0 and >=0xE8 never report pressed",
        );
        kani::assert(
            st.is_empty() == (st.modifier() == 0 && len == 0),
            "[PROP:KB-STATE-EMPTY-DEF] is_empty matches modifier==0 && len==0",
        );
    }

    #[kani::proof]
    #[kani::unwind(9)]
    fn verify_keyboard_report_write_to() {
        let modifier: u8 = kani::any();
        let usages: [u8; 6] = kani::any();
        let mut buf = [0xAAu8; 65];
        KeyboardReport { modifier, usages }.write_to(&mut buf);

        let mut expected = [0u8; 6];
        let mut nz = 0usize;
        let mut i = 0usize;
        while i < 6 {
            if usages[i] != 0 {
                expected[nz] = usages[i];
                nz += 1;
            }
            i += 1;
        }
        let n_eff = if nz == 0 { 1 } else { nz };

        kani::assert(
            buf[0] == 0 && buf[1] == 0 && buf[2] == 0 && buf[3] == 0,
            "[PROP:KB-REPORT-HEADER] leading header bytes must be zero",
        );
        kani::assert(
            buf[4] == (3 + n_eff) as u8,
            "[PROP:KB-REPORT-LEN] buf[4] must equal 3 + n_eff",
        );
        kani::assert(
            buf[5] == (0x80u8 | (2 + n_eff) as u8),
            "[PROP:KB-REPORT-OPCODE] buf[5] must equal 0x80 | (2 + n_eff)",
        );
        kani::assert(
            buf[6] == modifier && buf[7] == 0,
            "[PROP:KB-REPORT-MOD] modifier at [6] and reserved byte [7] == 0",
        );
        let mut k = 0usize;
        while k < 6 {
            kani::assert(
                buf[8 + k] == expected[k],
                "[PROP:KB-REPORT-COMPACT] nonzero usages preserved in order",
            );
            k += 1;
        }
        if nz == 0 {
            kani::assert(
                buf[8] == 0,
                "[PROP:KB-REPORT-EMPTY-SLOT] all-zero usages encode n=1, buf[8]=0",
            );
        }
        let tail_zero = buf[14..22] == [0u8; 8]
            && buf[22..30] == [0u8; 8]
            && buf[30..38] == [0u8; 8]
            && buf[38..46] == [0u8; 8]
            && buf[46..54] == [0u8; 8]
            && buf[54..62] == [0u8; 8]
            && buf[62] == 0
            && buf[63] == 0
            && buf[64] == 0;
        kani::assert(tail_zero, "[PROP:KB-REPORT-TAIL] trailing bytes zeroed");
    }

    #[kani::proof]
    fn verify_cfg_try_write() {
        let len: usize = kani::any();
        kani::assume(len <= 65);
        let data: [u8; 65] = kani::any();
        let payload = &data[..len];
        let mut buf = [0x5Au8; 65];
        let res = cfg::try_write(&mut buf, payload);

        if len <= MAX_PAYLOAD_LEN {
            kani::assert(res.is_ok(), "[PROP:CFG-WRITE-OK] len <= 60 must succeed");
            kani::assert(
                buf[0] == 0 && buf[1] == 0xFF && buf[2] == 0 && buf[3] == 0,
                "[PROP:CFG-WRITE-HDR] config frame header group=0xFF",
            );
            kani::assert(
                buf[4] == len as u8,
                "[PROP:CFG-WRITE-LEN] payload length byte matches",
            );
            let mut i = 0usize;
            while i < 60 {
                if i < len {
                    kani::assert(
                        buf[5 + i] == data[i],
                        "[PROP:CFG-WRITE-EXACT] payload bytes copied verbatim",
                    );
                } else {
                    kani::assert(
                        buf[5 + i] == 0,
                        "[PROP:CFG-WRITE-ZERO-PAD] unused frame bytes zeroed",
                    );
                }
                i += 1;
            }
        } else {
            kani::assert(
                matches!(
                    res,
                    Err(ProtocolError::PayloadTooLong { len: l, max: MAX_PAYLOAD_LEN }) if l == len
                ),
                "[PROP:CFG-WRITE-ERR] len > 60 must return PayloadTooLong",
            );
        }
    }

    #[kani::proof]
    #[kani::unwind(8)]
    fn verify_keyboard_state_6kro_sequence() {
        let mut st = KeyboardState::default();
        check_keyboard_state_wf(&st);

        let mut i = 0usize;
        while i < 7 {
            let usage: u8 = kani::any();
            let before = st;
            st.add(usage);
            if usage == 0 || usage >= 0xE8 {
                kani::assert(
                    st == before,
                    "[PROP:KB-STATE-IGNORE-INVALID] add ignores 0 and >=0xE8",
                );
            } else if (0xE0..=0xE7).contains(&usage) {
                kani::assert(
                    st.modifier() == (before.modifier() | (1u8 << (usage - 0xE0))),
                    "[PROP:KB-STATE-MOD-ADD] only 0xE0..=0xE7 set modifier bit",
                );
                kani::assert(
                    st.usages() == before.usages() && st.len() == before.len(),
                    "[PROP:KB-STATE-MOD-ISOLATED] modifier add does not alter 6KRO slots",
                );
            } else if before.len() < 6 && !before.contains(usage) {
                kani::assert(
                    st.len() == before.len() + 1 && st.contains(usage),
                    "[PROP:KB-STATE-ADD-OK] new regular key inserted",
                );
            } else {
                kani::assert(
                    st == before,
                    "[PROP:KB-STATE-CAP-DEDUP] duplicate or >=7th key rejected",
                );
            }
            i += 1;
        }
        check_keyboard_state_wf(&st);

        let mut r = 0usize;
        while r < 2 {
            let usage: u8 = kani::any();
            let before = st;
            let empty_ret = st.remove(usage);
            kani::assert(
                empty_ret == st.is_empty(),
                "[PROP:KB-STATE-REMOVE-RET] remove returns is_empty()",
            );
            if usage == 0 || usage >= 0xE8 {
                kani::assert(
                    st == before,
                    "[PROP:KB-STATE-REMOVE-INVALID] remove ignores 0 and >=0xE8",
                );
            } else if (0xE0..=0xE7).contains(&usage) {
                kani::assert(
                    st.modifier() == (before.modifier() & !(1u8 << (usage - 0xE0))),
                    "[PROP:KB-STATE-MOD-REM] modifier bit cleared",
                );
                kani::assert(
                    st.usages() == before.usages() && st.len() == before.len(),
                    "[PROP:KB-STATE-MOD-REM-ISO] modifier remove preserves 6KRO slots",
                );
            } else {
                kani::assert(
                    !st.contains(usage),
                    "[PROP:KB-STATE-REMOVE-ABSENT] removed key no longer contained",
                );
            }
            check_keyboard_state_wf(&st);
            r += 1;
        }
    }

    #[kani::proof]
    fn verify_abs_coord_to_hid_bounds_and_bias() {
        let x: i32 = kani::any();
        let y: i32 = kani::any();
        let width: i32 = kani::any();
        let height: i32 = kani::any();

        let res = abs_coord_to_hid(x, y, width, height);
        if width <= 0 || height <= 0 {
            kani::assert(
                res.is_none(),
                "[PROP:ABS-INVALID-RES] non-positive resolution returns None",
            );
            return;
        }
        let Some((hx, hy)) = res else {
            kani::assert(
                false,
                "[PROP:ABS-VALID-RES] positive resolution returns Some",
            );
            return;
        };
        kani::assert(
            hx <= 0x7FFF && hy <= 0x7FFF,
            "[PROP:ABS-UPPER-BOUND] output coordinates must stay <= 0x7FFF",
        );

        let origin = abs_coord_to_hid(0, 0, width, height);
        let Some((ox, oy)) = origin else {
            kani::assert(false, "[PROP:ABS-ORIGIN-SOME] origin must exist");
            return;
        };
        kani::assert(
            ox == oy,
            "[PROP:ABS-WIDTH-BIAS] both axes share the width-derived origin bias",
        );
    }

    #[kani::proof]
    fn verify_abs_coord_x_monotonic() {
        let x1: i32 = kani::any();
        let x2: i32 = kani::any();
        kani::assume(x1 <= x2);

        let (Some((hx1, _)), Some((hx2, _))) = (
            abs_coord_to_hid(x1, 0, 1920, 1080),
            abs_coord_to_hid(x2, 0, 1920, 1080),
        ) else {
            kani::assert(
                false,
                "[PROP:ABS-MONO-X-SOME] valid inputs must return Some",
            );
            return;
        };
        kani::assert(
            hx1 <= hx2,
            "[PROP:ABS-MONOTONIC-X] abs_coord_to_hid X axis is monotone non-decreasing at 1920x1080",
        );
    }

    #[kani::proof]
    fn verify_abs_coord_y_monotonic() {
        let y1: i32 = kani::any();
        let y2: i32 = kani::any();
        kani::assume(y1 <= y2);

        let (Some((_, hy1)), Some((_, hy2))) = (
            abs_coord_to_hid(0, y1, 1920, 1080),
            abs_coord_to_hid(0, y2, 1920, 1080),
        ) else {
            kani::assert(
                false,
                "[PROP:ABS-MONO-Y-SOME] valid inputs must return Some",
            );
            return;
        };
        kani::assert(
            hy1 <= hy2,
            "[PROP:ABS-MONOTONIC-Y] abs_coord_to_hid Y axis is monotone non-decreasing at 1920x1080",
        );
    }

    #[kani::proof]
    fn verify_segment_move_delta_step_and_conservation() {
        let dx: i32 = kani::any();
        let dy: i32 = kani::any();
        let cx = dx.clamp(-32767, 32767);
        let cy = dy.clamp(-32767, 32767);

        let mut it = segment_move_delta(dx, dy);
        match it.next() {
            None => {
                kani::assert(
                    cx == 0 && cy == 0,
                    "[PROP:SEG-EMPTY] None only when clamped delta is (0, 0)",
                );
            }
            Some((sx, sy)) => {
                let sxi = i32::from(sx);
                let syi = i32::from(sy);
                kani::assert(
                    sxi.unsigned_abs() <= 126 && syi.unsigned_abs() <= 126,
                    "[PROP:SEG-STEP-BOUND] each step satisfies |s| <= 126",
                );
                let rx = cx - sxi;
                let ry = cy - syi;
                if cx != 0 {
                    kani::assert(
                        rx.unsigned_abs() < cx.unsigned_abs(),
                        "[PROP:SEG-DEC-X] |remaining_x| strictly decreases",
                    );
                }
                if cy != 0 {
                    kani::assert(
                        ry.unsigned_abs() < cy.unsigned_abs(),
                        "[PROP:SEG-DEC-Y] |remaining_y| strictly decreases",
                    );
                }
                kani::assert(
                    it == segment_move_delta(rx, ry),
                    "[PROP:SEG-CONSERVE-STEP] iterator tail equals segment_move_delta(rx, ry)",
                );
            }
        }
    }

    #[kani::proof]
    #[kani::unwind(12)]
    fn verify_segment_move_delta_full_sum_bounded() {
        let dx: i32 = kani::any();
        let dy: i32 = kani::any();
        kani::assume((-1000..=1000).contains(&dx) && (-1000..=1000).contains(&dy));
        let mut sum_x = 0i32;
        let mut sum_y = 0i32;
        for (sx, sy) in segment_move_delta(dx, dy) {
            kani::assert(
                sx.unsigned_abs() <= 126 && sy.unsigned_abs() <= 126,
                "[PROP:SEG-FULL-BOUND] bounded segment <= 126",
            );
            sum_x += i32::from(sx);
            sum_y += i32::from(sy);
        }
        kani::assert(
            sum_x == dx && sum_y == dy,
            "[PROP:SEG-FULL-SUM] sum of segments conserves exact delta",
        );
    }

    #[kani::proof]
    fn verify_validate_vid_pid_args_rules() {
        let mv: i32 = kani::any();
        let mp: i32 = kani::any();
        let sv: i32 = kani::any();
        let sp: i32 = kani::any();

        let mv_bad = mv != 0 && (!(0..0xFFFF).contains(&mv) || mv == 0xC216 || mv == 0xC217);
        let mp_bad = mp != 0 && !(0..0xFFFF).contains(&mp);
        let sv_bad = sv != 0 && (!(0..0xFFFF).contains(&sv) || sv == 0xC216 || sv == 0xC217);
        let sp_bad = sp != 0 && !(0..0xFFFF).contains(&sp);

        let res = validate_vid_pid_args(mv, mp, sv, sp);
        if mv_bad {
            kani::assert(
                matches!(res, Err(MsdkError::Api { code: -2, .. })),
                "[PROP:VID-REJECT-MV] invalid mv (incl. 0xFFFF/0xC216/0xC217) returns -2",
            );
        } else if mp_bad {
            kani::assert(
                matches!(res, Err(MsdkError::Api { code: -11, .. })),
                "[PROP:VID-REJECT-MP] invalid mp (incl. 0xFFFF) returns -11",
            );
        } else if sv_bad {
            kani::assert(
                matches!(res, Err(MsdkError::Api { code: -20, .. })),
                "[PROP:VID-REJECT-SV] invalid sv (incl. 0xFFFF/0xC216/0xC217) returns -20",
            );
        } else if sp_bad {
            kani::assert(
                matches!(res, Err(MsdkError::Api { code: -21, .. })),
                "[PROP:VID-REJECT-SP] invalid sp (incl. 0xFFFF) returns -21",
            );
        } else {
            kani::assert(res.is_ok(), "[PROP:VID-ACCEPT-VALID] valid args accepted");
        }
    }

    #[kani::proof]
    fn verify_vid_class_inverse() {
        let vid: u16 = kani::any();
        let c = vid_class(vid);
        kani::assert(c < 3, "[PROP:VID-CLASS-RANGE] vid_class in 0..3");
        let nibble = (vid & 0x0F) as u8;
        let allowed = class_allowed(c);
        let mut found = false;
        let mut i = 0usize;
        while i < 6 {
            let entry = allowed[i];
            if entry != 0xFF {
                kani::assert(
                    entry < 16 && vid_class(u16::from(entry)) == c,
                    "[PROP:VID-CLASS-ALLOWED-SOUND] allowed nibble maps back to class c",
                );
                if entry == nibble {
                    found = true;
                }
            }
            i += 1;
        }
        kani::assert(
            found,
            "[PROP:VID-CLASS-COMPLETE] low nibble always belongs to class_allowed(vid_class(vid))",
        );
    }

    #[kani::proof]
    #[kani::unwind(20)]
    fn verify_parse_vid_pid_template_path_no_panic() {
        let pick_hex = |k: u8| -> (u8, u16) {
            let v = (k & 0x0F) as u16;
            let ch = if v < 10 {
                b'0' + (v as u8)
            } else if k & 0x10 != 0 {
                b'A' + ((v - 10) as u8)
            } else {
                b'a' + ((v - 10) as u8)
            };
            (ch, v)
        };
        let (v0, dv0) = pick_hex(kani::any());
        let (v1, dv1) = pick_hex(kani::any());
        let (v2, dv2) = pick_hex(kani::any());
        let (v3, dv3) = pick_hex(kani::any());
        let (p0, dp0) = pick_hex(kani::any());
        let (p1, dp1) = pick_hex(kani::any());
        let (p2, dp2) = pick_hex(kani::any());
        let (p3, dp3) = pick_hex(kani::any());
        let extra: u8 = kani::any();
        let (v4, dv4) = if extra & 0x20 != 0 {
            let (ch, dv) = pick_hex(extra);
            (ch, Some(dv))
        } else {
            (b'#', None)
        };
        let raw: [u8; 18] = [
            b'v', b'i', b'd', b'_', v0, v1, v2, v3, v4, b'&', b'P', b'I', b'D', b'_', p0, p1, p2,
            p3,
        ];
        // SAFETY: Every byte in `raw` is constructed from ASCII literals, `pick_hex`, or `#` (< 0x80).
        let path = unsafe { core::str::from_utf8_unchecked(&raw) };
        let got = parse_vid_pid_from_path(path);
        let exp_p = (dp0 << 12) | (dp1 << 8) | (dp2 << 4) | dp3;
        match dv4 {
            None => {
                let exp_v = (dv0 << 12) | (dv1 << 8) | (dv2 << 4) | dv3;
                kani::assert(
                    got == Some((exp_v, exp_p)),
                    "[PROP:PATH-PARSE-EXACT] valid 4-hex vid/pid parses exactly",
                );
            }
            Some(d) => {
                let wide = (u32::from(dv0) << 16)
                    | (u32::from(dv1) << 12)
                    | (u32::from(dv2) << 8)
                    | (u32::from(dv3) << 4)
                    | u32::from(d);
                if wide > u32::from(u16::MAX) {
                    kani::assert(
                        got.is_none(),
                        "[PROP:PATH-PARSE-OVERFLOW] >0xFFFF vid must return None",
                    );
                } else {
                    kani::assert(
                        got == Some((wide as u16, exp_p)),
                        "[PROP:PATH-PARSE-5HEX-LEADING-ZERO] 5-hex <=0xFFFF parses cleanly",
                    );
                }
            }
        }
    }

    #[kani::proof]
    #[kani::unwind(10)]
    fn verify_parse_vid_pid_utf8_path_no_panic() {
        let len: usize = kani::any();
        kani::assume(len <= 8);
        let raw: [u8; 8] = kani::any();
        if let Ok(path) = core::str::from_utf8(&raw[..len]) {
            let _ = parse_vid_pid_from_path(path);
        }
    }

    #[kani::proof]
    fn verify_protocol_pure_gates_and_frames() {
        let resp: [u8; 65] = kani::any();
        let mut_idx: usize = kani::any();
        kani::assume(mut_idx < 65);
        let mut_val: u8 = kani::any();

        kani::assert(
            is_mdy_supported(&resp) == (resp[1] == 0xFF && resp[4] == 0x22),
            "[PROP:MDY-GATE-34B] mdy gate iff group==0xFF && len==0x22",
        );

        match parse_info_table(&resp) {
            None => kani::assert(
                resp[1] != 0xFF || resp[4] < 21,
                "[PROP:INFO-TABLE-NONE] None iff group!=0xFF || len<21",
            ),
            Some(t) => kani::assert(
                resp[1] == 0xFF
                    && resp[4] >= 21
                    && t.master_vid == u16::from_le_bytes([resp[6], resp[7]])
                    && t.master_pid == u16::from_le_bytes([resp[8], resp[9]])
                    && t.slave_vid == u16::from_le_bytes([resp[22], resp[23]])
                    && t.slave_pid == u16::from_le_bytes([resp[24], resp[25]]),
                "[PROP:INFO-TABLE-DECODE] parsed fields match LE offsets",
            ),
        }

        let mut perturbed = resp;
        if mut_idx != 5 {
            perturbed[mut_idx] = mut_val;
            kani::assert(
                led_mask(&perturbed) == resp[5],
                "[PROP:LED-MASK-BYTE5] led_mask reads only byte [5]",
            );
        }

        let vid: u16 = kani::any();
        let pid: u16 = kani::any();
        let corr = correct_factory_readback(vid, pid);
        kani::assert(
            correct_factory_readback(vid, corr) == corr,
            "[PROP:FACTORY-IDEMPOTENT] factory readback correction is idempotent",
        );
        let expected_corr = match (vid, pid) {
            (0xC216, 0x0116) => 0x0102,
            (0xC216, 0x0216) => 0x0209,
            (0xC216, 0x0316) => 0x0301,
            _ => pid,
        };
        kani::assert(
            corr == expected_corr,
            "[PROP:FACTORY-EXACT] C216 shared-low-byte readback correction exact",
        );

        let mv: u16 = kani::any();
        let mp: u16 = kani::any();
        let sv: u16 = kani::any();
        let sp: u16 = kani::any();
        let on: bool = kani::any();
        let (f21, f22) = build_abs_cfg_frames(mv, mp, sv, sp, on);
        let (fm, fs) = if on { (0xFF, 0x01) } else { (0x01, 0xFF) };
        kani::assert(
            f21[1] == 0xFF
                && f21[4] == 33
                && f21[10] == fm
                && f21[26] == fs
                && f21[37] == 0x78
                && f22[1] == 0xFF
                && f22[4] == 34
                && f22[10] == fm
                && f22[37] == 0x78
                && f22[38] == 0xF3,
            "[PROP:ABS-CFG-POLARITY] abs cfg polarity & inverted slave flag preserved",
        );

        let vp = build_vid_pid_frames(&resp, mv, mp, sv, sp);
        if !is_mdy_supported(&resp) {
            kani::assert(
                matches!(vp, Err(ProtocolError::InvalidDeviceTable)),
                "[PROP:VID-FRAMES-GATE] rejects non-34B table",
            );
        } else if let Ok((v21, v22)) = vp {
            kani::assert(
                v21[1] == 0xFF
                    && v21[4] == 33
                    && v21[37] == 0x00
                    && v22[1] == 0xFF
                    && v22[4] == 34
                    && v22[38] == 0xF0
                    && v21[6..10]
                        == [
                            mv.to_le_bytes()[0],
                            mv.to_le_bytes()[1],
                            mp.to_le_bytes()[0],
                            mp.to_le_bytes()[1],
                        ]
                    && v22[6..10]
                        == [
                            sv.to_le_bytes()[0],
                            sv.to_le_bytes()[1],
                            sp.to_le_bytes()[0],
                            sp.to_le_bytes()[1],
                        ],
                "[PROP:VID-FRAMES-LAYOUT] VID/PID frame layout, trailer 0x00, and IDs exact",
            );
        }

        let sn = protocol::info_block_sn(&resp);
        kani::assert(
            sn.len() <= 11,
            "[PROP:INFO-SN-LEN] serial slice <= 11 bytes",
        );
        let mut frame = [0u8; 65];
        protocol::release_keys(&mut frame);
        kani::assert(
            frame[4] == 0x01,
            "[PROP:RELEASE-KEYS] release frame len == 1",
        );
        protocol::absolute_move(&mut frame, mv, mp);
        kani::assert(
            frame[4] == 0x07 && frame[5] == 0x06,
            "[PROP:ABS-MOVE-FRAME] absolute move header",
        );
    }
}
