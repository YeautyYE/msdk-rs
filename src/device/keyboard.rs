//! Keyboard state machine (6KRO + modifiers), VK/HID APIs, hotkeys, and string typing.

use super::Device;
use crate::error::MsdkResult;
use crate::keys::{Hotkey, Key, Vk};
use crate::protocol::{self, KeyboardReport};
use crate::{vk_to_hid, MsdkError};

const MODIFIER_LSHIFT: u8 = 0xE1;
const MOD_USAGE: [u8; 4] = [0xE0, 0xE1, 0xE2, 0xE3];

/// Local 6KRO keyboard state restricting modifiers to `0xE0..=0xE7` and ignoring `0` / `>= 0xE8`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KeyboardState {
    modifier: u8,
    usages: [u8; 6],
    len: u8,
}

impl KeyboardState {
    /// Returns the modifier bitmask (`bit0=LCtrl..bit7=RGui`).
    #[inline]
    pub const fn modifier(&self) -> u8 {
        self.modifier
    }
    /// Returns the 6-slot non-modifier usage array (compact prefix of length [`Self::len`]).
    #[inline]
    pub const fn usages(&self) -> [u8; 6] {
        self.usages
    }
    /// Returns the number of active non-modifier keys (`0..=6`).
    #[inline]
    pub const fn len(&self) -> usize {
        self.len as usize
    }
    /// Returns `true` when no modifiers or regular keys are held.
    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.modifier == 0 && self.len == 0
    }

    /// Returns `true` if `usage` is currently pressed (`0` and `>= 0xE8` always return `false`).
    #[inline]
    pub fn contains(&self, usage: u8) -> bool {
        if (0xE0..=0xE7).contains(&usage) {
            return self.modifier & (1 << (usage - 0xE0)) != 0;
        }
        usage != 0 && usage < 0xE0 && self.usages.iter().take(self.len()).any(|&u| u == usage)
    }

    /// Adds `usage` if valid (`0` and `>= 0xE8` ignored; regular keys cap at 6 unique slots).
    #[inline]
    pub fn add(&mut self, usage: u8) {
        if (0xE0..=0xE7).contains(&usage) {
            self.modifier |= 1 << (usage - 0xE0);
            return;
        }
        if usage == 0 || usage >= 0xE0 || self.len >= 6 || self.contains(usage) {
            return;
        }
        if let Some(slot) = self.usages.get_mut(self.len as usize) {
            *slot = usage;
            self.len += 1;
        }
    }

    /// Removes `usage` if present and returns [`Self::is_empty`].
    #[inline]
    pub fn remove(&mut self, usage: u8) -> bool {
        if (0xE0..=0xE7).contains(&usage) {
            self.modifier &= !(1 << (usage - 0xE0));
            return self.is_empty();
        }
        if usage == 0 || usage >= 0xE0 {
            return self.is_empty();
        }
        let n = self.len();
        let Some(i) = self.usages.iter().take(n).position(|&u| u == usage) else {
            return self.is_empty();
        };
        self.usages.copy_within(i + 1..n, i);
        self.len -= 1;
        if let Some(tail) = self.usages.get_mut(self.len as usize) {
            *tail = 0;
        }
        self.is_empty()
    }
}

const ASCII_TABLE: [(u8, bool); 128] = {
    let mut t = [(0u8, false); 128];
    let mut c = b'a';
    while c <= b'z' {
        t[c as usize] = (c - 0x20, false);
        c += 1;
    }
    let mut c = b'A';
    while c <= b'Z' {
        t[c as usize] = (c, true);
        c += 1;
    }
    let mut c = b'0';
    while c <= b'9' {
        t[c as usize] = (c, false);
        c += 1;
    }
    const P: [(u8, u8, bool); 34] = [
        (b' ', 0x20, false),
        (b'\t', 0x09, false),
        (b'-', 0xBD, false),
        (b'=', 0xBB, false),
        (b'[', 0xDB, false),
        (b']', 0xDD, false),
        (b'\\', 0xDC, false),
        (b';', 0xBA, false),
        (b'\'', 0xDE, false),
        (b'`', 0xC0, false),
        (b',', 0xBC, false),
        (b'.', 0xBE, false),
        (b'/', 0xBF, false),
        (b'!', 0x31, true),
        (b'@', 0x32, true),
        (b'#', 0x33, true),
        (b'$', 0x34, true),
        (b'%', 0x35, true),
        (b'^', 0x36, true),
        (b'&', 0x37, true),
        (b'*', 0x38, true),
        (b'(', 0x39, true),
        (b')', 0x30, true),
        (b'_', 0xBD, true),
        (b'+', 0xBB, true),
        (b'{', 0xDB, true),
        (b'}', 0xDD, true),
        (b'|', 0xDC, true),
        (b':', 0xBA, true),
        (b'"', 0xDE, true),
        (b'~', 0xC0, true),
        (b'<', 0xBC, true),
        (b'>', 0xBE, true),
        (b'?', 0xBF, true),
    ];
    let mut i = 0;
    while i < P.len() {
        let (ch, vk, sh) = P[i];
        t[ch as usize] = (vk, sh);
        i += 1;
    }
    t
};

/// O(1) branchless ASCII byte → `(Option<vk>, needs_shift)` mapping.
#[inline]
pub const fn ascii_key(c: u8) -> (Option<u8>, bool) {
    if c >= 128 {
        return (None, false);
    }
    let (vk, shift) = ASCII_TABLE[c as usize];
    if vk == 0 {
        (None, false)
    } else {
        (Some(vk), shift)
    }
}

impl Device {
    #[inline]
    fn send_keyboard(&self, st: KeyboardState, release: bool) -> MsdkResult<()> {
        let mut frame = [0u8; 65];
        if release {
            protocol::release_keys(&mut frame);
        } else {
            KeyboardReport {
                modifier: st.modifier,
                usages: st.usages,
            }
            .write_to(&mut frame);
        }
        self.transact(&frame)?;
        Ok(())
    }

    fn key_up_usage(&self, usage: u8) -> MsdkResult<()> {
        let mut s = self.lock();
        if usage != 0 && !s.keyboard.contains(usage) {
            return Ok(());
        }
        let empty = s.keyboard.remove(usage);
        let st = s.keyboard;
        drop(s);
        self.send_keyboard(st, empty)
    }

    /// `M_KeyDown2`: presses a virtual key.
    pub fn key_down(&self, vk: Vk) -> MsdkResult<()> {
        let usage = vk_to_hid(vk.0);
        if usage == 0 {
            return Err(MsdkError::api("M_KeyDown2(按键无 HID 映射)", -1));
        }
        self.key_down_hid(usage)
    }
    /// `M_KeyUp2`: releases a virtual key (zero frames if not held).
    pub fn key_up(&self, vk: Vk) -> MsdkResult<()> {
        self.key_up_usage(vk_to_hid(vk.0))
    }
    /// `M_KeyPress2`: taps a virtual key `n` times.
    pub fn key_press(&self, vk: Vk, n: u32) -> MsdkResult<()> {
        for _ in 0..n {
            self.key_down(vk)?;
            self.key_up(vk)?;
        }
        Ok(())
    }
    /// `M_KeyState2`: returns local pressed state for a virtual key.
    pub fn key_state(&self, vk: Vk) -> MsdkResult<bool> {
        Ok(self.lock().keyboard.contains(vk_to_hid(vk.0)))
    }
    /// `M_KeyDown`: presses a raw HID usage.
    pub fn key_down_hid(&self, usage: u8) -> MsdkResult<()> {
        let mut s = self.lock();
        s.keyboard.add(usage);
        let st = s.keyboard;
        drop(s);
        self.send_keyboard(st, false)
    }
    /// `M_KeyUp`: releases a raw HID usage (zero frames if not held).
    pub fn key_up_hid(&self, usage: u8) -> MsdkResult<()> {
        self.key_up_usage(usage)
    }
    /// `M_KeyPress`: taps a raw HID usage `n` times.
    pub fn key_press_hid(&self, usage: u8, n: u32) -> MsdkResult<()> {
        for _ in 0..n {
            self.key_down_hid(usage)?;
            self.key_up_hid(usage)?;
        }
        Ok(())
    }
    /// `M_KeyState`: returns local pressed state for a raw HID usage.
    pub fn key_state_hid(&self, usage: u8) -> MsdkResult<bool> {
        Ok(self.lock().keyboard.contains(usage))
    }
    /// `M_ReleaseAllKey`: releases all held keys (zero frames if idle).
    pub fn release_all_key(&self) -> MsdkResult<()> {
        let mut s = self.lock();
        if s.keyboard.is_empty() {
            return Ok(());
        }
        s.keyboard = KeyboardState::default();
        drop(s);
        self.send_keyboard(KeyboardState::default(), true)
    }
    /// Presses all `keys` in order and releases them in reverse order.
    pub fn press_keys(&self, keys: &[Key]) -> MsdkResult<()> {
        for &k in keys {
            self.key_down(Vk::from(k))?;
        }
        for &k in keys.iter().rev() {
            self.key_up(Vk::from(k))?;
        }
        Ok(())
    }
    /// Triggers a parsed [`Hotkey`]: modifiers down → primary tap → modifiers up in reverse.
    pub fn press_hotkey(&self, hotkey: &Hotkey) -> MsdkResult<()> {
        self.set_hotkey_mods(hotkey.modifiers, false)?;
        self.key_press(Vk::from(hotkey.key), 1)?;
        self.set_hotkey_mods(hotkey.modifiers, true)
    }
    fn set_hotkey_mods(&self, mods: u8, release: bool) -> MsdkResult<()> {
        let iter: [usize; 4] = if release { [3, 2, 1, 0] } else { [0, 1, 2, 3] };
        for bit in iter.into_iter().filter(|&b| mods & (1 << b) != 0) {
            self.toggle_mod(MOD_USAGE[bit], release)?;
        }
        Ok(())
    }
    fn toggle_mod(&self, usage: u8, release: bool) -> MsdkResult<()> {
        if release {
            self.key_up_hid(usage)
        } else {
            self.key_down_hid(usage)
        }
    }
    /// `M_KeyInputString`: types ASCII characters with CapsLock-aware shift handling.
    pub fn key_input_string_ascii(&self, s: &str) -> MsdkResult<()> {
        let caps = self.caps_lock_led()?;
        for ch in s.chars() {
            self.type_ascii_char(ch, caps)?;
        }
        Ok(())
    }
    /// `M_KeyInputStringGBK`: types ASCII and full-width `0xA3` ASCII; skips other GBK pairs.
    pub fn key_input_string_gbk(&self, gbk: &[u8]) -> MsdkResult<()> {
        let caps = self.caps_lock_led()?;
        let mut i = 0;
        while let Some(step) = gbk
            .get(i)
            .map(|&b| self.gbk_step(gbk, i, b, caps))
            .transpose()?
            .flatten()
        {
            i += step;
        }
        Ok(())
    }
    fn gbk_step(&self, gbk: &[u8], i: usize, b: u8, caps: bool) -> MsdkResult<Option<usize>> {
        if b < 0x80 {
            self.type_ascii_char(b as char, caps)?;
            return Ok(Some(1));
        }
        let Some(&t) = gbk.get(i + 1) else {
            return Ok(None);
        };
        let is_pair = (0x81..=0xFE).contains(&b) && (0x40..=0xFE).contains(&t);
        if is_pair && b == 0xA3 && (0xA1..=0xFE).contains(&t) {
            self.type_ascii_char((t - 0xA1 + 0x21) as char, caps)?;
        }
        Ok(Some(if is_pair { 2 } else { 1 }))
    }
    /// `M_KeyInputStringUnicode`: types representable ASCII characters and skips the rest.
    pub fn key_input_string_unicode(&self, s: &str) -> MsdkResult<()> {
        self.key_input_string_ascii(s)
    }

    fn type_ascii_char(&self, ch: char, caps: bool) -> MsdkResult<()> {
        if !ch.is_ascii() {
            return Ok(());
        }
        let c = ch as u8;
        let (Some(vk), table_shift) = ascii_key(c) else {
            return Ok(());
        };
        let need_shift = match c {
            b'a'..=b'z' => caps,
            b'A'..=b'Z' => !caps,
            _ => table_shift,
        };
        if need_shift {
            self.key_down_hid(MODIFIER_LSHIFT)?;
        }
        self.key_press(Vk(vk), 1)?;
        if need_shift {
            self.key_up_hid(MODIFIER_LSHIFT)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_and_ascii_lut() {
        let mut k = KeyboardState::default();
        k.add(0);
        k.add(0xE8);
        k.add(0xFF);
        assert!(k.is_empty() && !k.contains(0) && !k.contains(0xE8));
        for u in 0x04..=0x0B {
            k.add(u);
        }
        assert_eq!((k.len(), k.contains(0x0B)), (6, false));
        for u in 0x04..=0x09 {
            k.remove(u);
        }
        assert!(k.is_empty());
        assert_eq!(
            (
                ascii_key(b'a'),
                ascii_key(b'A'),
                ascii_key(b'!'),
                ascii_key(0x80)
            ),
            (
                (Some(0x41), false),
                (Some(0x41), true),
                (Some(0x31), true),
                (None, false)
            )
        );
    }
}
