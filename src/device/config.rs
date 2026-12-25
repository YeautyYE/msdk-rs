//! Device configuration family: capability gates, abs cfg, VID/PID, product name, user data, crypto.

use std::thread;
use std::time::Duration;

use super::{rand_byte, Device, SessionSnap};
use crate::error::MsdkResult;
use crate::protocol::{self, InfoTable};
use crate::MsdkError;

const VID_SPECIAL: [u16; 2] = [0xC216, 0xC217];
const CFG_STEP_DELAY: Duration = Duration::from_millis(50);

const PROD_TOKEN_MASTER: [u8; 40] = [
    0x2f, 0x78, 0x35, 0x39, 0x2f, 0x78, 0x39, 0x38, 0x2f, 0x78, 0x41, 0x33, 0, 0, 0, 0, 0x19, 0x06,
    0x24, 0, 0, 0, 0, 0, 0x19, 0x01, 0x41, 0x20, 0x01, 0x01, 0x19, 0x20, 0x4b, 0x43, 0x46, 0x41,
    0x52, 0x55, 0x44, 0x41,
];
const PROD_TOKEN_SLAVE: [u8; 52] = [
    0x2f, 0x78, 0x37, 0x35, 0x2f, 0x78, 0x43, 0x39, 0x2f, 0x78, 0x33, 0x42, 0, 0, 0, 0, 0x2f, 0x78,
    0x35, 0x39, 0x2f, 0x78, 0x39, 0x38, 0x2f, 0x78, 0x41, 0x33, 0, 0, 0, 0, 0x19, 0x06, 0x24, 0, 0,
    0, 0, 0, 0x19, 0x01, 0x41, 0x20, 0x01, 0x01, 0x19, 0x20, 0x4b, 0x43, 0x46, 0x41,
];
const MASK_CYCLE: [u8; 32] = {
    let base = [0x19u8, 0x06, 0x24, 0, 0, 0, 0, 0];
    let s = b"U7ICNWANOIDAIRAOAUGHAAIDN!";
    let mut m = [0xFFu8; 32];
    let mut i = 0;
    while i < 8 {
        m[i] = base[i];
        i += 1;
    }
    let mut j = 0;
    while j < 24 && j < s.len() {
        m[8 + j] = s[j];
        j += 1;
    }
    m
};

/// Validates `M_SetNewVidPid` arguments (`0` = unchanged; rejects `0xFFFF`, out-of-range, `0xC216/0xC217`).
pub fn validate_vid_pid_args(mv: i32, mp: i32, sv: i32, sp: i32) -> MsdkResult<()> {
    if mv != 0 && (!(0..0xFFFF).contains(&mv) || VID_SPECIAL.contains(&(mv as u16))) {
        return Err(MsdkError::api("M_SetNewVidPid(mVID 不符合规则)", -2));
    }
    if mp != 0 && !(0..0xFFFF).contains(&mp) {
        return Err(MsdkError::api("M_SetNewVidPid(mPID 不符合规则)", -11));
    }
    if sv != 0 && (!(0..0xFFFF).contains(&sv) || VID_SPECIAL.contains(&(sv as u16))) {
        return Err(MsdkError::api("M_SetNewVidPid(sVID 不符合规则)", -20));
    }
    if sp != 0 && !(0..0xFFFF).contains(&sp) {
        return Err(MsdkError::api("M_SetNewVidPid(sPID 不符合规则)", -21));
    }
    Ok(())
}

pub(super) fn identity_of(snap: &SessionSnap) -> (u16, u16, u16, u16) {
    match snap.info {
        Some(InfoTable {
            master_vid,
            master_pid,
            slave_vid,
            slave_pid,
        }) => (
            master_vid,
            protocol::correct_factory_readback(master_vid, master_pid),
            slave_vid,
            protocol::correct_factory_readback(slave_vid, slave_pid),
        ),
        None => (snap.vid, snap.pid, 0xC203, 0x0203),
    }
}

fn encode_prod_payload(master: bool, chars: &[u8]) -> [u8; 36] {
    let n = (2 * chars.len() + 2) as u8;
    let mut payload = [0u8; 36];
    payload[0] = if master { 0x03 } else { 0x04 };
    payload[1] = n;
    payload[2] = n;
    payload[3] = 0x03;
    for (i, &ch) in chars.iter().enumerate() {
        payload[4 + 2 * i] = ch;
    }
    payload
}

fn decode_enc_block(resp: &[u8; 65], buf: &mut [u8], got: usize, blk: usize) -> Option<usize> {
    let n = usize::from(resp[4]);
    if n < 2 || resp[5] != b'D' || resp[6] != b'T' {
        return None;
    }
    let want = (usize::from(resp[7]) << 8 | usize::from(resp[8])).min(64);
    if want == 0 {
        return None;
    }
    let avail = n.saturating_sub(9).min(want);
    for (i, dst) in buf.iter_mut().skip(got).take(avail).enumerate() {
        *dst = resp[9 + i] ^ MASK_CYCLE[(blk * 23 + i) & 31] ^ resp[5];
    }
    (avail >= want).then_some(avail)
}

impl Device {
    /// `M_ChkSupportMdy`: checks `08 09` table length (`group == 0xFF && len == 0x22`).
    pub fn chk_support_mdy(&self) -> MsdkResult<bool> {
        let mut frame = [0u8; 65];
        protocol::cfg::write(&mut frame, &[0x08, 0x09])?;
        let resp = self.transact(&frame)?;
        if std::env::var_os("MSDK_RS_FORCE_MDY").is_some_and(|v| v == "1") {
            return Ok(true);
        }
        Ok(protocol::is_mdy_supported(&resp))
    }
    /// `M_ChkSupportEnc`: encryption capability flag from auth response.
    pub fn chk_support_enc(&self) -> MsdkResult<bool> {
        Ok(self.lock().auth_enc)
    }
    /// `M_ChkSupportProdStrMdy`: product-name modification flag from auth response.
    pub fn chk_support_prod_str_mdy(&self) -> MsdkResult<bool> {
        Ok(self.lock().auth_prodstr)
    }
    /// Alias for [`Self::chk_support_prod_str_mdy`].
    pub fn chk_support_prod_str(&self) -> MsdkResult<bool> {
        self.chk_support_prod_str_mdy()
    }
    /// `M_GetAbsCfg`: session absolute-mode flag.
    pub fn get_abs_cfg(&self) -> MsdkResult<bool> {
        Ok(self.lock().abs_enabled)
    }

    /// `M_SetAbsCfg`: executes `17 05 → 0x21 → 0x22 → 08 09` (on=`0xFF`, off=`0x01`).
    pub fn set_abs_cfg(&self, on: bool) -> MsdkResult<()> {
        let (mv, mp, sv, sp) = identity_of(&self.snapshot());
        let (f21, f22) = protocol::build_abs_cfg_frames(mv, mp, sv, sp, on);
        let mut marker = [0u8; 65];
        protocol::cfg::write(&mut marker, &[0x17, 0x05])?;
        self.transact(&marker)?;
        thread::sleep(CFG_STEP_DELAY);
        self.transact(&f21)?;
        thread::sleep(CFG_STEP_DELAY);
        self.transact(&f22)?;
        thread::sleep(CFG_STEP_DELAY);
        protocol::cfg::write(&mut marker, &[0x08, 0x09])?;
        self.transact(&marker)?;
        self.lock().abs_enabled = on;
        Ok(())
    }

    /// `M_SetNewVidPid`: validates args, writes `0x21`/`0x22` without `05 00`/`17 05`, verifies readback.
    pub fn set_new_vid_pid(&self, mv: i32, mp: i32, sv: i32, sp: i32) -> MsdkResult<()> {
        if !self.chk_support_mdy()? {
            return Err(MsdkError::api("M_SetNewVidPid(本机不支持修改)", -2));
        }
        validate_vid_pid_args(mv, mp, sv, sp)?;
        let (cmv, cmp, csv, csp) = identity_of(&self.snapshot());
        self.vid_pid_write(
            if mv == 0 { cmv } else { mv as u16 },
            if mp == 0 { cmp } else { mp as u16 },
            if sv == 0 { csv } else { sv as u16 },
            if sp == 0 { csp } else { sp as u16 },
        )
    }

    /// `M_ResetVidPid`: restores dual-head factory defaults (`C216/0102`, `C216/0209`).
    pub fn reset_vid_pid(&self) -> MsdkResult<()> {
        if !self.chk_support_mdy()? {
            return Err(MsdkError::api("M_ResetVidPid(本机不支持修改)", -2));
        }
        self.vid_pid_write(0xC216, 0x0102, 0xC216, 0x0209)
    }

    fn vid_pid_write(&self, mv: u16, mp: u16, sv: u16, sp: u16) -> MsdkResult<()> {
        let mut query = [0u8; 65];
        protocol::cfg::write(&mut query, &[0x08, 0x09])?;
        let pre = self.transact(&query)?;
        let Ok((f21, f22)) = protocol::build_vid_pid_frames(&pre, mv, mp, sv, sp) else {
            return Err(MsdkError::api(
                "M_SetNewVidPid(设备表非 34B 可修改形态)",
                -2,
            ));
        };
        self.transact(&f21)?;
        thread::sleep(CFG_STEP_DELAY);
        self.transact(&f22)?;
        thread::sleep(CFG_STEP_DELAY);
        let post = self.transact(&query)?;
        if !protocol::is_mdy_supported(&post) {
            return Err(MsdkError::api("M_SetNewVidPid(写后回读失败)", -1));
        }
        let exp_m = [0x01, mv as u8, (mv >> 8) as u8, mp as u8];
        let exp_s = [0x01, sv as u8, (sv >> 8) as u8, sp as u8];
        if post[5..9] != exp_m || post[21..25] != exp_s {
            return Err(MsdkError::api("M_SetNewVidPid(写后回读不符)", -1));
        }
        Ok(())
    }

    /// `M_SetProdStr`: writes master (`0`) or slave (`1`) product name and verifies echo.
    pub fn set_prod_str(&self, m0s1: i32, s: &[u8]) -> MsdkResult<()> {
        if !self.chk_support_prod_str_mdy()? {
            return Err(MsdkError::api("M_SetProdStr(不支持修改产品名)", -10));
        }
        if m0s1 != 0 && m0s1 != 1 {
            return Err(MsdkError::api("M_SetProdStr(m0s1 非法)", -1));
        }
        let chars: Vec<u8> = s
            .iter()
            .copied()
            .filter(|&b| (0x20..=0x7E).contains(&b))
            .collect();
        if chars.is_empty() || chars.len() > 16 {
            return Err(MsdkError::api("M_SetProdStr(名称长度/字符非法)", -2));
        }
        let master = m0s1 == 0;
        let payload = encode_prod_payload(master, &chars);
        let (frame_len, min_len, off, err_code) = if master {
            (35, 35, 5, -20)
        } else {
            (36, 36, 6, -30)
        };
        let resp = self.cfg_send(&payload[..frame_len])?;
        if resp[1] != 0xFF
            || usize::from(resp[4]) < min_len
            || resp.get(off..off + 35) != payload.get(..35)
        {
            return Err(MsdkError::api("M_SetProdStr(回显校验失败)", err_code));
        }
        thread::sleep(CFG_STEP_DELAY);
        self.cfg_send(if master {
            &PROD_TOKEN_MASTER
        } else {
            &PROD_TOKEN_SLAVE
        })?;
        Ok(())
    }

    /// `M_SetUserData`: writes up to 256 bytes of user data using the `17 05` envelope.
    pub fn set_user_data(&self, data: &[u8]) -> MsdkResult<()> {
        if data.len() > 256 {
            return Err(MsdkError::api("M_SetUserData(长度>256)", -1));
        }
        let mut marker = [0u8; 65];
        protocol::cfg::write(&mut marker, &[0x17, 0x05])?;
        self.transact(&marker)?;
        thread::sleep(CFG_STEP_DELAY);
        let (mv, mp, sv, sp) = identity_of(&self.snapshot());
        let (d0, d1) = user_data_derived(&self.serial()?, data);
        let (mut f21, mut f22) = protocol::build_abs_cfg_frames(mv, mp, sv, sp, false);
        f21[12] = d0;
        f21[28] = d1;
        f21[37] = 0x00;
        f22[12] = d0;
        self.transact(&f21)?;
        thread::sleep(CFG_STEP_DELAY);
        self.transact(&f22)?;
        thread::sleep(CFG_STEP_DELAY);
        self.transact(&marker)?;
        Ok(())
    }

    /// `M_VerifyUserData`: returns `-4` matching observed firmware behavior.
    pub fn verify_user_data(&self, _data: &[u8]) -> MsdkResult<i32> {
        Ok(-4)
    }

    fn enc_gate(&self) -> MsdkResult<()> {
        if self.chk_support_enc()? {
            Ok(())
        } else {
            Err(MsdkError::api("该盒子不支持加密", -2))
        }
    }

    /// `M_ChkPwStat`: checks password status (returns `-2` if unsupported).
    pub fn chk_pw_stat(&self) -> MsdkResult<i32> {
        self.enc_gate()?;
        let resp = self.cfg_send(&masked_payload(18))?;
        if resp[4] < 16 {
            return Ok(-2);
        }
        let mut dec = [0u8; 16];
        for (i, d) in dec.iter_mut().enumerate() {
            *d = resp[5 + i] ^ MASK_CYCLE[i & 31];
        }
        if dec[..0x0B].iter().fold(0u8, |a, &b| a ^ b) != dec[0x0E] {
            return Err(MsdkError::api("M_ChkPwStat(校验失败)", -3));
        }
        Ok(i32::from(dec[..9].iter().fold(0u8, |a, &b| a ^ b)))
    }

    /// `M_SetPw`: sets a password (1..=16 bytes, `max_attempts` in 1..=16).
    pub fn set_pw(&self, pw: &[u8], max_attempts: i32) -> MsdkResult<()> {
        self.enc_gate()?;
        if pw.is_empty() || pw.len() > 16 || !(1..=16).contains(&max_attempts) {
            return Err(MsdkError::api("M_SetPw(参数非法)", -1));
        }
        let mut payload = masked_payload(21);
        payload[0] = 0x0A;
        payload[1..17].fill(0x55);
        payload[1..1 + pw.len()].copy_from_slice(pw);
        payload[17] = max_attempts as u8;
        let resp = self.cfg_send(&payload)?;
        if resp[4] >= 1 && resp[5] == 1 {
            Ok(())
        } else {
            Err(MsdkError::api("M_SetPw(设备拒绝)", -1))
        }
    }

    /// `M_VerifyPw`: verifies a password (1..=16 bytes).
    pub fn verify_pw(&self, pw: &[u8]) -> MsdkResult<i32> {
        self.enc_gate()?;
        if pw.is_empty() || pw.len() > 16 {
            return Err(MsdkError::api("M_VerifyPw(密码长度非法)", -1));
        }
        let mut payload = masked_payload(20);
        payload[0] = 0x0B;
        payload[1..17].fill(0x55);
        payload[1..1 + pw.len()].copy_from_slice(pw);
        let resp = self.cfg_send(&payload)?;
        if resp[4] >= 1 {
            Ok(i32::from(resp[5]))
        } else {
            Err(MsdkError::api("M_VerifyPw(设备拒绝)", -1))
        }
    }

    /// `M_RdEncData`: reads up to 1000 bytes of encrypted data.
    pub fn rd_enc_data(&self, buf: &mut [u8]) -> MsdkResult<usize> {
        self.enc_gate()?;
        if buf.is_empty() || buf.len() > 1000 {
            return Err(MsdkError::api("M_RdEncData(长度非法)", -1));
        }
        let (mut got, mut blk) = (0usize, 0usize);
        while let Some(avail) = (got < buf.len())
            .then(|| self.rd_enc_step(buf, got, blk))
            .transpose()?
            .flatten()
        {
            got += avail;
            blk += 1;
        }
        Ok(got)
    }

    fn rd_enc_step(&self, buf: &mut [u8], got: usize, blk: usize) -> MsdkResult<Option<usize>> {
        let resp = self.cfg_send(&masked_payload(23))?;
        Ok(decode_enc_block(&resp, buf, got, blk))
    }

    /// `M_WrEncData`: writes up to 1000 bytes of encrypted data and verifies readback.
    pub fn wr_enc_data(&self, data: &[u8]) -> MsdkResult<()> {
        self.enc_gate()?;
        if data.is_empty() || data.len() > 1000 {
            return Err(MsdkError::api("M_WrEncData(长度非法)", -1));
        }
        let mut off = 0usize;
        while off < data.len() {
            off += self.wr_enc_chunk(data, off)?;
        }
        let mut back = vec![0u8; data.len()];
        if self.rd_enc_data(&mut back)? != data.len() || back != data {
            return Err(MsdkError::api("M_WrEncData(回读不一致)", -1));
        }
        Ok(())
    }

    fn wr_enc_chunk(&self, data: &[u8], off: usize) -> MsdkResult<usize> {
        let take = (data.len() - off).min(56);
        let mut payload = masked_payload(take + 4);
        payload[0] = b'T';
        payload[1] = b'D';
        payload[2] = 0;
        payload[3] = take as u8;
        for (i, &b) in data[off..off + take].iter().enumerate() {
            payload[4 + i] = b ^ MASK_CYCLE[(off + i) & 31] ^ b'T';
        }
        let resp = self.cfg_send(&payload)?;
        if resp[4] >= 1 && matches!(resp[5], 0xA1 | 0xA2) {
            return Err(MsdkError::api("M_WrEncData(设备拒绝)", -1));
        }
        Ok(take)
    }

    fn cfg_send(&self, payload: &[u8]) -> MsdkResult<[u8; 65]> {
        let mut f = [0u8; 65];
        protocol::cfg::write(&mut f, payload)?;
        self.transact(&f)
    }
}

pub(crate) fn masked_payload(n: usize) -> Vec<u8> {
    (0..n).map(|i| rand_byte() ^ MASK_CYCLE[i & 31]).collect()
}

fn user_data_derived(sn: &str, data: &[u8]) -> (u8, u8) {
    let mut key = [0u8; 36];
    key[..32].copy_from_slice(b"\x17\x05\x25\x20\x10\x05\x15\x20MSOELEIGLBBVRAITINEIEDK!");
    let take = sn.len().min(4);
    key[32..32 + take].copy_from_slice(&sn.as_bytes()[..take]);
    let mut h = 0xFFFF_FFFFu32;
    for &b in key.iter().chain(data.iter()) {
        h ^= u32::from(b);
        for _ in 0..8 {
            h = (h >> 1) ^ (0xEDB8_8320 & (h & 1).wrapping_neg());
        }
    }
    let crc = !h;
    let b0 = ((crc >> 16) ^ crc) as u8;
    (b0, (((crc >> 8) ^ crc) >> 8) as u8 ^ b0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_vid_pid_and_c216_correction() {
        assert!(validate_vid_pid_args(0, 0, 0, 0).is_ok());
        assert!(validate_vid_pid_args(0xC103, 0x0103, 0xC203, 0x0203).is_ok());
        assert!(matches!(
            validate_vid_pid_args(0xFFFF, 0, 0, 0),
            Err(MsdkError::Api { code: -2, .. })
        ));
        assert!(matches!(
            validate_vid_pid_args(0xC216, 0, 0, 0),
            Err(MsdkError::Api { code: -2, .. })
        ));
        assert!(matches!(
            validate_vid_pid_args(0, 0xFFFF, 0, 0),
            Err(MsdkError::Api { code: -11, .. })
        ));
        assert!(matches!(
            validate_vid_pid_args(0, 0, 0xFFFF, 0),
            Err(MsdkError::Api { code: -20, .. })
        ));
        assert!(matches!(
            validate_vid_pid_args(0, 0, 0, 0xFFFF),
            Err(MsdkError::Api { code: -21, .. })
        ));
        let snap = SessionSnap {
            vid: 0xC216,
            pid: 0x0102,
            info: Some(InfoTable {
                master_vid: 0xC216,
                master_pid: 0x0116,
                slave_vid: 0xC216,
                slave_pid: 0x0216,
            }),
            resolution: (0, 0),
            pos: None,
            abs_enabled: false,
            calib: (0, 0),
        };
        assert_eq!(identity_of(&snap), (0xC216, 0x0102, 0xC216, 0x0209));
    }
}
