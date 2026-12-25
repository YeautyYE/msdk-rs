//! Catalog of known Yijianshu hardware VID/PID identities, class rules, and device naming.

use std::time::{SystemTime, UNIX_EPOCH};

/// Evidence confidence level for catalog entries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Confidence {
    /// Hardware capture or static protocol verification.
    Verified,
    /// Observed in vendor utility configuration files.
    Observed,
    /// Reference identifier only; not directly writable.
    Reference,
}

/// Hardware role corresponding to the firmware device-name prefix (`DPD`/`MPD`/`SPD`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceRole {
    /// Single-head box (`DPD`).
    Single,
    /// Dual-head master (`MPD`).
    Master,
    /// Dual-head slave (`SPD`).
    Slave,
}

/// Computes the expected Windows device name (`DPD`/`MPD`/`SPD` + 4-digit uppercase hex PID).
pub fn expected_device_name(role: DeviceRole, pid: u16) -> String {
    let prefix = match role {
        DeviceRole::Single => "DPD",
        DeviceRole::Master => "MPD",
        DeviceRole::Slave => "SPD",
    };
    format!("{prefix}{pid:04X}")
}

/// Known hardware identity entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RealDevice {
    /// Human-readable model description.
    pub model: &'static str,
    /// Master VID (`None` if unknown).
    pub vid: Option<u16>,
    /// Master PID (`None` if unknown).
    pub pid: Option<u16>,
    /// Slave VID (`None` for single-head or unknown).
    pub slave_vid: Option<u16>,
    /// Slave PID.
    pub slave_pid: Option<u16>,
    /// Observed master product name.
    pub product_name: &'static str,
    /// Observed slave product name.
    pub slave_name: Option<&'static str>,
    /// Sample serial number.
    pub serial_hint: Option<&'static str>,
    /// Concise evidence provenance.
    pub evidence: &'static str,
    /// Evidence level.
    pub confidence: Confidence,
    /// `true` when reachable only via `M_ResetVidPid`.
    pub via_reset: bool,
}

impl RealDevice {
    /// Whether this entry can be written directly via `set_new_vid_pid`.
    pub const fn writable(&self) -> bool {
        self.vid.is_some() && self.pid.is_some() && !self.via_reset
    }
    /// Matches master `(vid, pid)`.
    pub fn matches(&self, vid: u16, pid: u16) -> bool {
        self.vid == Some(vid) && self.pid == Some(pid)
    }
    /// Master VID tail class (`(vid & 0x0F) % 3`).
    pub fn vid_class(&self) -> Option<u8> {
        self.vid.map(vid_class)
    }
    /// Expected master name (`MPD` + hex PID).
    pub fn expected_master_name(&self) -> Option<String> {
        self.pid
            .map(|p| expected_device_name(DeviceRole::Master, p))
    }
    /// Expected slave name (`SPD` + hex PID).
    pub fn expected_slave_name(&self) -> Option<String> {
        self.slave_pid
            .map(|p| expected_device_name(DeviceRole::Slave, p))
    }
}

/// Computes the VID tail class: `(vid & 0x0F) % 3`.
#[inline]
pub const fn vid_class(vid: u16) -> u8 {
    ((vid & 0x0F) % 3) as u8
}
/// Allowed low nibbles for a VID class (`0xFF` pads the 6th slot for classes 1 and 2).
#[inline]
pub const fn class_allowed(class: u8) -> [u8; 6] {
    match class {
        1 => [1, 4, 7, 0xA, 0xD, 0xFF],
        2 => [2, 5, 8, 0xB, 0xE, 0xFF],
        _ => [0, 3, 6, 9, 0xC, 0xF],
    }
}
/// Verbatim vendor GUI validation message for the given VID class.
#[inline]
pub const fn vid_class_hint(class: u8) -> &'static str {
    match class {
        1 => "VID尾数必须是1 4 7 A D中其中一个数，如C301或C30A",
        2 => "VID尾数必须是2 5 8 B E中其中一个数，如C302或C30E",
        _ => "VID的尾数必须是0 3 6 9 C F中其中一个数，如C300或C30C",
    }
}

const fn ref_vid(model: &'static str, vid: u16, evidence: &'static str) -> RealDevice {
    RealDevice {
        model,
        vid: Some(vid),
        pid: None,
        slave_vid: None,
        slave_pid: None,
        product_name: "键鼠V6.4 USB输入设备",
        slave_name: None,
        serial_hint: None,
        evidence,
        confidence: Confidence::Reference,
        via_reset: false,
    }
}
const fn mi02(model: &'static str, pid: u16) -> RealDevice {
    RealDevice {
        model,
        vid: None,
        pid: Some(pid),
        slave_vid: None,
        slave_pid: None,
        product_name: "USB Composite device",
        slave_name: None,
        serial_hint: None,
        evidence: "Vendor utility V7.2 embedded model table",
        confidence: Confidence::Reference,
        via_reset: false,
    }
}

/// Complete catalog of 14 known Yijianshu device identities.
pub const KNOWN_REAL_DEVICES: &[RealDevice] = &[
    RealDevice {
        model: "易键鼠 V6.4 双头（真机实测）",
        vid: Some(0xC103),
        pid: Some(0x0103),
        slave_vid: Some(0xC203),
        slave_pid: Some(0x0203),
        product_name: "键鼠V6.4 USB输入设备",
        slave_name: Some("USB Composite device"),
        serial_hint: Some("A286791"),
        evidence: "Hardware capture (firmware 0x7407, 65B feature report)",
        confidence: Confidence::Verified,
        via_reset: false,
    },
    RealDevice {
        model: "易键鼠 V6.4 双头（V6.4-C104 批次）",
        vid: Some(0xC104),
        pid: Some(0x0104),
        slave_vid: Some(0xC204),
        slave_pid: Some(0x0204),
        product_name: "键鼠V6.4 USB输入设备",
        slave_name: Some("USB Composite device"),
        serial_hint: None,
        evidence: "Vendor utility V7.2 bundled config INI",
        confidence: Confidence::Observed,
        via_reset: false,
    },
    RealDevice {
        model: "易键鼠双头出厂默认（恢复出厂目标）",
        vid: Some(0xC216),
        pid: Some(0x0102),
        slave_vid: Some(0xC216),
        slave_pid: Some(0x0209),
        product_name: "键鼠V6.4 USB输入设备",
        slave_name: Some("USB Composite device"),
        serial_hint: None,
        evidence: "Protocol analysis and vendor manual §5.1",
        confidence: Confidence::Verified,
        via_reset: true,
    },
    RealDevice {
        model: "易键鼠单头出厂默认（恢复出厂目标）",
        vid: Some(0xC216),
        pid: Some(0x0301),
        slave_vid: None,
        slave_pid: None,
        product_name: "键鼠V6.4 USB输入设备",
        slave_name: None,
        serial_hint: None,
        evidence: "Protocol analysis and vendor manual §5.1",
        confidence: Confidence::Verified,
        via_reset: true,
    },
    ref_vid(
        "厂商标识 C300 型（类 0 示例）",
        0xC300,
        "Vendor utility class-0 example",
    ),
    ref_vid(
        "厂商标识 C301 型（类 1 示例）",
        0xC301,
        "Vendor utility class-1 example",
    ),
    ref_vid(
        "厂商标识 C302 型（类 2 示例）",
        0xC302,
        "Vendor utility class-2 example",
    ),
    mi02("易键鼠 mi_02 系列 模型码 0x0010", 0x0010),
    mi02("易键鼠 mi_02 系列 模型码 0x0011", 0x0011),
    mi02("易键鼠 mi_02 系列 模型码 0x0012", 0x0012),
    mi02("易键鼠 mi_02 系列 模型码 0x0013", 0x0013),
    mi02("易键鼠 mi_02 系列 模型码 0x007C", 0x007C),
    mi02("易键鼠 mi_02 系列 模型码 0x007E", 0x007E),
    mi02("易键鼠 mi_02 系列 模型码 0x007F", 0x007F),
];

/// Common third-party peripheral USB-IF VIDs `(vid, brand, vid_class)`.
pub const BRAND_VIDS: &[(u16, &str, u8)] = &[
    (0x045E, "Microsoft（微软）", 2),
    (0x046D, "Logitech（罗技）", 1),
    (0x09DA, "A4Tech（双飞燕）", 1),
    (0x1532, "Razer（雷蛇）", 2),
    (0x1B1C, "Corsair（美商海盗船）", 0),
    (0x1038, "SteelSeries（赛睿）", 2),
    (0x24AE, "Rapoo（雷柏）", 2),
    (0x03F0, "HP（惠普）", 0),
    (0x17EF, "Lenovo（联想）", 0),
    (0x05AC, "Apple（苹果）", 0),
    (0x413C, "Dell（戴尔）", 0),
    (0x04E8, "Samsung（三星）", 2),
];

/// Identifies a catalog entry matching either master or slave `(vid, pid)`.
pub fn identify(vid: u16, pid: u16) -> Option<&'static RealDevice> {
    KNOWN_REAL_DEVICES
        .iter()
        .find(|d| d.matches(vid, pid) || (d.slave_vid == Some(vid) && d.slave_pid == Some(pid)))
}

/// Current device VID identity used to constrain [`random_real_device`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CurrentIdentity {
    /// Current master VID.
    pub master_vid: u16,
    /// Current slave VID (`None` for single-head or unknown).
    pub slave_vid: Option<u16>,
}

/// Picks a writable catalog entry matching the current master/slave VID tail classes.
pub fn random_real_device(
    current: &CurrentIdentity,
    exclude_vid: Option<u16>,
    seed: Option<u64>,
) -> Option<&'static RealDevice> {
    let mut state = seed
        .unwrap_or_else(|| {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos() as u64)
                ^ 0x9E37_79B9_7F4A_7C15
        })
        .max(1);
    let (mc, sc) = (
        vid_class(current.master_vid),
        current.slave_vid.map(vid_class),
    );
    let mut order = [0usize; 14];
    for (i, slot) in order.iter_mut().enumerate() {
        *slot = i;
    }
    let len = KNOWN_REAL_DEVICES.len().min(order.len());
    for i in (1..len).rev() {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        order.swap(i, (state % (i as u64 + 1)) as usize);
    }
    order.iter().take(len).find_map(|&idx| {
        let d = KNOWN_REAL_DEVICES.get(idx)?;
        let ok_slave = match (sc, d.slave_vid) {
            (Some(c), Some(sv)) => vid_class(sv) == c,
            _ => true,
        };
        (d.writable()
            && d.vid_class() == Some(mc)
            && ok_slave
            && exclude_vid.is_none_or(|ev| d.vid != Some(ev)))
        .then_some(d)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn catalog_and_random_constraints() {
        assert_eq!(KNOWN_REAL_DEVICES.len(), 14);
        for c in 0..3u8 {
            assert!(class_allowed(c)
                .iter()
                .all(|&n| n == 0xFF || vid_class(u16::from(n)) == c));
        }
        let mut seen = HashSet::new();
        for &(vid, _, cls) in BRAND_VIDS {
            assert!(cls == vid_class(vid) && !(0xC100..=0xC3FF).contains(&vid) && seen.insert(vid));
        }
        let d = identify(0xC103, 0x0103).unwrap();
        assert_eq!(
            (
                identify(0xC203, 0x0203),
                d.expected_master_name().as_deref(),
                d.expected_slave_name().as_deref()
            ),
            (Some(d), Some("MPD0103"), Some("SPD0203"))
        );
        let cur = CurrentIdentity {
            master_vid: 0xC103,
            slave_vid: Some(0xC203),
        };
        assert_eq!(
            random_real_device(&cur, None, Some(42)),
            random_real_device(&cur, None, Some(42))
        );
        assert!(random_real_device(&cur, Some(0xC103), Some(42)).is_none());
        assert!(random_real_device(
            &CurrentIdentity {
                master_vid: 0xC103,
                slave_vid: Some(0xC204)
            },
            None,
            Some(42)
        )
        .is_none());
    }
}
