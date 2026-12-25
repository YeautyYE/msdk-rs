//! USB soft-reset (re-enumeration) helpers via Windows `cfgmgr32`.

use std::fmt;
use std::time::{Duration, Instant};

/// Error returned by USB re-enumeration helpers.
#[derive(Debug, Clone)]
pub enum UsbResetError {
    /// Failed to locate a devnode (`CM_Locate_DevNodeW`).
    Locate(String),
    /// Failed to query parent devnode (`CM_Get_Parent`).
    Parent(String),
    /// Failed to re-enumerate a devnode (`CM_Reenumerate_DevNode`).
    Reenumerate(String),
    /// Timed out waiting for the device to reappear.
    ReappearTimeout {
        /// Expected VID.
        vid: u16,
        /// Expected PID.
        pid: u16,
        /// Configured wait timeout.
        waited: Duration,
    },
}

impl fmt::Display for UsbResetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Locate(m) => write!(f, "定位 devnode 失败：{m}"),
            Self::Parent(m) => write!(f, "取父 devnode 失败：{m}"),
            Self::Reenumerate(m) => write!(f, "重枚举命令失败：{m}"),
            Self::ReappearTimeout { vid, pid, waited } => write!(
                f,
                "等待设备重新出现超时（VID={vid:04X} PID={pid:04X}, waited={waited:?}）"
            ),
        }
    }
}
impl std::error::Error for UsbResetError {}

/// Locates a present device node from an instance ID or HID interface path.
pub fn locate_devnode(instance_path: &str) -> Result<u32, UsbResetError> {
    let id = normalize_instance_id(instance_path);
    if id.is_empty() {
        return Err(UsbResetError::Locate(format!(
            "empty instance path: {instance_path:?}"
        )));
    }
    imp::locate_devnode(&to_wide(&id))
}
/// Returns the parent devnode of `dn`.
pub fn parent_devnode(dn: u32) -> Result<u32, UsbResetError> {
    imp::get_parent(dn)
}
/// Synchronously re-enumerates `dn`.
pub fn reenumerate(dn: u32) -> Result<(), UsbResetError> {
    imp::reenumerate(dn)
}
/// Re-enumerates the parent USB node for a HID interface path, falling back to the node itself.
pub fn reenumerate_hid(path: &str) -> Result<(), UsbResetError> {
    let dn = locate_devnode(path)?;
    if let Ok(parent) = parent_devnode(dn) {
        if reenumerate(parent).is_ok() {
            return Ok(());
        }
    }
    reenumerate(dn)
}
/// Polls until a device matching `(vid, pid)` reappears or `timeout` elapses.
pub fn wait_reappear(vid: u16, pid: u16, timeout: Duration) -> Result<String, UsbResetError> {
    const STEP: Duration = Duration::from_millis(500);
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(path) = crate::hid::find_all_hid_paths(vid, pid).into_iter().next() {
            return Ok(path);
        }
        let now = Instant::now();
        if now >= deadline {
            return Err(UsbResetError::ReappearTimeout {
                vid,
                pid,
                waited: timeout,
            });
        }
        std::thread::sleep(STEP.min(deadline.saturating_duration_since(now)));
    }
}
/// Encodes `s` as NUL-terminated UTF-16.
pub fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}
/// Strips `\\?\` prefix and trailing `#{GUID}` segment and uppercases the instance ID.
pub fn normalize_instance_id(path: &str) -> String {
    let s = path.strip_prefix(r"\\?\").unwrap_or(path);
    if let Some((head, tail)) = s.rsplit_once('#') {
        if tail.starts_with('{') && tail.ends_with('}') {
            return head.to_ascii_uppercase();
        }
    }
    s.to_ascii_uppercase()
}

#[cfg(windows)]
mod imp {
    use super::UsbResetError;
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
        CM_Get_Parent, CM_Locate_DevNodeW, CM_Reenumerate_DevNode, CM_LOCATE_DEVNODE_NORMAL,
        CM_REENUMERATE_SYNCHRONOUS, CR_SUCCESS,
    };
    pub(super) fn locate_devnode(wide: &[u16]) -> Result<u32, UsbResetError> {
        let mut dn = 0u32;
        // SAFETY: `wide` is NUL-terminated UTF-16 alive across the call; `dn` is writable.
        let ret = unsafe { CM_Locate_DevNodeW(&mut dn, wide.as_ptr(), CM_LOCATE_DEVNODE_NORMAL) };
        (ret == CR_SUCCESS)
            .then_some(dn)
            .ok_or_else(|| UsbResetError::Locate(format!("CM_Locate_DevNodeW={ret}")))
    }
    pub(super) fn get_parent(dn: u32) -> Result<u32, UsbResetError> {
        let mut parent = 0u32;
        // SAFETY: `parent` is writable stack storage and `dn` is a valid devinst.
        let ret = unsafe { CM_Get_Parent(&mut parent, dn, 0) };
        (ret == CR_SUCCESS)
            .then_some(parent)
            .ok_or_else(|| UsbResetError::Parent(format!("CM_Get_Parent={ret}")))
    }
    pub(super) fn reenumerate(dn: u32) -> Result<(), UsbResetError> {
        // SAFETY: `dn` is a valid devinst; synchronous flag waits for completion.
        let ret = unsafe { CM_Reenumerate_DevNode(dn, CM_REENUMERATE_SYNCHRONOUS) };
        (ret == CR_SUCCESS)
            .then_some(())
            .ok_or_else(|| UsbResetError::Reenumerate(format!("CM_Reenumerate_DevNode={ret}")))
    }
}

#[cfg(not(windows))]
mod imp {
    use super::UsbResetError;
    pub(super) fn locate_devnode(_: &[u16]) -> Result<u32, UsbResetError> {
        Err(UsbResetError::Locate(
            "USB re-enumeration requires Windows".into(),
        ))
    }
    pub(super) fn get_parent(_: u32) -> Result<u32, UsbResetError> {
        Err(UsbResetError::Parent(
            "USB re-enumeration requires Windows".into(),
        ))
    }
    pub(super) fn reenumerate(_: u32) -> Result<(), UsbResetError> {
        Err(UsbResetError::Reenumerate(
            "USB re-enumeration requires Windows".into(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wide_normalize_and_mock_wait() {
        assert_eq!(to_wide("ab"), vec![0x61, 0x62, 0]);
        assert_eq!(
            normalize_instance_id(r"\\?\hid#vid_c103&pid_0103#6&0#{6ac27878-0000}"),
            "HID#VID_C103&PID_0103#6&0"
        );
        #[cfg(feature = "mock")]
        {
            crate::mock::set_enabled(true);
            assert!(wait_reappear(0xC103, 0x0103, Duration::from_secs(5))
                .unwrap()
                .to_ascii_lowercase()
                .contains("vid_c103"));
        }
    }
}
