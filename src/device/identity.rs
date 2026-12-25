//! Device identity aggregation, USB reboot, real-device switching, and `配置.ini` interop.

use std::path::Path;
use std::time::{Duration, Instant};

use super::config::identity_of;
use super::Device;
use crate::error::{MsdkError, MsdkResult};
use crate::{protocol, realdev};

/// Aggregated live identity snapshot.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeviceIdentity {
    /// Master head VID.
    pub master_vid: u16,
    /// Master head PID.
    pub master_pid: u16,
    /// Slave head VID (`0` for single-head).
    pub slave_vid: u16,
    /// Slave head PID (`0` for single-head).
    pub slave_pid: u16,
    /// Device serial number.
    pub serial: String,
    /// `true` if slave VID and PID are both non-zero.
    pub is_dual_head: bool,
    /// `true` if `M_ChkSupportMdy` passes (34-byte table).
    pub is_modifiable: bool,
    /// `true` if auth grants product-name writes.
    pub can_change_name: bool,
    /// `true` if auth grants encryption support.
    pub supports_enc: bool,
    /// Candidate raw production-date bytes from info block `[28..32)`.
    pub production_date_raw: [u8; 4],
    /// Matched catalog model name, if known.
    pub model: Option<&'static str>,
    /// Matched catalog product name, if known.
    pub product_name: Option<String>,
}

impl DeviceIdentity {
    /// Computes the expected Windows device name after writing `pid`.
    pub fn expected_device_name_after_write(&self, pid: u16) -> String {
        realdev::expected_device_name(
            if self.is_dual_head {
                realdev::DeviceRole::Master
            } else {
                realdev::DeviceRole::Single
            },
            pid,
        )
    }
}

/// Result returned by [`Device::apply_real_device`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppliedRealDevice {
    /// Target catalog model label.
    pub model: &'static str,
    /// Written master VID.
    pub master_vid: u16,
    /// Written master PID.
    pub master_pid: u16,
    /// Written slave VID (`0` for single-head).
    pub slave_vid: u16,
    /// Written slave PID.
    pub slave_pid: u16,
    /// Expected master name (`MPD` + hex PID).
    pub expected_master_name: String,
    /// Expected slave name (`SPD` + hex PID), if dual-head.
    pub expected_slave_name: Option<String>,
    /// `true` if applied via `reset_vid_pid`.
    pub via_reset: bool,
}

/// Fields persisted in vendor-compatible `配置.ini`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SavedIdentity {
    /// Master device name.
    pub master_name: String,
    /// Master VID.
    pub master_vid: u16,
    /// Master PID.
    pub master_pid: u16,
    /// Slave device name.
    pub slave_name: String,
    /// Slave VID.
    pub slave_vid: u16,
    /// Slave PID.
    pub slave_pid: u16,
    /// `序列号+1` counter.
    pub serial_bump: u32,
    /// `PID+1` counter.
    pub pid_bump: u32,
}

impl Device {
    fn info_block_live(&self) -> MsdkResult<[u8; 65]> {
        let mut frame = [0u8; 65];
        protocol::cfg::info_query(&mut frame);
        let resp = self.transact(&frame)?;
        if resp[1] != 0xFF || resp[4] < 0x1C {
            return Err(MsdkError::NotReady("信息块应答异常（负载应 ≥28B）".into()));
        }
        Ok(resp)
    }

    /// Reads live device identity (info block, device table with blank-table fallback, auth flags).
    pub fn identity(&self) -> MsdkResult<DeviceIdentity> {
        let resp = self.info_block_live()?;
        let sn = String::from_utf8_lossy(protocol::info_block_sn(&resp)).into_owned();
        self.lock().serial.clone_from(&sn);
        let snap = self.snapshot();
        let (mut mv, mut mp, mut sv, mut sp) = identity_of(&snap);
        if mv == 0xFFFF {
            let entry = realdev::identify(snap.vid, snap.pid);
            (mv, mp, sv, sp) = (
                snap.vid,
                snap.pid,
                entry.and_then(|d| d.slave_vid).unwrap_or(0),
                entry.and_then(|d| d.slave_pid).unwrap_or(0),
            );
        }
        let (can_change_name, supports_enc) = {
            let s = self.lock();
            (s.auth_prodstr, s.auth_enc)
        };
        let matched = realdev::identify(mv, mp);
        Ok(DeviceIdentity {
            master_vid: mv,
            master_pid: mp,
            slave_vid: sv,
            slave_pid: sp,
            serial: sn,
            is_dual_head: sv != 0 && sp != 0,
            is_modifiable: self.chk_support_mdy()?,
            can_change_name,
            supports_enc,
            production_date_raw: [resp[28], resp[29], resp[30], resp[31]],
            model: matched.map(|d| d.model),
            product_name: matched.map(|d| d.product_name.to_owned()),
        })
    }

    /// Returns whether the cached device table indicates a dual-head box.
    pub fn is_dual_head(&self) -> MsdkResult<bool> {
        let info = self
            .lock()
            .info
            .ok_or_else(|| MsdkError::NotReady("设备表未读取".into()))?;
        Ok(info.slave_vid != 0 && info.slave_pid != 0)
    }
    /// Returns raw candidate production-date bytes `[28..32)` from the info block.
    pub fn production_date_raw(&self) -> MsdkResult<[u8; 4]> {
        let r = self.info_block_live()?;
        Ok([r[28], r[29], r[30], r[31]])
    }
    /// Returns the raw 65-byte info-block response frame.
    pub fn info_block_raw(&self) -> MsdkResult<[u8; 65]> {
        self.info_block_live()
    }

    /// Soft-reboots the USB device (best-effort re-enumeration on Windows) and polls `reconnect`.
    pub fn reboot_device(&self, timeout: Duration) -> MsdkResult<()> {
        let (mv, mp) = {
            let s = self.lock();
            (s.vid, s.pid)
        };
        drop(self.release_all());
        if let Ok(path) = crate::hid::find_hid_path(mv, mp) {
            drop(crate::usbreset::reenumerate_hid(&path));
        }
        let deadline = Instant::now() + timeout;
        self.wait_reconnect(deadline, timeout)
    }

    fn wait_reconnect(&self, deadline: Instant, timeout: Duration) -> MsdkResult<()> {
        while let Some(res) = self.reconnect_step(deadline, timeout) {
            res?;
        }
        Ok(())
    }
    fn reconnect_step(&self, deadline: Instant, timeout: Duration) -> Option<MsdkResult<()>> {
        let Err(e) = self.reconnect() else {
            return None;
        };
        if Instant::now() >= deadline {
            return Some(Err(MsdkError::Open(format!(
                "reboot_device timeout after {timeout:?}: {e:?}"
            ))));
        }
        std::thread::sleep(Duration::from_millis(500));
        Some(Ok(()))
    }

    /// Applies a catalog [`realdev::RealDevice`] entry, enforcing VID tail-class rules.
    pub fn apply_real_device(&self, d: &realdev::RealDevice) -> MsdkResult<AppliedRealDevice> {
        let (cmv, _cmp, csv, csp) = identity_of(&self.snapshot());
        let is_dual = csv != 0 && csp != 0;
        let mv = d
            .vid
            .ok_or_else(|| MsdkError::Unsupported(format!("{} missing master VID", d.model)))?;
        let mp = d
            .pid
            .ok_or_else(|| MsdkError::Unsupported(format!("{} missing master PID", d.model)))?;
        let (sv, sp) = resolve_slave_ids(d, cmv, csv, csp, is_dual)?;
        if d.via_reset {
            self.reset_vid_pid()?;
        } else {
            self.set_new_vid_pid(i32::from(mv), i32::from(mp), i32::from(sv), i32::from(sp))?;
        }
        Ok(AppliedRealDevice {
            model: d.model,
            master_vid: mv,
            master_pid: mp,
            slave_vid: sv,
            slave_pid: sp,
            expected_master_name: realdev::expected_device_name(realdev::DeviceRole::Master, mp),
            expected_slave_name: (sv != 0)
                .then(|| realdev::expected_device_name(realdev::DeviceRole::Slave, sp)),
            via_reset: d.via_reset,
        })
    }

    /// Saves current device identity in vendor-compatible `配置.ini` layout.
    pub fn save_identity_ini(&self, path: &Path) -> MsdkResult<()> {
        let id = self.identity()?;
        let (m, s) = match realdev::identify(id.master_vid, id.master_pid) {
            Some(d) => (
                d.product_name,
                d.slave_name.unwrap_or("USB Composite device"),
            ),
            None => ("键鼠V6.4 USB输入设备", "USB Composite device"),
        };
        let text = format!(
            "[设备名称]\r\n主控端名称={m}\r\n被控端名称={s}\r\n\r\n[修改VID]\r\n主控端VID={:04X}\r\n主控端PID={:04X}\r\n被控端VID={:04X}\r\n被控端PID={:04X}\r\n\r\n[设备信息]\r\n序列号+1=0\r\nPID+1=0\r\n",
            id.master_vid, id.master_pid, id.slave_vid, id.slave_pid,
        );
        std::fs::write(path, text.as_bytes())?;
        Ok(())
    }

    /// Loads a [`SavedIdentity`] from a vendor-compatible `配置.ini` file.
    pub fn load_identity_ini(path: &Path) -> MsdkResult<SavedIdentity> {
        let text = String::from_utf8_lossy(&std::fs::read(path)?).into_owned();
        let mut out = SavedIdentity::default();
        for raw in text.lines().map(str::trim) {
            parse_ini_line(&mut out, raw);
        }
        Ok(out)
    }
}

#[expect(
    clippy::disallowed_methods,
    reason = "vendor 配置.ini parser tolerates missing or malformed numeric fields"
)]
fn parse_ini_line(out: &mut SavedIdentity, raw: &str) {
    if raw.is_empty() || raw.starts_with('[') {
        return;
    }
    let Some((k, v)) = raw.split_once('=') else {
        return;
    };
    let (k, v) = (k.trim().to_ascii_uppercase(), v.trim());
    match k.as_str() {
        "主控端名称" => out.master_name = v.to_owned(),
        "被控端名称" => out.slave_name = v.to_owned(),
        "主控端VID" => out.master_vid = u16::from_str_radix(v, 16).unwrap_or(0),
        "主控端PID" => out.master_pid = u16::from_str_radix(v, 16).unwrap_or(0),
        "被控端VID" => out.slave_vid = u16::from_str_radix(v, 16).unwrap_or(0),
        "被控端PID" => out.slave_pid = u16::from_str_radix(v, 16).unwrap_or(0),
        "序列号+1" => out.serial_bump = parse_u32_lenient(v),
        "PID+1" => out.pid_bump = parse_u32_lenient(v),
        _ => {}
    }
}

fn parse_u32_lenient(v: &str) -> u32 {
    if let Ok(n) = v.parse::<u32>() {
        return n;
    }
    0 // fallback-ok: vendor 配置.ini treats missing or malformed bump counters as 0
}

fn resolve_slave_ids(
    d: &realdev::RealDevice,
    cmv: u16,
    csv: u16,
    csp: u16,
    is_dual: bool,
) -> MsdkResult<(u16, u16)> {
    if d.via_reset {
        return match (d.slave_vid, d.slave_pid) {
            (Some(sv), Some(sp)) => Ok((sv, sp)),
            (None, None) => Ok(if is_dual { (0xC216, 0x0209) } else { (0, 0) }),
            _ => Err(MsdkError::Unsupported(format!(
                "{} incomplete slave VID/PID",
                d.model
            ))),
        };
    }
    let mv = d
        .vid
        .ok_or_else(|| MsdkError::Unsupported(format!("{} missing master VID", d.model)))?;
    check_vid_class(mv, cmv, "M_SetNewVidPid(主控端)")?;
    match (d.slave_vid, d.slave_pid) {
        (Some(sv), Some(sp)) => {
            if is_dual {
                check_vid_class(sv, csv, "M_SetNewVidPid(被控端)")?;
            }
            Ok((sv, sp))
        }
        (None, None) => Ok((csv, csp)),
        _ => Err(MsdkError::Unsupported(format!(
            "{} incomplete slave VID/PID",
            d.model
        ))),
    }
}

/// Validates that `new_vid` shares the same tail class `(vid & 0x0F) % 3` as `current_vid`.
pub fn check_vid_class(new_vid: u16, current_vid: u16, ctx: &str) -> MsdkResult<()> {
    let (c_new, c_cur) = (realdev::vid_class(new_vid), realdev::vid_class(current_vid));
    if c_new == c_cur {
        return Ok(());
    }
    Err(MsdkError::Unsupported(format!(
        "{ctx}：新 VID {new_vid:04X} 尾数类与当前 {current_vid:04X} 不一致——{}",
        realdev::vid_class_hint(c_cur)
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vid_class_and_ini_roundtrip() {
        assert!(check_vid_class(0xC203, 0xC103, "ctx").is_ok());
        assert!(check_vid_class(0xC104, 0xC103, "ctx")
            .unwrap_err()
            .to_string()
            .contains("0 3 6 9 C F"));
        let path = std::env::temp_dir().join(format!("msdk_id_{}.ini", std::process::id()));
        std::fs::write(&path, "[修改VID]\r\n主控端VID=c104\r\n主控端pid=0104\r\n").unwrap();
        let got = Device::load_identity_ini(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!((got.master_vid, got.master_pid), (0xC104, 0x0104));
    }
}
