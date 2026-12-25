//! Key code constants and types: USB HID usages, Windows VKs, [`Key`], [`MouseButton`], [`Hotkey`].
#![expect(missing_docs, reason = "self-documenting keycode constant tables")]

macro_rules! consts_u8 { ($($name:ident = $val:expr),* $(,)?) => { $(pub const $name: u8 = $val;)* }; }

/// USB HID Keyboard/Keypad Page 0x07 usages (`0x32` intentionally omitted per vendor header).
pub mod hid {
    consts_u8! {
        KEYBOARD_A = 4, KEYBOARD_B = 5, KEYBOARD_C = 6, KEYBOARD_D = 7, KEYBOARD_E = 8, KEYBOARD_F = 9,
        KEYBOARD_G = 10, KEYBOARD_H = 11, KEYBOARD_I = 12, KEYBOARD_J = 13, KEYBOARD_K = 14, KEYBOARD_L = 15,
        KEYBOARD_M = 16, KEYBOARD_N = 17, KEYBOARD_O = 18, KEYBOARD_P = 19, KEYBOARD_Q = 20, KEYBOARD_R = 21,
        KEYBOARD_S = 22, KEYBOARD_T = 23, KEYBOARD_U = 24, KEYBOARD_V = 25, KEYBOARD_W = 26, KEYBOARD_X = 27,
        KEYBOARD_Y = 28, KEYBOARD_Z = 29,
        KEYBOARD_1 = 30, KEYBOARD_2 = 31, KEYBOARD_3 = 32, KEYBOARD_4 = 33, KEYBOARD_5 = 34,
        KEYBOARD_6 = 35, KEYBOARD_7 = 36, KEYBOARD_8 = 37, KEYBOARD_9 = 38, KEYBOARD_0 = 39,
        KEYBOARD_ENTER = 40, KEYBOARD_ESCAPE = 41, KEYBOARD_BACKSPACE = 42, KEYBOARD_TAB = 43,
        KEYBOARD_KONG_GE = 44, KEYBOARD_JIAN_HAO = 45, KEYBOARD_DENG_HAO = 46,
        KEYBOARD_ZUO_ZHONG_KUO_HAO = 47, KEYBOARD_YOU_ZHONG_KUO_HAO = 48, KEYBOARD_FAN_XIE_GANG = 49,
        KEYBOARD_FEN_HAO = 51, KEYBOARD_DAN_YIN_HAO = 52, KEYBOARD_BO_LANG_XIAN = 53,
        KEYBOARD_DOU_HAO = 54, KEYBOARD_JU_HAO = 55, KEYBOARD_XIE_GANG_WEN_HAO = 56, KEYBOARD_CAPS_LOCK = 57,
        KEYBOARD_F1 = 58, KEYBOARD_F2 = 59, KEYBOARD_F3 = 60, KEYBOARD_F4 = 61, KEYBOARD_F5 = 62, KEYBOARD_F6 = 63,
        KEYBOARD_F7 = 64, KEYBOARD_F8 = 65, KEYBOARD_F9 = 66, KEYBOARD_F10 = 67, KEYBOARD_F11 = 68, KEYBOARD_F12 = 69,
        KEYBOARD_PRINT_SCREEN = 70, KEYBOARD_SCROLL_LOCK = 71, KEYBOARD_PAUSE = 72, KEYBOARD_INSERT = 73,
        KEYBOARD_HOME = 74, KEYBOARD_PAGE_UP = 75, KEYBOARD_DELETE = 76, KEYBOARD_END = 77, KEYBOARD_PAGE_DOWN = 78,
        KEYBOARD_RIGHT_ARROW = 79, KEYBOARD_LEFT_ARROW = 80, KEYBOARD_DOWN_ARROW = 81, KEYBOARD_UP_ARROW = 82,
        KEYPAD_NUM_LOCK = 83, KEYPAD_CHU_HAO = 84, KEYPAD_CHENG_HAO = 85, KEYPAD_JIAN_HAO = 86,
        KEYPAD_JIA_HAO = 87, KEYPAD_ENTER = 88, KEYPAD_1_AND_END = 89, KEYPAD_2_AND_DOWN_ARROW = 90,
        KEYPAD_3_AND_PAGE_DN = 91, KEYPAD_4_AND_LEFT_ARROW = 92, KEYPAD_5 = 93, KEYPAD_6_AND_RIGHT_ARROW = 94,
        KEYPAD_7_AND_HOME = 95, KEYPAD_8_AND_UP_ARROW = 96, KEYPAD_9_AND_PAGE_UP = 97, KEYPAD_0_AND_INSERT = 98,
        KEYPAD_DIAN_AND_DELETE = 99, KEYBOARD_APPLICATION = 101,
        KEYBOARD_LEFT_CONTROL = 224, KEYBOARD_LEFT_SHIFT = 225, KEYBOARD_LEFT_ALT = 226, KEYBOARD_LEFT_WINDOWS = 227,
        KEYBOARD_RIGHT_CONTROL = 228, KEYBOARD_RIGHT_SHIFT = 229, KEYBOARD_RIGHT_ALT = 230, KEYBOARD_RIGHT_WINDOWS = 231,
    }
}

/// Windows Virtual-Key codes (from `WinUser.h`).
pub mod vk {
    consts_u8! {
        LBUTTON = 0x01, RBUTTON = 0x02, CANCEL = 0x03, MBUTTON = 0x04, XBUTTON1 = 0x05, XBUTTON2 = 0x06,
        BACK = 0x08, TAB = 0x09, CLEAR = 0x0C, RETURN = 0x0D, SHIFT = 0x10, CONTROL = 0x11, MENU = 0x12,
        PAUSE = 0x13, CAPITAL = 0x14, KANA = 0x15, JUNJA = 0x17, FINAL = 0x18, HANJA = 0x19, ESCAPE = 0x1B,
        CONVERT = 0x1C, NONCONVERT = 0x1D, ACCEPT = 0x1E, MODECHANGE = 0x1F, SPACE = 0x20, PRIOR = 0x21,
        NEXT = 0x22, END = 0x23, HOME = 0x24, LEFT = 0x25, UP = 0x26, RIGHT = 0x27, DOWN = 0x28, SELECT = 0x29,
        PRINT = 0x2A, EXECUTE = 0x2B, SNAPSHOT = 0x2C, INSERT = 0x2D, DELETE = 0x2E, HELP = 0x2F,
        _0 = 0x30, _1 = 0x31, _2 = 0x32, _3 = 0x33, _4 = 0x34, _5 = 0x35, _6 = 0x36, _7 = 0x37, _8 = 0x38, _9 = 0x39,
        A = 0x41, B = 0x42, C = 0x43, D = 0x44, E = 0x45, F = 0x46, G = 0x47, H = 0x48, I = 0x49, J = 0x4A,
        K = 0x4B, L = 0x4C, M = 0x4D, N = 0x4E, O = 0x4F, P = 0x50, Q = 0x51, R = 0x52, S = 0x53, T = 0x54,
        U = 0x55, V = 0x56, W = 0x57, X = 0x58, Y = 0x59, Z = 0x5A,
        LWIN = 0x5B, RWIN = 0x5C, APPS = 0x5D, SLEEP = 0x5F,
        NUMPAD0 = 0x60, NUMPAD1 = 0x61, NUMPAD2 = 0x62, NUMPAD3 = 0x63, NUMPAD4 = 0x64,
        NUMPAD5 = 0x65, NUMPAD6 = 0x66, NUMPAD7 = 0x67, NUMPAD8 = 0x68, NUMPAD9 = 0x69,
        MULTIPLY = 0x6A, ADD = 0x6B, SEPARATOR = 0x6C, SUBTRACT = 0x6D, DECIMAL = 0x6E, DIVIDE = 0x6F,
        F1 = 0x70, F2 = 0x71, F3 = 0x72, F4 = 0x73, F5 = 0x74, F6 = 0x75, F7 = 0x76, F8 = 0x77, F9 = 0x78,
        F10 = 0x79, F11 = 0x7A, F12 = 0x7B, F13 = 0x7C, F14 = 0x7D, F15 = 0x7E, F16 = 0x7F, F17 = 0x80,
        F18 = 0x81, F19 = 0x82, F20 = 0x83, F21 = 0x84, F22 = 0x85, F23 = 0x86, F24 = 0x87,
        NUMLOCK = 0x90, SCROLL = 0x91, LSHIFT = 0xA0, RSHIFT = 0xA1, LCONTROL = 0xA2, RCONTROL = 0xA3, LMENU = 0xA4, RMENU = 0xA5,
        BROWSER_BACK = 0xA6, BROWSER_FORWARD = 0xA7, BROWSER_REFRESH = 0xA8, BROWSER_STOP = 0xA9,
        BROWSER_SEARCH = 0xAA, BROWSER_FAVORITES = 0xAB, BROWSER_HOME = 0xAC,
        VOLUME_MUTE = 0xAD, VOLUME_DOWN = 0xAE, VOLUME_UP = 0xAF,
        MEDIA_NEXT_TRACK = 0xB0, MEDIA_PREV_TRACK = 0xB1, MEDIA_STOP = 0xB2, MEDIA_PLAY_PAUSE = 0xB3,
        LAUNCH_MAIL = 0xB4, LAUNCH_MEDIA_SELECT = 0xB5, LAUNCH_APP1 = 0xB6, LAUNCH_APP2 = 0xB7,
        OEM_1 = 0xBA, OEM_PLUS = 0xBB, OEM_COMMA = 0xBC, OEM_MINUS = 0xBD, OEM_PERIOD = 0xBE, OEM_2 = 0xBF,
        OEM_3 = 0xC0, OEM_4 = 0xDB, OEM_5 = 0xDC, OEM_6 = 0xDD, OEM_7 = 0xDE, OEM_8 = 0xDF,
        OEM_AX = 0xE1, OEM_102 = 0xE2, IME_PROCESS = 0xE5, PACKET = 0xE7, ATTN = 0xF6, CRSEL = 0xF7,
        EXSEL = 0xF8, EREOF = 0xF9, PLAY = 0xFA, ZOOM = 0xFB, NONAME = 0xFC, PA1 = 0xFD, OEM_CLEAR = 0xFE,
    }
}

/// Wrapper around a raw Windows virtual-key code (`0x00..=0xFE`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Vk(pub u8);
impl std::fmt::Display for Vk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "0x{:02X}", self.0)
    }
}
impl From<Key> for Vk {
    fn from(k: Key) -> Self {
        Self(k.vk())
    }
}
impl From<u8> for Vk {
    fn from(v: u8) -> Self {
        Self(v)
    }
}

macro_rules! define_keys {
    ($($variant:ident => ($name:literal, $label:literal, $hid:expr, $vk:expr)),* $(,)?) => {
        /// Common keyboard keys with stable names, labels, HID usages, and VKs.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum Key { $($variant,)* }
        impl Key {
            pub const ALL: &'static [Key] = &[$(Key::$variant,)*];
            pub const fn name(self) -> &'static str { match self { $(Key::$variant => $name,)* } }
            pub const fn label(self) -> &'static str { match self { $(Key::$variant => $label,)* } }
            pub const fn hid_usage(self) -> u8 { match self { $(Key::$variant => $hid,)* } }
            pub const fn vk(self) -> u8 { match self { $(Key::$variant => $vk,)* } }
            pub fn from_name(name: &str) -> Option<Key> { match name { $($name => Some(Key::$variant),)* _ => None } }
        }
    };
}

define_keys! {
    A => ("A", "A", 0x04, 0x41), B => ("B", "B", 0x05, 0x42), C => ("C", "C", 0x06, 0x43),
    D => ("D", "D", 0x07, 0x44), E => ("E", "E", 0x08, 0x45), F => ("F", "F", 0x09, 0x46),
    G => ("G", "G", 0x0A, 0x47), H => ("H", "H", 0x0B, 0x48), I => ("I", "I", 0x0C, 0x49),
    J => ("J", "J", 0x0D, 0x4A), K => ("K", "K", 0x0E, 0x4B), L => ("L", "L", 0x0F, 0x4C),
    M => ("M", "M", 0x10, 0x4D), N => ("N", "N", 0x11, 0x4E), O => ("O", "O", 0x12, 0x4F),
    P => ("P", "P", 0x13, 0x50), Q => ("Q", "Q", 0x14, 0x51), R => ("R", "R", 0x15, 0x52),
    S => ("S", "S", 0x16, 0x53), T => ("T", "T", 0x17, 0x54), U => ("U", "U", 0x18, 0x55),
    V => ("V", "V", 0x19, 0x56), W => ("W", "W", 0x1A, 0x57), X => ("X", "X", 0x1B, 0x58),
    Y => ("Y", "Y", 0x1C, 0x59), Z => ("Z", "Z", 0x1D, 0x5A),
    Num1 => ("1", "1", 0x1E, 0x31), Num2 => ("2", "2", 0x1F, 0x32), Num3 => ("3", "3", 0x20, 0x33),
    Num4 => ("4", "4", 0x21, 0x34), Num5 => ("5", "5", 0x22, 0x35), Num6 => ("6", "6", 0x23, 0x36),
    Num7 => ("7", "7", 0x24, 0x37), Num8 => ("8", "8", 0x25, 0x38), Num9 => ("9", "9", 0x26, 0x39),
    Num0 => ("0", "0", 0x27, 0x30),
    Enter => ("Enter", "回车", 0x28, 0x0D), Escape => ("Escape", "Esc", 0x29, 0x1B),
    Backspace => ("Backspace", "退格", 0x2A, 0x08), Tab => ("Tab", "Tab", 0x2B, 0x09),
    Space => ("Space", "空格", 0x2C, 0x20), Minus => ("Minus", "-", 0x2D, 0xBD),
    Equal => ("Equal", "=", 0x2E, 0xBB), LeftBracket => ("LeftBracket", "[", 0x2F, 0xDB),
    RightBracket => ("RightBracket", "]", 0x30, 0xDD), Backslash => ("Backslash", "\\", 0x31, 0xDC),
    Semicolon => ("Semicolon", ";", 0x33, 0xBA), Quote => ("Quote", "'", 0x34, 0xDE),
    Grave => ("Grave", "`", 0x35, 0xC0), Comma => ("Comma", ",", 0x36, 0xBC),
    Period => ("Period", ".", 0x37, 0xBE), Slash => ("Slash", "/", 0x38, 0xBF),
    F1 => ("F1", "F1", 0x3A, 0x70), F2 => ("F2", "F2", 0x3B, 0x71), F3 => ("F3", "F3", 0x3C, 0x72),
    F4 => ("F4", "F4", 0x3D, 0x73), F5 => ("F5", "F5", 0x3E, 0x74), F6 => ("F6", "F6", 0x3F, 0x75),
    F7 => ("F7", "F7", 0x40, 0x76), F8 => ("F8", "F8", 0x41, 0x77), F9 => ("F9", "F9", 0x42, 0x78),
    F10 => ("F10", "F10", 0x43, 0x79), F11 => ("F11", "F11", 0x44, 0x7A), F12 => ("F12", "F12", 0x45, 0x7B),
    Insert => ("Insert", "Insert", 0x49, 0x2D), Home => ("Home", "Home", 0x4A, 0x24),
    PageUp => ("PageUp", "PageUp", 0x4B, 0x21), Delete => ("Delete", "Delete", 0x4C, 0x2E),
    End => ("End", "End", 0x4D, 0x23), PageDown => ("PageDown", "PageDown", 0x4E, 0x22),
    Right => ("Right", "→", 0x4F, 0x27), Left => ("Left", "←", 0x50, 0x25),
    Down => ("Down", "↓", 0x51, 0x28), Up => ("Up", "↑", 0x52, 0x26),
    Ctrl => ("Ctrl", "Ctrl", 0xE0, 0xA2), Shift => ("Shift", "Shift", 0xE1, 0xA0),
    Alt => ("Alt", "Alt", 0xE2, 0xA4), RightCtrl => ("RightCtrl", "右Ctrl", 0xE4, 0xA3),
    RightShift => ("RightShift", "右Shift", 0xE5, 0xA1), RightAlt => ("RightAlt", "右Alt", 0xE6, 0xA5),
}
impl std::fmt::Display for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// Mouse buttons (`code`: 1=left, 2=right, 3=middle).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}
impl MouseButton {
    pub const fn code(self) -> u8 {
        match self {
            Self::Left => 1,
            Self::Right => 2,
            Self::Middle => 3,
        }
    }
}

/// Modifier mask + primary key combination parsed by [`Hotkey::parse`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Hotkey {
    pub modifiers: u8,
    pub key: Key,
}

impl Hotkey {
    pub const MOD_CTRL: u8 = 1 << 0;
    pub const MOD_SHIFT: u8 = 1 << 1;
    pub const MOD_ALT: u8 = 1 << 2;
    pub const MOD_WIN: u8 = 1 << 3;

    /// Parses `"Ctrl+Shift+Esc"` without heap allocation (case-insensitive, `+`-delimited).
    pub fn parse(s: &str) -> Option<Self> {
        let (mut modifiers, mut key) = (0u8, None);
        for raw in s.split('+').map(str::trim).filter(|p| !p.is_empty()) {
            apply_hotkey_token(raw, &mut modifiers, &mut key)?;
        }
        key.map(|k| Self { modifiers, key: k })
    }

    pub const fn has_ctrl(self) -> bool {
        self.modifiers & Self::MOD_CTRL != 0
    }
    pub const fn has_shift(self) -> bool {
        self.modifiers & Self::MOD_SHIFT != 0
    }
    pub const fn has_alt(self) -> bool {
        self.modifiers & Self::MOD_ALT != 0
    }
    pub const fn has_win(self) -> bool {
        self.modifiers & Self::MOD_WIN != 0
    }

    pub fn describe(self) -> String {
        let mut out = String::new();
        for (bit, name) in [
            (Self::MOD_CTRL, "Ctrl"),
            (Self::MOD_SHIFT, "Shift"),
            (Self::MOD_ALT, "Alt"),
            (Self::MOD_WIN, "Win"),
        ] {
            push_if_set(&mut out, self.modifiers & bit != 0, name);
        }
        push_if_set(&mut out, true, self.key.name());
        out
    }
}
impl std::fmt::Display for Hotkey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.describe())
    }
}

fn push_if_set(out: &mut String, on: bool, name: &str) {
    if !on {
        return;
    }
    if !out.is_empty() {
        out.push('+');
    }
    out.push_str(name);
}

fn apply_hotkey_token(raw: &str, modifiers: &mut u8, key: &mut Option<Key>) -> Option<()> {
    if !raw.is_ascii() || raw.len() > 16 {
        return None;
    }
    let mut buf = [0u8; 16];
    for (d, &b) in buf.iter_mut().zip(raw.as_bytes()) {
        *d = b.to_ascii_lowercase();
    }
    let lower = &buf[..raw.len()];
    if let Some(bit) = modifier_bit(lower) {
        *modifiers |= bit;
        return Some(());
    }
    if key.is_some() {
        return None;
    }
    *key = Some(key_from_token(raw, lower)?);
    Some(())
}

fn modifier_bit(lower: &[u8]) -> Option<u8> {
    match lower {
        b"ctrl" | b"control" | b"lctrl" | b"lcontrol" => Some(Hotkey::MOD_CTRL),
        b"shift" | b"lshift" => Some(Hotkey::MOD_SHIFT),
        b"alt" | b"lalt" | b"lmenu" => Some(Hotkey::MOD_ALT),
        b"win" | b"meta" | b"super" | b"lwin" | b"lgui" => Some(Hotkey::MOD_WIN),
        _ => None,
    }
}

fn key_from_token(raw: &str, lower: &[u8]) -> Option<Key> {
    Key::from_name(raw).or(match lower {
        b"esc" => Some(Key::Escape),
        b"enter" | b"return" => Some(Key::Enter),
        b"del" | b"delete" => Some(Key::Delete),
        b"ins" | b"insert" => Some(Key::Insert),
        b"pgup" => Some(Key::PageUp),
        b"pgdn" => Some(Key::PageDown),
        b"backspace" | b"bspace" => Some(Key::Backspace),
        b"space" | b"spc" => Some(Key::Space),
        b"tab" => Some(Key::Tab),
        b"left" => Some(Key::Left),
        b"right" => Some(Key::Right),
        b"up" => Some(Key::Up),
        b"down" => Some(Key::Down),
        b"home" => Some(Key::Home),
        b"end" => Some(Key::End),
        b"minus" | b"hyphen" => Some(Key::Minus),
        b"equal" | b"equals" | b"plus" => Some(Key::Equal),
        b"lbracket" | b"[" => Some(Key::LeftBracket),
        b"rbracket" | b"]" => Some(Key::RightBracket),
        b"backslash" | b"\\" => Some(Key::Backslash),
        b"semicolon" | b";" => Some(Key::Semicolon),
        b"quote" | b"'" => Some(Key::Quote),
        b"grave" | b"`" => Some(Key::Grave),
        b"comma" | b"," => Some(Key::Comma),
        b"period" | b"." => Some(Key::Period),
        b"slash" | b"/" => Some(Key::Slash),
        _ => None,
    })
}

/// `M_SetParam` delay parameter indices.
pub mod param {
    pub const KEY_TAP_DELAY: i32 = 0;
    pub const MULTI_KEY_DELAY: i32 = 2;
    pub const MOUSE_TAP_DELAY: i32 = 8;
    pub const MULTI_MOUSE_DELAY: i32 = 10;
    pub const MOUSE_DOUBLE_DELAY: i32 = 12;
    pub const MULTI_MOUSE_DOUBLE_DELAY: i32 = 14;
    pub const MOVE_SEGMENT_DELAY: i32 = 20;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn keys_and_hotkeys() {
        let (mut names, mut usages, mut vks) = (HashSet::new(), HashSet::new(), HashSet::new());
        for &k in Key::ALL {
            assert!(names.insert(k.name()) && usages.insert(k.hid_usage()) && vks.insert(k.vk()));
            assert_eq!(Key::from_name(k.name()), Some(k));
        }
        assert_eq!(
            (
                hid::KEYBOARD_A,
                hid::KEYBOARD_FEN_HAO,
                vk::LCONTROL,
                MouseButton::Middle.code()
            ),
            (4, 51, 0xA2, 3)
        );
        assert_eq!(
            Hotkey::parse("Ctrl+Shift+Esc").unwrap().describe(),
            "Ctrl+Shift+Escape"
        );
        assert!(Hotkey::parse("win+R").unwrap().has_win());
        assert!(
            Hotkey::parse("A+B").is_none()
                && Hotkey::parse("++").is_none()
                && Hotkey::parse("ctrl+nosuchkey").is_none()
        );
        assert_eq!(Vk(0xA2).to_string(), "0xA2");
    }
}
