//! Online HID device discovery with zero-allocation VID/PID path filtering.

/// Static identity metadata for a discovered HID interface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceInfo {
    /// Device interface path (`\\?\hid#...`).
    pub path: String,
    /// Parsed VID.
    pub vid: u16,
    /// Parsed PID.
    pub pid: u16,
    /// Firmware version (`0` if attributes could not be opened/read).
    pub version: u16,
    /// HID usage page (`0xFFA0` for msdk master interface).
    pub usage_page: u16,
    /// HID usage (`1` for msdk master interface).
    pub usage: u16,
    /// Feature report byte length including report id (`65` for msdk boxes).
    pub feature_report_len: u16,
}

/// Enumerates online HID devices matching optional `vid` / `pid` filters.
pub fn list_devices(vid: Option<u16>, pid: Option<u16>) -> Vec<DeviceInfo> {
    crate::hid::enumerate_all_paths()
        .into_iter()
        .filter_map(|path| probe_device(path, vid, pid))
        .collect()
}

fn probe_device(path: String, vid: Option<u16>, pid: Option<u16>) -> Option<DeviceInfo> {
    let (p_vid, p_pid) = crate::hid::parse_vid_pid_from_path(&path)?;
    if vid.is_some_and(|v| p_vid != v) || pid.is_some_and(|p| p_pid != p) {
        return None;
    }
    let mut info = DeviceInfo {
        path,
        vid: p_vid,
        pid: p_pid,
        version: 0,
        usage_page: 0,
        usage: 0,
        feature_report_len: 0,
    };
    if let Ok(dev) = crate::hid::open_hid_path(&info.path) {
        if let Ok(a) = dev.attributes() {
            info.version = a.version;
        }
        if let Ok(c) = dev.caps() {
            info.usage_page = c.usage_page;
            info.usage = c.usage;
            info.feature_report_len = c.feature_report_len;
        }
    }
    Some(info)
}

/// Returns only confirmed msdk master interfaces (`usage_page == 0xFFA0 && usage == 1`).
pub fn list_boxes() -> Vec<DeviceInfo> {
    list_devices(None, None)
        .into_iter()
        .filter(|d| d.usage_page == 0xFFA0 && d.usage == 1)
        .collect()
}

/// Returns devices resembling msdk boxes that are absent from [`crate::realdev::KNOWN_REAL_DEVICES`].
pub fn list_unknown_boxes() -> Vec<DeviceInfo> {
    list_devices(None, None)
        .into_iter()
        .filter(|d| {
            let looks_like_box = d.usage_page == 0xFFA0 || (0xC100..=0xC3FF).contains(&d.vid);
            looks_like_box && crate::realdev::identify(d.vid, d.pid).is_none()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[cfg(feature = "mock")]
    use super::*;

    #[cfg(feature = "mock")]
    #[test]
    fn mock_discovery_filters_and_boxes() {
        crate::mock::set_enabled(true);
        let devices = list_devices(Some(0xC103), None);
        assert_eq!(devices.len(), 1);
        let d = &devices[0];
        assert_eq!(
            (
                d.vid,
                d.pid,
                d.version,
                d.usage_page,
                d.usage,
                d.feature_report_len
            ),
            (0xC103, 0x0103, 0x7407, 0xFFA0, 1, 65)
        );
        assert!(list_devices(Some(0x0000), None).is_empty());
        assert_eq!(list_boxes().len(), 1);
        assert!(list_unknown_boxes().is_empty());
    }
}
