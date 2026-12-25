//! Human-readable, dependency-free `key=value` device profile persistence.

use std::path::Path;

use crate::{Device, MsdkResult};

/// Session configuration snapshot that can be saved, loaded, and applied to a [`Device`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DeviceProfile {
    /// Configured resolution `(width, height)`, if recorded.
    pub resolution: Option<(u32, u32)>,
    /// Absolute move pixel calibration offset, if recorded.
    pub calibration: Option<(i32, i32)>,
    /// Desired absolute-move mode flag.
    pub abs_enabled: bool,
    /// Optional single-line note (newlines folded to spaces on serialization).
    pub note: String,
}

impl DeviceProfile {
    /// Serializes the profile as deterministic `key=value` lines.
    #[expect(
        clippy::inherent_to_string,
        reason = "preserves established public method signature"
    )]
    pub fn to_string(&self) -> String {
        let mut s = String::with_capacity(128);
        s.push_str("# msdk-rs profile\nversion=1\n");
        if let Some((w, h)) = self.resolution {
            s.push_str(&format!("resolution={w},{h}\n"));
        }
        if let Some((dx, dy)) = self.calibration {
            s.push_str(&format!("calibration={dx},{dy}\n"));
        }
        s.push_str(&format!(
            "abs_enabled={}\nnote={}\n",
            self.abs_enabled,
            self.note.replace(['\r', '\n'], " ")
        ));
        s
    }

    /// Parses profile text (`version=1` required; unknown keys ignored; malformed known keys rejected).
    pub fn parse(s: &str) -> Option<Self> {
        let (mut out, mut version_seen) = (Self::default(), false);
        for raw in s.lines() {
            parse_line(&mut out, &mut version_seen, raw)?;
        }
        version_seen.then_some(out)
    }

    /// Writes the profile to `path` (UTF-8 without BOM).
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        std::fs::write(path, self.to_string())
    }

    /// Reads and parses a profile file, returning `InvalidData` on schema/version errors.
    pub fn load(path: &Path) -> std::io::Result<Self> {
        let text = std::fs::read_to_string(path)?;
        Self::parse(&text)
            .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidData, "invalid profile"))
    }

    /// Applies resolution and calibration (propagating errors), then best-effort `set_abs_cfg`.
    pub fn apply(&self, dev: &Device) -> MsdkResult<()> {
        if let Some((w, h)) = self.resolution {
            dev.resolution_used(w as i32, h as i32)?;
        }
        if let Some((dx, dy)) = self.calibration {
            dev.set_calibration(dx, dy)?;
        }
        drop(dev.set_abs_cfg(self.abs_enabled));
        Ok(())
    }

    /// Captures the current resolution, calibration, and absolute-mode state from `dev`.
    #[expect(
        clippy::disallowed_methods,
        reason = "profile capture treats unreadable abs_enabled as false"
    )]
    pub fn capture(dev: &Device) -> MsdkResult<Self> {
        let (rw, rh) = dev.resolution();
        let abs_enabled = dev.get_abs_cfg().unwrap_or(false);
        Ok(Self {
            resolution: (rw > 0 && rh > 0).then_some((rw as u32, rh as u32)),
            calibration: Some(dev.calibration()),
            abs_enabled,
            note: String::new(),
        })
    }
}

fn parse_line(out: &mut DeviceProfile, version_seen: &mut bool, raw: &str) -> Option<()> {
    let line = raw.trim_start_matches('\u{feff}').trim();
    if line.is_empty() || line.starts_with('#') {
        return Some(());
    }
    let (key, value) = line.split_once('=')?;
    if key == "version" {
        *version_seen = true;
        return (value == "1").then_some(());
    }
    apply_field(out, key, value)
}

fn apply_field(out: &mut DeviceProfile, key: &str, value: &str) -> Option<()> {
    match key {
        "resolution" => {
            let (a, b) = split_pair(value)?;
            out.resolution = Some((parse_opt(a)?, parse_opt(b)?));
        }
        "calibration" => {
            let (a, b) = split_pair(value)?;
            out.calibration = Some((parse_opt(a)?, parse_opt(b)?));
        }
        "abs_enabled" => {
            out.abs_enabled = match value {
                "true" => true,
                "false" => false,
                _ => return None,
            }
        }
        "note" => out.note = value.to_owned(),
        _ => {}
    }
    Some(())
}

fn split_pair(value: &str) -> Option<(&str, &str)> {
    let (a, b) = value.split_once(',')?;
    Some((a.trim(), b.trim()))
}

#[expect(
    clippy::disallowed_methods,
    reason = "profile parser rejects invalid numbers by returning None"
)]
fn parse_opt<T: std::str::FromStr>(s: &str) -> Option<T> {
    s.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_file_roundtrip() {
        let p = DeviceProfile {
            resolution: Some((2560, 1600)),
            calibration: Some((3, -2)),
            abs_enabled: true,
            note: "a\nb\rc".into(),
        };
        let back = DeviceProfile::parse(&p.to_string()).unwrap();
        assert_eq!(
            (back.note.as_str(), back.resolution),
            ("a b c", Some((2560, 1600)))
        );
        assert_eq!(
            DeviceProfile::parse(&DeviceProfile::default().to_string()),
            Some(DeviceProfile::default())
        );
        assert!(
            DeviceProfile::parse("version=2\n").is_none()
                && DeviceProfile::parse("abs_enabled=true\n").is_none()
        );
        let path = std::env::temp_dir().join(format!("msdk_prof_{}.prof", std::process::id()));
        p.save(&path).unwrap();
        assert_eq!(DeviceProfile::load(&path).unwrap().note, "a b c");
        std::fs::remove_file(&path).unwrap();
    }

    #[cfg(feature = "mock")]
    #[test]
    fn mock_capture_and_apply() {
        let dev = Device::from_transport(
            std::sync::Arc::new(crate::mock::MockTransport::new()),
            crate::OpenOptions::default(),
        )
        .unwrap();
        dev.resolution_used(1920, 1080).unwrap();
        dev.set_calibration(5, -3).unwrap();
        let p = DeviceProfile::capture(&dev).unwrap();
        let dst = Device::from_transport(
            std::sync::Arc::new(crate::mock::MockTransport::new()),
            crate::OpenOptions::default(),
        )
        .unwrap();
        p.apply(&dst).unwrap();
        assert_eq!(
            (dst.resolution(), dst.calibration()),
            ((1920, 1080), (5, -3))
        );
        assert!(DeviceProfile {
            resolution: Some((0, 0)),
            ..Default::default()
        }
        .apply(&dst)
        .is_err());
    }
}
