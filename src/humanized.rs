//! Optional human-like delay wrapper mirroring vendor DLL default pacing.

use crate::device::keyboard::ascii_key;
use crate::device::mouse::segment_move_delta;
use crate::keys::Vk;
use crate::{Device, MsdkResult};

/// Random delay ranges `[min, max]` in milliseconds for [`Humanizer`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HumanStyle {
    /// Delay between key down and up.
    pub key_tap: (i32, i32),
    /// Delay between repeated key presses.
    pub key_gap: (i32, i32),
    /// Delay between mouse button down and up.
    pub click_tap: (i32, i32),
    /// Delay between repeated clicks.
    pub click_gap: (i32, i32),
    /// Delay between the two clicks of a double-click.
    pub dbl_gap: (i32, i32),
    /// Delay after each double-click.
    pub dbl_after: (i32, i32),
    /// Delay between relative movement segments.
    pub move_step: (i32, i32),
    /// Delay between typed characters.
    pub char_gap: (i32, i32),
    /// Delay between wheel scroll steps.
    pub wheel_step: (i32, i32),
}

impl Default for HumanStyle {
    fn default() -> Self {
        Self::vendor_dll()
    }
}
impl HumanStyle {
    /// Vendor DLL default timing profile.
    pub const fn vendor_dll() -> Self {
        Self {
            key_tap: (50, 80),
            key_gap: (40, 80),
            click_tap: (50, 80),
            click_gap: (500, 900),
            dbl_gap: (60, 110),
            dbl_after: (500, 900),
            move_step: (10, 20),
            char_gap: (40, 80),
            wheel_step: (20, 35),
        }
    }
    /// Zero-delay profile matching the raw [`Device`] API.
    pub const fn none() -> Self {
        Self {
            key_tap: (0, 0),
            key_gap: (0, 0),
            click_tap: (0, 0),
            click_gap: (0, 0),
            dbl_gap: (0, 0),
            dbl_after: (0, 0),
            move_step: (0, 0),
            char_gap: (0, 0),
            wheel_step: (0, 0),
        }
    }
}

/// Borrowed view over a [`Device`] that inserts randomized delays from [`HumanStyle`].
#[derive(Clone, Copy)]
pub struct Humanizer<'a> {
    dev: &'a Device,
    style: HumanStyle,
}

macro_rules! click_method {
    ($name:ident, $down:ident, $up:ident, $doc:literal) => {
        #[doc = $doc]
        pub fn $name(&self, n: u32) -> MsdkResult<()> {
            for _ in 0..n {
                self.dev.$down()?;
                self.wait(self.style.click_tap)?;
                self.dev.$up()?;
                self.wait(self.style.click_gap)?;
            }
            Ok(())
        }
    };
}

impl<'a> Humanizer<'a> {
    /// Wraps `dev` with the given pacing style.
    pub const fn new(dev: &'a Device, style: HumanStyle) -> Self {
        Self { dev, style }
    }
    /// Wraps `dev` with [`HumanStyle::vendor_dll`].
    pub const fn vendor(dev: &'a Device) -> Self {
        Self::new(dev, HumanStyle::vendor_dll())
    }
    #[inline]
    fn wait(&self, pair: (i32, i32)) -> MsdkResult<()> {
        if pair.0 > 0 || pair.1 > 0 {
            self.dev.delay_random(pair.0, pair.1)?;
        }
        Ok(())
    }
    /// Presses and releases `vk` `n` times with `key_tap` and `key_gap` delays.
    pub fn key_press(&self, vk: Vk, n: u32) -> MsdkResult<()> {
        for _ in 0..n {
            self.dev.key_down(vk)?;
            self.wait(self.style.key_tap)?;
            self.dev.key_up(vk)?;
            self.wait(self.style.key_gap)?;
        }
        Ok(())
    }
    click_method!(left_click, left_down, left_up, "Left-clicks `n` times.");
    click_method!(right_click, right_down, right_up, "Right-clicks `n` times.");
    click_method!(
        middle_click,
        middle_down,
        middle_up,
        "Middle-clicks `n` times."
    );
    /// Double-clicks left button `n` times.
    pub fn left_double_click(&self, n: u32) -> MsdkResult<()> {
        for _ in 0..n {
            self.left_click(1)?;
            self.wait(self.style.dbl_gap)?;
            self.left_click(1)?;
            self.wait(self.style.dbl_after)?;
        }
        Ok(())
    }
    /// Moves relatively in `±126` segments with `move_step` delays.
    pub fn move_r(&self, dx: i32, dy: i32) -> MsdkResult<()> {
        for (sx, sy) in segment_move_delta(dx, dy) {
            self.dev.move_r(i32::from(sx), i32::from(sy))?;
            self.wait(self.style.move_step)?;
        }
        Ok(())
    }
    /// Scrolls the wheel step-by-step with `wheel_step` delays.
    pub fn wheel(&self, delta: i32) -> MsdkResult<()> {
        let steps = delta.clamp(-127, 127);
        let step = if steps >= 0 { 1 } else { -1 };
        for _ in 0..steps.abs() {
            self.dev.mouse_wheel(step)?;
            self.wait(self.style.wheel_step)?;
        }
        Ok(())
    }
    /// Types an ASCII string with CapsLock-aware shift handling and `char_gap` delays.
    pub fn type_str(&self, s: &str) -> MsdkResult<()> {
        let caps = self.dev.caps_lock_led()?;
        for ch in s.chars().filter(char::is_ascii) {
            self.type_ascii_byte(ch as u8, caps)?;
        }
        Ok(())
    }
    fn type_ascii_byte(&self, c: u8, caps: bool) -> MsdkResult<()> {
        let (Some(vk), table_shift) = ascii_key(c) else {
            return Ok(());
        };
        let need_shift = match c {
            b'a'..=b'z' => caps,
            b'A'..=b'Z' => !caps,
            _ => table_shift,
        };
        if need_shift {
            self.dev.key_down_hid(0xE1)?;
        }
        self.key_press(Vk(vk), 1)?;
        if need_shift {
            self.dev.key_up_hid(0xE1)?;
        }
        self.wait(self.style.char_gap)
    }
}

impl Device {
    /// Returns a [`Humanizer`] using [`HumanStyle::vendor_dll`] pacing.
    pub const fn humanized(&self) -> Humanizer<'_> {
        Humanizer::vendor(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn style_presets() {
        let s = HumanStyle::vendor_dll();
        assert_eq!(
            (s.key_tap, s.click_gap, s.wheel_step),
            ((50, 80), (500, 900), (20, 35))
        );
        assert_eq!(HumanStyle::none().key_tap, (0, 0));
    }
}
