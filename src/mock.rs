//! Cross-platform in-memory firmware simulator (`feature = "mock"`).

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use crate::hid::{HidError, HidTransport, FEATURE_REPORT_LEN};

/// Simulated master VID for a customized dual-head test box (not the factory default `0xC216`).
pub const VID: u16 = 0xC103;
/// Simulated master PID for the test fixture (factory defaults: `0x0102` dual-head, `0x0301` single-head).
pub const PID: u16 = 0x0103;
/// Simulated slave VID for the test fixture (not the factory default `0xC216`).
pub const SLAVE_VID: u16 = 0xC203;
/// Simulated slave PID for the test fixture (factory default: `0x0209`).
pub const SLAVE_PID: u16 = 0x0203;
/// Mock firmware version.
pub const VERSION: u16 = 0x7407;
/// Mock serial number.
pub const SERIAL: &[u8] = b"A286791";
/// Synthetic HID device path exposed by mock enumeration.
pub const MOCK_PATH: &str = r"\\?\hid#vid_c103&pid_0103#mock";

/// Auth response XOR mask matching protocol decoding.
pub const AUTH_MASK: [u8; 19] = [
    0x19, 0x01, 0x41, 0x20, 0x01, 0x01, 0x19, 0x20, 0x4B, 0x43, 0x46, 0x41, 0x52, 0x55, 0x44, 0x41,
    0x49, 0x47, 0x00,
];

const ACK_KEYMOUSE: [u8; 65] = {
    let mut r = [0u8; 65];
    r[4] = 0x02;
    r[6] = 0x01;
    r
};

fn info_block() -> [u8; 65] {
    const PAYLOAD: [u8; 28] = [
        0xFF, 0x20, 0x03, 0x08, 0x16, 0xC2, 0x02, 0x01, 0x10, 0x91, 0x1F, 0xA3, 0x52, 0x8D, 0x19,
        0x46, 0x41, 0x32, 0x38, 0x36, 0x37, 0x39, 0x31, 0x13, 0x28, 0x17, 0x00, 0x01,
    ];
    let mut r = [0u8; 65];
    r[1] = 0xFF;
    r[4] = 0x1C;
    r[5..33].copy_from_slice(&PAYLOAD);
    r
}

fn echo_frame(frame: &[u8; 65]) -> [u8; 65] {
    let mut r = [0u8; 65];
    r[1] = 0xFF;
    r[4] = frame[4];
    let n = usize::from(frame[4]).min(60);
    if let (Some(dst), Some(src)) = (r.get_mut(5..5 + n), frame.get(5..5 + n)) {
        dst.copy_from_slice(src);
    }
    r
}

/// In-memory simulation of the master-head firmware.
#[derive(Debug)]
pub struct Firmware {
    /// Absolute mode flag (`0x21` master flag `0xFF`).
    pub abs_enabled: bool,
    /// LED bitmask: bit0=Num, bit1=Caps, bit2=Scroll.
    pub leds: u8,
    /// Simulated cursor coordinates.
    pub cursor: (u32, u32),
    /// Recorded `SetFeature` frames when `record_frames` is enabled.
    pub frames: Vec<[u8; 65]>,
    /// Whether incoming `SetFeature` frames are appended to [`Self::frames`].
    pub record_frames: bool,
    /// `true` = 34-byte modifiable table, `false` = 32-byte non-modifiable table.
    pub mdy_supported: bool,
    /// Master product name updated by `SetProdStr`.
    pub prod_name_m: String,
    /// Slave product name updated by `SetProdStr`.
    pub prod_name_s: String,
    pending: [u8; 65],
    cc_count: u32,
    master_flag: u8,
    slave_flag: u8,
    master_vid: u16,
    master_pid: u16,
    slave_vid: u16,
    slave_pid: u16,
}

impl Default for Firmware {
    fn default() -> Self {
        Self::new()
    }
}

impl Firmware {
    /// Constructs a fresh firmware modeling a customized modifiable dual-head test box (`C103/0103` + `C203/0203`).
    pub fn new() -> Self {
        Self {
            abs_enabled: false,
            leds: 0,
            cursor: (0, 0),
            frames: Vec::new(),
            record_frames: true,
            pending: [0u8; 65],
            cc_count: 0,
            master_flag: 0x01,
            slave_flag: 0x01,
            mdy_supported: true,
            master_vid: VID,
            master_pid: PID,
            slave_vid: SLAVE_VID,
            slave_pid: SLAVE_PID,
            prod_name_m: "键鼠V6.4 USB输入设备".to_owned(),
            prod_name_s: "USB Composite device".to_owned(),
        }
    }
    /// Toggles 34B (modifiable) vs 32B (non-modifiable) device-table responses.
    pub fn set_mdy_supported(&mut self, on: bool) {
        self.mdy_supported = on;
    }
    /// Returns `(master_vid, master_pid, slave_vid, slave_pid)`.
    pub fn vid_pid(&self) -> (u16, u16, u16, u16) {
        (
            self.master_vid,
            self.master_pid,
            self.slave_vid,
            self.slave_pid,
        )
    }
    /// Returns `(master_flag, slave_flag)`.
    pub fn flags(&self) -> (u8, u8) {
        (self.master_flag, self.slave_flag)
    }
    /// Injects `n` consecutive `0xCC` busy responses.
    pub fn inject_busy(&mut self, n: u32) {
        self.cc_count = n;
    }
    /// Clears recorded frames.
    pub fn clear_frames(&mut self) {
        self.frames.clear();
    }
    /// Overrides the next `GetFeature` response buffer.
    pub fn set_pending(&mut self, resp: [u8; 65]) {
        self.pending = resp;
    }

    fn table_query(&self) -> [u8; 65] {
        let len = if self.mdy_supported { 34 } else { 32 };
        let mut p = [0xFFu8; 34];
        p[0] = 0x01;
        p[1..3].copy_from_slice(&self.master_vid.to_le_bytes());
        p[3..5].copy_from_slice(&self.master_pid.to_le_bytes());
        p[5] = self.master_flag;
        p[16] = 0x01;
        p[17..19].copy_from_slice(&self.slave_vid.to_le_bytes());
        p[19..21].copy_from_slice(&self.slave_pid.to_le_bytes());
        p[21] = self.slave_flag;
        p[32] = 0x00;
        p[33] = 0x01;
        let mut r = [0u8; 65];
        r[1] = 0xFF;
        r[4] = len as u8;
        if let Some(dst) = r.get_mut(5..5 + len) {
            dst.copy_from_slice(&p[..len]);
        }
        r
    }

    /// Processes a 65-byte `SetFeature` frame and stages its response.
    pub fn set_feature(&mut self, frame: &[u8; 65]) {
        if self.record_frames {
            self.frames.push(*frame);
        }
        self.pending = match frame[1] {
            0x00 => self.handle_keymouse(frame[4], frame.get(5..).unwrap_or_default()), // fallback-ok: fixed 65B array
            0xFF => self.handle_config(frame),
            0x01 => {
                let mut r = [0u8; 65];
                r[1] = 0x01;
                r[4] = 0x03;
                r[5] = self.leds;
                r[7] = 0x01;
                r
            }
            _ => ACK_KEYMOUSE,
        };
    }

    /// Returns the next `GetFeature` response (`0xCC` while busy injection is active).
    pub fn get_feature(&mut self) -> [u8; 65] {
        if self.cc_count > 0 {
            self.cc_count -= 1;
            let mut busy = [0u8; 65];
            busy[2] = 0xCC;
            return busy;
        }
        self.pending
    }

    fn handle_keymouse(&mut self, n: u8, p: &[u8]) -> [u8; 65] {
        match n {
            4 => self.apply_leds(p.get(3..9).unwrap_or(&[])), // fallback-ok: short report carries no key usages
            5 => self.apply_rel_mouse(p),
            7 => self.apply_abs_mouse(p),
            _ => {}
        }
        ACK_KEYMOUSE
    }
    fn apply_leds(&mut self, usages: &[u8]) {
        for &u in usages {
            self.leds ^= match u {
                0x53 => 1,
                0x39 => 2,
                0x47 => 4,
                _ => 0,
            };
        }
    }
    fn apply_rel_mouse(&mut self, p: &[u8]) {
        let dx = i64::from(p.get(2).copied().unwrap_or(0) as i8);
        let dy = i64::from(p.get(3).copied().unwrap_or(0) as i8);
        self.cursor = (
            (i64::from(self.cursor.0) + dx).max(0) as u32,
            (i64::from(self.cursor.1) + dy).max(0) as u32,
        );
    }
    fn apply_abs_mouse(&mut self, p: &[u8]) {
        let Some(xy) = p.get(2..6) else { return };
        self.cursor = (
            u32::from(u16::from_le_bytes([xy[0], xy[1]])),
            u32::from(u16::from_le_bytes([xy[2], xy[3]])),
        );
    }

    fn apply_master_cfg(&mut self, p: &[u8]) {
        let Some(s) = p.get(..22) else { return };
        (self.master_flag, self.slave_flag, self.abs_enabled) = (s[5], s[21], s[5] == 0xFF);
        self.master_vid = u16::from_le_bytes([s[1], s[2]]);
        self.master_pid = u16::from_le_bytes([s[3], s[4]]);
        self.slave_vid = u16::from_le_bytes([s[17], s[18]]);
        self.slave_pid = u16::from_le_bytes([s[19], s[20]]);
    }
    fn apply_slave_cfg(&mut self, p: &[u8]) {
        let Some(s) = p.get(..6) else { return };
        self.slave_flag = s[5];
        self.slave_vid = u16::from_le_bytes([s[1], s[2]]);
        self.slave_pid = u16::from_le_bytes([s[3], s[4]]);
    }

    fn handle_config(&mut self, frame: &[u8; 65]) -> [u8; 65] {
        let Some(p) = frame.get(5..65) else {
            return ACK_KEYMOUSE;
        };
        match frame[4] {
            0x01 if p.first() == Some(&0x55) => info_block(),
            0x0A => auth_resp(p),
            0x02 => self.table_query(),
            0x21 => {
                self.apply_master_cfg(p);
                self.table_query()
            }
            0x22 => {
                self.apply_slave_cfg(p);
                self.table_query()
            }
            0x23 => {
                self.prod_name_m = decode_spaced_name(p);
                echo_frame(frame)
            }
            0x24 => {
                self.prod_name_s = decode_spaced_name(p);
                slave_name_echo(frame)
            }
            0x28 | 0x34 => echo_frame(frame),
            _ => ACK_KEYMOUSE,
        }
    }
}

fn slave_name_echo(frame: &[u8; 65]) -> [u8; 65] {
    let mut r = [0u8; 65];
    r[1] = 0xFF;
    r[4] = 37;
    r[5] = 0x04;
    if let Some(src) = frame.get(5..41) {
        r[6..42].copy_from_slice(src);
    }
    r
}

fn auth_resp(p: &[u8]) -> [u8; 65] {
    let bl = p.get(1).copied().unwrap_or(0) ^ p.get(2).copied().unwrap_or(0);
    const OUT: [u8; 19] = [
        b'B', b'C', 0, b'S', b'A', 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ];
    let mut r = [0u8; 65];
    r[1] = 0xFF;
    r[4] = 0x13;
    for (i, (&o, &m)) in OUT.iter().zip(AUTH_MASK.iter()).enumerate() {
        r[5 + i] = o ^ m ^ bl;
    }
    r
}

fn decode_spaced_name(p: &[u8]) -> String {
    let mut name = String::new();
    let mut i = 4usize;
    while let Some(&b) = p.get(i) {
        if b == 0 {
            break;
        }
        name.push(b as char);
        i += 2;
    }
    name
}

fn fw_transact(
    fw: &Mutex<Firmware>,
    frame: &[u8; FEATURE_REPORT_LEN],
) -> Result<[u8; FEATURE_REPORT_LEN], HidError> {
    let mut g = fw.lock().unwrap_or_else(|e| e.into_inner());
    g.set_feature(frame);
    Ok(g.get_feature())
}

fn fw_cursor(fw: &Mutex<Firmware>) -> Result<(i32, i32), HidError> {
    let (x, y) = fw.lock().unwrap_or_else(|e| e.into_inner()).cursor;
    Ok((x as i32, y as i32))
}

/// Isolated [`HidTransport`] backed by its own [`Firmware`] instance (zero global lock contention).
#[derive(Debug, Clone)]
pub struct MockTransport(Arc<Mutex<Firmware>>);

impl Default for MockTransport {
    fn default() -> Self {
        Self::new()
    }
}
impl MockTransport {
    /// Creates an isolated mock transport with frame recording enabled.
    pub fn new() -> Self {
        Self(Arc::new(Mutex::new(Firmware::new())))
    }
    /// Creates an isolated mock transport with frame recording disabled (for benchmarks).
    pub fn without_recording() -> Self {
        let mut fw = Firmware::new();
        fw.record_frames = false;
        Self(Arc::new(Mutex::new(fw)))
    }
    /// Returns a handle to the underlying firmware mutex.
    pub fn firmware(&self) -> &Arc<Mutex<Firmware>> {
        &self.0
    }
}
impl HidTransport for MockTransport {
    fn transact(
        &self,
        frame: &[u8; FEATURE_REPORT_LEN],
    ) -> Result<[u8; FEATURE_REPORT_LEN], HidError> {
        fw_transact(&self.0, frame)
    }
    fn cursor_pos(&self) -> Result<(i32, i32), HidError> {
        fw_cursor(&self.0)
    }
}

/// [`HidTransport`] adapter bound to the global [`firmware`] singleton.
#[derive(Debug, Default, Clone, Copy)]
pub struct GlobalMockTransport;
impl HidTransport for GlobalMockTransport {
    fn transact(
        &self,
        frame: &[u8; FEATURE_REPORT_LEN],
    ) -> Result<[u8; FEATURE_REPORT_LEN], HidError> {
        fw_transact(firmware(), frame)
    }
    fn cursor_pos(&self) -> Result<(i32, i32), HidError> {
        fw_cursor(firmware())
    }
}

static FIRMWARE: OnceLock<Mutex<Firmware>> = OnceLock::new();
static ENABLED: AtomicU8 = AtomicU8::new(0xFF);

/// Returns the global mock firmware mutex.
pub fn firmware() -> &'static Mutex<Firmware> {
    FIRMWARE.get_or_init(|| Mutex::new(Firmware::new()))
}
/// Resets the global mock firmware state.
pub fn reset() {
    *firmware().lock().unwrap_or_else(|e| e.into_inner()) = Firmware::new();
}
/// Returns whether the mock transport is enabled (`MSDK_RS_MOCK=0` disables it).
pub fn enabled() -> bool {
    match ENABLED.load(Ordering::Relaxed) {
        1 => true,
        0 => false,
        _ => {
            let on = std::env::var("MSDK_RS_MOCK").map_or(true, |v| v != "0");
            ENABLED.store(u8::from(on), Ordering::Relaxed);
            on
        }
    }
}
/// Explicitly toggles the mock transport flag.
pub fn set_enabled(on: bool) {
    ENABLED.store(u8::from(on), Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_and_busy_injection() {
        const EXP: [u8; 28] = [
            0xFF, 0x20, 0x03, 0x08, 0x16, 0xC2, 0x02, 0x01, 0x10, 0x91, 0x1F, 0xA3, 0x52, 0x8D,
            0x19, 0x46, 0x41, 0x32, 0x38, 0x36, 0x37, 0x39, 0x31, 0x13, 0x28, 0x17, 0x00, 0x01,
        ];
        assert_eq!(&info_block()[5..33], &EXP);
        let t = MockTransport::new();
        let mut f = t.firmware().lock().unwrap();
        let mut ch = [0u8; 65];
        ch[1] = 0xFF;
        ch[4] = 0x0A;
        ch[6] = 0x13;
        ch[7] = 0x6E;
        f.set_feature(&ch);
        let r = f.get_feature();
        let out: Vec<u8> = (0..6)
            .map(|i| r[5 + i] ^ AUTH_MASK[i] ^ (0x13 ^ 0x6E))
            .collect();
        assert_eq!(out, b"BC\x00SA\x00");
        f.inject_busy(1);
        assert_eq!(f.get_feature()[2], 0xCC);
        assert_eq!(f.get_feature()[2], 0x00);
    }
}
