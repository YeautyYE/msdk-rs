//! Mouse motion, buttons, wheel, absolute coordinate encoding, and calibration.

use super::Device;
use crate::error::MsdkResult;
use crate::keys::MouseButton;
use crate::protocol::{self, MouseReport};
use crate::MsdkError;

const MOVE_SEGMENT: i32 = 126;

/// Pure iterator splitting `(dx, dy)` (clamped to `±32767`) into `±126` protocol steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MoveSegments {
    x: i32,
    y: i32,
}

impl Iterator for MoveSegments {
    type Item = (i8, i8);
    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        if self.x == 0 && self.y == 0 {
            return None;
        }
        let (sx, sy) = (
            self.x.clamp(-MOVE_SEGMENT, MOVE_SEGMENT),
            self.y.clamp(-MOVE_SEGMENT, MOVE_SEGMENT),
        );
        self.x -= sx;
        self.y -= sy;
        Some((sx as i8, sy as i8))
    }
}

/// Splits a relative delta into segments whose components satisfy `|s| <= 126`.
#[inline]
pub fn segment_move_delta(dx: i32, dy: i32) -> MoveSegments {
    MoveSegments {
        x: dx.clamp(-32767, 32767),
        y: dy.clamp(-32767, 32767),
    }
}

/// Encodes pixel coordinates `(x, y)` into HID `0..=0x7FFF` units using the width-derived bias.
#[inline]
pub fn abs_coord_to_hid(x: i32, y: i32, width: i32, height: i32) -> Option<(u16, u16)> {
    if width <= 0 || height <= 0 {
        return None;
    }
    Some((abs_encode(x, width, width), abs_encode(y, height, width)))
}

#[inline]
fn abs_encode(xy: i32, axis_res: i32, bias_width: i32) -> u16 {
    let base = (xy.clamp(0, axis_res) as u64 * 0x7FFF / axis_res.max(1) as u64) as u16;
    let q = 0x7FFF / bias_width.max(1);
    let bias = (q + (q % 4)) >> 2;
    (u32::from(base) + bias as u32).min(0x7FFF) as u16
}

macro_rules! button_methods {
    ($down:ident, $up:ident, $click:ident, $bit:expr, $doc:literal) => {
        #[doc = $doc]
        pub fn $down(&self) -> MsdkResult<()> {
            self.mouse_button($bit, true)
        }
        #[doc = $doc]
        pub fn $up(&self) -> MsdkResult<()> {
            self.mouse_button($bit, false)
        }
        #[doc = $doc]
        pub fn $click(&self, n: u32) -> MsdkResult<()> {
            for _ in 0..n {
                self.$down()?;
                self.$up()?;
            }
            Ok(())
        }
    };
}

impl Device {
    #[inline]
    fn send_mouse(&self, buttons: u8, dx: i8, dy: i8, wheel: i8) -> MsdkResult<()> {
        let mut frame = [0u8; 65];
        MouseReport {
            buttons,
            dx,
            dy,
            wheel,
        }
        .write_to(&mut frame);
        self.transact(&frame)?;
        Ok(())
    }

    /// `M_MoveR`: relative movement split into `±126` zero-delay segments.
    pub fn move_r(&self, dx: i32, dy: i32) -> MsdkResult<()> {
        let (cx, cy) = (dx.clamp(-32767, 32767), dy.clamp(-32767, 32767));
        if cx == 0 && cy == 0 {
            return Ok(());
        }
        let btns = self.advance_pos_and_buttons(cx, cy);
        for (sx, sy) in segment_move_delta(cx, cy) {
            self.send_mouse(btns, sx, sy, 0)?;
        }
        Ok(())
    }
    fn advance_pos_and_buttons(&self, cx: i32, cy: i32) -> u8 {
        let mut s = self.lock();
        if let Some((px, py)) = &mut s.pos {
            *px = px.saturating_add(i64::from(cx));
            *py = py.saturating_add(i64::from(cy));
        }
        s.mouse_buttons
    }

    /// `M_MoveTo`: moves relative to the tracked local cursor baseline (overflow-safe).
    pub fn move_to(&self, x: i32, y: i32) -> MsdkResult<()> {
        let (cx, cy) = self.snapshot().pos.unwrap_or((0, 0));
        let dx = i64::from(x).saturating_sub(cx).clamp(-32767, 32767) as i32;
        let dy = i64::from(y).saturating_sub(cy).clamp(-32767, 32767) as i32;
        self.move_r(dx, dy)?;
        self.lock().pos = Some((i64::from(x), i64::from(y)));
        Ok(())
    }

    /// `M_ResetMousePos`: disables absolute mode if active and returns cursor to `(0, 0)`.
    pub fn reset_mouse_pos(&self) -> MsdkResult<()> {
        let snap = self.snapshot();
        if snap.abs_enabled {
            self.set_abs_cfg(false)?;
        }
        let (cx, cy) = snap.pos.unwrap_or((0, 0));
        if cx != 0 || cy != 0 {
            self.move_r(
                cx.saturating_neg().clamp(-32767, 32767) as i32,
                cy.saturating_neg().clamp(-32767, 32767) as i32,
            )?;
        }
        self.lock().pos = Some((0, 0));
        Ok(())
    }

    /// `M_GetCurrMousePos`: returns tracked local cursor coordinates.
    pub fn get_curr_mouse_pos(&self) -> MsdkResult<(i32, i32)> {
        let (x, y) = self.lock().pos.ok_or_else(|| {
            MsdkError::NotReady("未建立坐标基准：先 reset_mouse_pos/move_to/move_to3_d".into())
        })?;
        Ok((x as i32, y as i32))
    }
    /// `M_GetCurrMousePosX`.
    pub fn get_curr_mouse_pos_x(&self) -> MsdkResult<i32> {
        Ok(self.get_curr_mouse_pos()?.0)
    }
    /// `M_GetCurrMousePosY`.
    pub fn get_curr_mouse_pos_y(&self) -> MsdkResult<i32> {
        Ok(self.get_curr_mouse_pos()?.1)
    }
    /// `M_MoveR2`: relative move seeded from the live host cursor.
    pub fn move_r2(&self, dx: i32, dy: i32) -> MsdkResult<()> {
        let (rx, ry) = self.cursor_pos()?;
        self.lock().pos = Some((i64::from(rx), i64::from(ry)));
        self.move_r(dx, dy)
    }
    /// `M_MoveTo2`: moves to `(x, y)` using the live host cursor as origin.
    pub fn move_to2(&self, x: i32, y: i32) -> MsdkResult<()> {
        let (rx, ry) = self.cursor_pos()?;
        self.lock().pos = Some((i64::from(rx), i64::from(ry)));
        self.move_to(x, y)
    }
    /// `M_GetCurrMousePos2`: reads the live host cursor position.
    pub fn get_curr_mouse_pos2(&self) -> MsdkResult<(i32, i32)> {
        self.cursor_pos()
    }

    fn mouse_button(&self, bit: u8, down: bool) -> MsdkResult<()> {
        let mut s = self.lock();
        if down {
            s.mouse_buttons |= bit;
        } else {
            s.mouse_buttons &= !bit;
        }
        let btns = s.mouse_buttons;
        drop(s);
        self.send_mouse(btns, 0, 0, 0)
    }

    button_methods!(
        left_down,
        left_up,
        left_click,
        MouseReport::LEFT,
        "Left mouse button operation."
    );
    button_methods!(
        right_down,
        right_up,
        right_click,
        MouseReport::RIGHT,
        "Right mouse button operation."
    );
    button_methods!(
        middle_down,
        middle_up,
        middle_click,
        MouseReport::MIDDLE,
        "Middle mouse button operation."
    );
    /// `M_LeftDoubleClick`.
    pub fn left_double_click(&self, n: u32) -> MsdkResult<()> {
        for _ in 0..n {
            self.left_click(2)?;
        }
        Ok(())
    }
    /// `M_MouseKeyState`: local button state.
    pub fn mouse_key_state(&self, btn: MouseButton) -> MsdkResult<bool> {
        let bit = match btn.code() {
            2 => MouseReport::RIGHT,
            3 => MouseReport::MIDDLE,
            _ => MouseReport::LEFT,
        };
        Ok(self.lock().mouse_buttons & bit != 0)
    }
    /// `M_MouseWheel`: sends step-by-step wheel ticks (`±1`).
    pub fn mouse_wheel(&self, delta: i32) -> MsdkResult<()> {
        let steps = delta.clamp(-127, 127);
        let (btns, w) = (
            self.lock().mouse_buttons,
            if steps >= 0 { 1i8 } else { -1i8 },
        );
        for _ in 0..steps.abs() {
            self.send_mouse(btns, 0, 0, w)?;
        }
        Ok(())
    }
    /// `M_ReleaseAllMouse`: releases all held mouse buttons (zero frames if idle).
    pub fn release_all_mouse(&self) -> MsdkResult<()> {
        let mut s = self.lock();
        if s.mouse_buttons == 0 {
            return Ok(());
        }
        s.mouse_buttons = 0;
        drop(s);
        self.send_mouse(0, 0, 0, 0)
    }
    /// `M_ResolutionUsed`: configures host-side resolution for absolute coordinate mapping.
    pub fn resolution_used(&self, width: i32, height: i32) -> MsdkResult<bool> {
        if width <= 0 || height <= 0 {
            return Err(MsdkError::api("M_ResolutionUsed", -10));
        }
        self.lock().resolution = (width, height);
        Ok(true)
    }
    /// Convenience alias for [`Self::resolution_used`].
    pub fn setup_absolute(&self, width: i32, height: i32) -> MsdkResult<bool> {
        self.resolution_used(width, height)
    }
    /// `M_MoveTo3_D`: single-frame absolute move applying the session calibration offset.
    pub fn move_to3_d(&self, x: i32, y: i32) -> MsdkResult<()> {
        let snap = self.snapshot();
        let (ux, uy) = abs_coord_to_hid(
            x.saturating_add(snap.calib.0),
            y.saturating_add(snap.calib.1),
            snap.resolution.0,
            snap.resolution.1,
        )
        .ok_or_else(|| {
            MsdkError::NotReady("未设置分辨率：先 resolution_used(width,height)".into())
        })?;
        let mut frame = [0u8; 65];
        protocol::absolute_move(&mut frame, ux, uy);
        self.transact(&frame)?;
        self.lock().pos = Some((i64::from(x), i64::from(y)));
        Ok(())
    }
    /// `M_MoveTo3`: delegates to single-frame [`Self::move_to3_d`].
    pub fn move_to3(&self, x: i32, y: i32) -> MsdkResult<()> {
        self.move_to3_d(x, y)
    }
    /// Sets the absolute-move calibration offset in pixels.
    pub fn set_calibration(&self, dx: i32, dy: i32) -> MsdkResult<()> {
        self.lock().calib = (dx, dy);
        Ok(())
    }
    /// Clears the absolute-move calibration offset.
    pub fn clear_calibration(&self) -> MsdkResult<()> {
        self.set_calibration(0, 0)
    }
    /// Returns the current calibration offset.
    pub fn calibration(&self) -> (i32, i32) {
        self.lock().calib
    }
    /// Returns the configured resolution `(width, height)`.
    pub fn resolution(&self) -> (i32, i32) {
        self.lock().resolution
    }
    /// Moves to `(x, y)` and returns `(actual - target)` from [`Self::get_curr_mouse_pos2`].
    pub fn measure_absolute_error(&self, x: i32, y: i32) -> MsdkResult<(i32, i32)> {
        self.move_to3_d(x, y)?;
        std::thread::sleep(std::time::Duration::from_millis(60));
        let (rx, ry) = self.get_curr_mouse_pos2()?;
        Ok((rx.saturating_sub(x), ry.saturating_sub(y)))
    }
    /// Measures absolute error at `(x, y)` and adds it to the session calibration offset.
    pub fn auto_calibrate(&self, x: i32, y: i32) -> MsdkResult<(i32, i32)> {
        let (ex, ey) = self.measure_absolute_error(x, y)?;
        let mut s = self.lock();
        s.calib = (s.calib.0.saturating_add(ex), s.calib.1.saturating_add(ey));
        Ok((ex, ey))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abs_and_segments() {
        assert_eq!(
            abs_coord_to_hid(500, 400, 1920, 1080),
            Some((0x2159, 0x2F6B))
        );
        assert_eq!(
            abs_coord_to_hid(300, 250, 1920, 1080),
            Some((0x1403, 0x1DA4))
        );
        assert_eq!(abs_coord_to_hid(1, 1, 1920, 1080), Some((0x15, 0x22)));
        assert_eq!(abs_coord_to_hid(0, 0, 0, 1080), None);
        let segs: Vec<_> = segment_move_delta(500, -300).collect();
        assert_eq!(
            (
                segs.iter().map(|&(x, _)| i32::from(x)).sum::<i32>(),
                segs.iter().map(|&(_, y)| i32::from(y)).sum::<i32>()
            ),
            (500, -300)
        );
        assert!(segs
            .iter()
            .all(|&(x, y)| x.unsigned_abs() <= 126 && y.unsigned_abs() <= 126));
    }
}
