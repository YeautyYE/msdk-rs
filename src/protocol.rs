//! Native 65-byte HID feature report protocol (pure, allocation-free encoders and parsers).

use std::fmt;

/// Maximum payload bytes fitting in a 65-byte feature report (`65 - 5`).
pub const MAX_PAYLOAD_LEN: usize = 60;

/// Protocol framing or response-validation error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProtocolError {
    /// Config payload exceeded [`MAX_PAYLOAD_LEN`] bytes.
    PayloadTooLong {
        /// Actual payload length.
        len: usize,
        /// Maximum supported payload length (60).
        max: usize,
    },
    /// Pre-read device table response is not a modifiable 34-byte table (`group=0xFF, len=0x22`).
    InvalidDeviceTable,
}

impl fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PayloadTooLong { len, max } => {
                write!(f, "config payload length {len} exceeds max {max}")
            }
            Self::InvalidDeviceTable => write!(
                f,
                "expected 34-byte modifiable device table (group=0xFF, len=0x22)"
            ),
        }
    }
}
impl std::error::Error for ProtocolError {}

/// Dual-head VID/PID table parsed from an `08 09` query response.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InfoTable {
    /// Master head VID.
    pub master_vid: u16,
    /// Master head PID.
    pub master_pid: u16,
    /// Slave head VID (`0` for single-head).
    pub slave_vid: u16,
    /// Slave head PID (`0` for single-head).
    pub slave_pid: u16,
}

/// Keyboard HID report (`[state, modifier, 0, k1..k6]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct KeyboardReport {
    /// Boot-protocol modifier bitmask (`0xE0..=0xE7`).
    pub modifier: u8,
    /// Non-modifier HID usages (<= 6; zero entries are compacted out on write).
    pub usages: [u8; 6],
}

impl KeyboardReport {
    /// Empty keyboard report.
    #[inline]
    pub const fn empty() -> Self {
        Self {
            modifier: 0,
            usages: [0; 6],
        }
    }
    /// Single-key convenience report (`usage == 0` encodes modifier-only).
    #[inline]
    pub const fn single(modifier: u8, usage: u8) -> Self {
        Self {
            modifier,
            usages: [usage, 0, 0, 0, 0, 0],
        }
    }

    /// Encodes into a 65-byte frame, compacting out zero slots (all zero → `n=1, buf[8]=0`).
    #[inline]
    pub fn write_to(self, buf: &mut [u8; 65]) {
        buf.fill(0);
        let n_eff = write_nonzero_usages(&mut buf[8..14], self.usages).max(1);
        buf[4] = (3 + n_eff) as u8;
        buf[5] = 0x80 | (2 + n_eff) as u8;
        buf[6] = self.modifier;
    }
}

#[inline]
fn write_nonzero_usages(dst: &mut [u8], usages: [u8; 6]) -> usize {
    let mut count = 0usize;
    for u in usages.into_iter().filter(|&x| x != 0) {
        if let Some(slot) = dst.get_mut(count) {
            *slot = u;
            count += 1;
        }
    }
    count
}

/// Releases all pressed keys (`len=1, payload=[0x00]`).
#[inline]
pub fn release_keys(buf: &mut [u8; 65]) {
    buf.fill(0);
    buf[4] = 0x01;
}

/// Relative mouse report (`[0x04, buttons, dx, dy, wheel]`, `len=5`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MouseReport {
    /// Button bitmap: bit0=left, bit1=right, bit2=middle.
    pub buttons: u8,
    /// Relative X delta (`i8`, segments cap at ±126).
    pub dx: i8,
    /// Relative Y delta (`i8`, positive down).
    pub dy: i8,
    /// Wheel delta (`i8`, positive up).
    pub wheel: i8,
}

impl MouseReport {
    /// Left button bit.
    pub const LEFT: u8 = 0x01;
    /// Right button bit.
    pub const RIGHT: u8 = 0x02;
    /// Middle button bit.
    pub const MIDDLE: u8 = 0x04;

    /// Motion-only report clamped to `i8::MIN..=i8::MAX`.
    #[inline]
    pub fn new(dx: i32, dy: i32) -> Self {
        Self {
            buttons: 0,
            dx: dx.clamp(-128, 127) as i8,
            dy: dy.clamp(-128, 127) as i8,
            wheel: 0,
        }
    }

    /// Encodes into a 65-byte frame.
    #[inline]
    pub fn write_to(self, buf: &mut [u8; 65]) {
        buf.fill(0);
        buf[4] = 0x05;
        buf[5] = 0x04;
        buf[6] = self.buttons;
        buf[7] = self.dx as u8;
        buf[8] = self.dy as u8;
        buf[9] = self.wheel as u8;
    }
}

/// Absolute move frame (`[0x06, 0x00, x_lo, x_hi, y_lo, y_hi, 0x00]`, `len=7`).
#[inline]
pub fn absolute_move(buf: &mut [u8; 65], x: u16, y: u16) {
    let [x0, x1] = x.to_le_bytes();
    let [y0, y1] = y.to_le_bytes();
    buf.fill(0);
    buf[4] = 0x07;
    buf[5] = 0x06;
    buf[7] = x0;
    buf[8] = x1;
    buf[9] = y0;
    buf[10] = y1;
}

/// Configuration family (group `0xFF`) frame builders.
pub mod cfg {
    use super::{ProtocolError, MAX_PAYLOAD_LEN};
    use crate::error::MsdkResult;

    /// Device info-block query (`len=1, payload=[0x55]`).
    #[inline]
    pub fn info_query(buf: &mut [u8; 65]) {
        buf.fill(0);
        buf[1] = 0xFF;
        buf[4] = 0x01;
        buf[5] = 0x55;
    }
    /// 10-byte authentication challenge frame.
    #[inline]
    pub fn auth(buf: &mut [u8; 65], challenge: &[u8; 10]) {
        buf.fill(0);
        buf[1] = 0xFF;
        buf[4] = 0x0A;
        buf[5..15].copy_from_slice(challenge);
    }
    /// Fallible generic config frame encoder; never panics when `payload.len() > 60`.
    #[inline]
    pub fn try_write(buf: &mut [u8; 65], payload: &[u8]) -> Result<(), ProtocolError> {
        if payload.len() > MAX_PAYLOAD_LEN {
            return Err(ProtocolError::PayloadTooLong {
                len: payload.len(),
                max: MAX_PAYLOAD_LEN,
            });
        }
        write_unchecked(buf, payload);
        Ok(())
    }
    /// Generic config frame encoder returning `MsdkResult<()>` on oversize payload.
    #[inline]
    pub fn write(buf: &mut [u8; 65], payload: &[u8]) -> MsdkResult<()> {
        try_write(buf, payload).map_err(Into::into)
    }
    pub(super) fn write_unchecked(buf: &mut [u8; 65], payload: &[u8]) {
        buf.fill(0);
        buf[1] = 0xFF;
        buf[4] = payload.len() as u8;
        if let Some(dst) = buf.get_mut(5..5 + payload.len()) {
            dst.copy_from_slice(payload);
        }
    }
}

/// LED query frame (`group=0x01, len=1, payload=[0xF7]`).
#[inline]
pub fn led_query(buf: &mut [u8; 65]) {
    buf.fill(0);
    buf[1] = 0x01;
    buf[4] = 0x01;
    buf[5] = 0xF7;
}
/// Extracts the LED bitmask from response byte `[5]`.
#[inline]
pub const fn led_mask(response: &[u8; 65]) -> u8 {
    response[5]
}
/// Extracts the ASCII serial-number slice from an info-block response (`[21..32]`).
#[inline]
pub fn info_block_sn(response: &[u8; 65]) -> &[u8] {
    let Some(slice) = response.get(21..32) else {
        return &[];
    };
    let n = slice
        .iter()
        .position(|&c| c == 0 || !c.is_ascii_graphic())
        .unwrap_or(slice.len());
    slice.get(..n).unwrap_or(slice) // fallback-ok: n <= slice.len() by position() contract
}
/// Ground-truth `M_ChkSupportMdy` gate: `group == 0xFF && payload_len == 0x22` (34B dual-head table).
#[inline]
pub const fn is_mdy_supported(response: &[u8; 65]) -> bool {
    response[1] == 0xFF && response[4] == 0x22
}

/// Parses a dual-head [`InfoTable`] from an `08 09` table query response.
#[inline]
pub fn parse_info_table(response: &[u8; 65]) -> Option<InfoTable> {
    if response[1] != 0xFF || response[4] < 21 {
        return None;
    }
    Some(InfoTable {
        master_vid: u16::from_le_bytes([response[6], response[7]]),
        master_pid: u16::from_le_bytes([response[8], response[9]]),
        slave_vid: u16::from_le_bytes([response[22], response[23]]),
        slave_pid: u16::from_le_bytes([response[24], response[25]]),
    })
}

/// Corrects lossy shared-low-byte factory readbacks for `0xC216` devices.
#[inline]
pub const fn correct_factory_readback(vid: u16, pid: u16) -> u16 {
    match (vid, pid) {
        (0xC216, 0x0116) => 0x0102,
        (0xC216, 0x0216) => 0x0209,
        (0xC216, 0x0316) => 0x0301,
        _ => pid,
    }
}

/// Builds `(0x21, 0x22)` frames for `M_SetAbsCfg` (on=`0xFF`, off=`0x01`; `0x21` slave flag inverted).
pub fn build_abs_cfg_frames(mv: u16, mp: u16, sv: u16, sp: u16, on: bool) -> ([u8; 65], [u8; 65]) {
    let (flag_m, flag_s) = if on { (0xFF, 0x01) } else { (0x01, 0xFF) };
    let mut p21 = [0xFFu8; 33];
    write_id(&mut p21[0..5], mv, mp);
    p21[5] = flag_m;
    write_id(&mut p21[16..21], sv, sp);
    p21[21] = flag_s;
    p21[32] = 0x78;
    let mut p22 = [0xFFu8; 34];
    write_id(&mut p22[0..5], sv, sp);
    p22[5] = flag_m;
    p22[16..32].fill(0);
    p22[32] = 0x78;
    p22[33] = 0xF3;
    let (mut f21, mut f22) = ([0u8; 65], [0u8; 65]);
    cfg::write_unchecked(&mut f21, &p21);
    cfg::write_unchecked(&mut f22, &p22);
    (f21, f22)
}

/// Builds `(0x21, 0x22)` write frames for `M_SetNewVidPid` / `M_ResetVidPid` from a 34B pre-read table.
pub fn build_vid_pid_frames(
    pre: &[u8; 65],
    mv: u16,
    mp: u16,
    sv: u16,
    sp: u16,
) -> Result<([u8; 65], [u8; 65]), ProtocolError> {
    if !is_mdy_supported(pre) {
        return Err(ProtocolError::InvalidDeviceTable);
    }
    const TAIL_22: [u8; 18] = [
        0x1C, 0, 0, 0, 0, 0, 0, 0, 0xFE, 0xFE, 0xFE, 0xFE, 0xFE, 0xFE, 0xFE, 0xFE, 0x00, 0xF0,
    ];
    let mut p21 = [0xFFu8; 33];
    let (Some(pre_m), Some(pre_s)) = (pre.get(5..21), pre.get(21..37)) else {
        return Err(ProtocolError::InvalidDeviceTable);
    };
    p21[..16].copy_from_slice(pre_m);
    write_id(&mut p21[0..5], mv, mp);
    p21[16..32].copy_from_slice(pre_s);
    p21[32] = 0x00;
    let mut p22 = [0xFFu8; 34];
    p22[..16].copy_from_slice(pre_s);
    write_id(&mut p22[0..5], sv, sp);
    p22[16..34].copy_from_slice(&TAIL_22);
    let (mut f21, mut f22) = ([0u8; 65], [0u8; 65]);
    cfg::write_unchecked(&mut f21, &p21);
    cfg::write_unchecked(&mut f22, &p22);
    Ok((f21, f22))
}

#[inline]
fn write_id(dst: &mut [u8], vid: u16, pid: u16) {
    let [v0, v1] = vid.to_le_bytes();
    let [p0, p1] = pid.to_le_bytes();
    dst[0] = 0x01;
    dst[1] = v0;
    dst[2] = v1;
    dst[3] = p0;
    dst[4] = p1;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyboard_cfg_and_ground_truth_frames() {
        let mut b = [0u8; 65];
        KeyboardReport {
            modifier: 0x01,
            usages: [0, 0x04, 0, 0x05, 0, 0],
        }
        .write_to(&mut b);
        assert_eq!(
            &b[0..11],
            &[0, 0, 0, 0, 0x05, 0x84, 0x01, 0x00, 0x04, 0x05, 0x00]
        );
        KeyboardReport {
            modifier: 0x20,
            usages: [0; 6],
        }
        .write_to(&mut b);
        assert_eq!(&b[0..10], &[0, 0, 0, 0, 0x04, 0x83, 0x20, 0x00, 0x00, 0x00]);
        assert!(cfg::try_write(&mut b, &[0xAA; 60]).is_ok());
        assert_eq!(
            cfg::try_write(&mut b, &[0xAA; 61]),
            Err(ProtocolError::PayloadTooLong { len: 61, max: 60 })
        );
        MouseReport::new(100, 50).write_to(&mut b);
        assert_eq!(&b[0..10], &[0, 0, 0, 0, 0x05, 0x04, 0x00, 0x64, 0x32, 0x00]);
        absolute_move(&mut b, 0x1403, 0x1DA4);
        assert_eq!(
            &b[0..12],
            &[0, 0, 0, 0, 0x07, 0x06, 0x00, 0x03, 0x14, 0xA4, 0x1D, 0x00]
        );
        led_query(&mut b);
        assert_eq!(&b[0..8], &[0, 0x01, 0, 0, 0x01, 0xF7, 0, 0]);
        let (f21, f22) = build_abs_cfg_frames(0xC103, 0x0103, 0xC203, 0x0203, true);
        assert_eq!(
            (f21[10], f21[26], f21[37], f22[10], f22[37], f22[38]),
            (0xFF, 0x01, 0x78, 0xFF, 0x78, 0xF3)
        );
        let mut pre = [0u8; 65];
        pre[1] = 0xFF;
        pre[4] = 0x22;
        pre[5..11].copy_from_slice(&[0x01, 0x03, 0xC1, 0x03, 0x01, 0x01]);
        pre[21..27].copy_from_slice(&[0x01, 0x03, 0xC2, 0x03, 0x02, 0x01]);
        let (v21, v22) = build_vid_pid_frames(&pre, 0xC216, 0x0102, 0xC216, 0x0209).unwrap();
        assert_eq!(
            (&v21[5..11], &v22[5..11], v21[37]),
            (
                &[0x01, 0x16, 0xC2, 0x02, 0x01, 0x01][..],
                &[0x01, 0x16, 0xC2, 0x09, 0x02, 0x01][..],
                0x00
            )
        );
        assert_eq!(
            (
                correct_factory_readback(0xC216, 0x0116),
                correct_factory_readback(0xC216, 0x0216),
                correct_factory_readback(0xC216, 0x0316)
            ),
            (0x0102, 0x0209, 0x0301)
        );
    }
}
