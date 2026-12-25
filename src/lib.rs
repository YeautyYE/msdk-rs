//! # msdk-rs — Cross-platform native Rust driver for Yijianshu (Feiyilai / msdk) HID boxes
//!
//! Direct 65-byte feature-report HID communication (`usagePage = 0xFFA0`, `usage = 1`)
//! with zero proprietary DLL dependency. Factory default VID/PID values are
//! `0xC216`/`0x0102` (slave `0xC216`/`0x0209`) for dual-head boxes and `0xC216`/`0x0301`
//! for single-head boxes; [`OpenOptions::default`] discovers any attached box by HID
//! fingerprint regardless of custom VID/PID. Windows uses `windows-sys`; `--features mock`
//! enables an in-memory firmware simulator on macOS, Linux, and Windows.

#![forbid(unsafe_op_in_unsafe_fn)]
#![warn(missing_docs)]

mod device;
pub mod discovery;
pub mod error;
pub mod hid;
pub mod humanized;
pub mod keys;
#[cfg(feature = "mock")]
pub mod mock;
pub mod profile;
pub mod protocol;
pub mod realdev;
pub mod sequence;
pub mod usbreset;

pub use crate::device::config::validate_vid_pid_args;
pub use crate::device::identity::{
    check_vid_class, AppliedRealDevice, DeviceIdentity, SavedIdentity,
};
pub use crate::device::keyboard::{ascii_key, KeyboardState};
pub use crate::device::mouse::{abs_coord_to_hid, segment_move_delta, MoveSegments};
pub use crate::device::{open, Device};
pub use crate::error::{MsdkError, MsdkResult};
pub use crate::hid::{is_device_gone_code, parse_vid_pid_from_path, HidTransport};
pub use crate::humanized::{HumanStyle, Humanizer};
pub use crate::keys::{Hotkey, Key, MouseButton, Vk};
pub use crate::protocol::{
    build_abs_cfg_frames, build_vid_pid_frames, correct_factory_readback, is_mdy_supported,
    parse_info_table, InfoTable, ProtocolError,
};

/// How to select a box when calling [`open`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenMode {
    /// Open the first matching master head.
    Scan,
    /// Open the 1-based Nth matching device.
    Port(u8),
    /// Open by explicit master VID/PID (overrides [`OpenOptions::vid`]/[`OpenOptions::pid`]).
    VidPid {
        /// Target master VID.
        vid: u16,
        /// Target master PID.
        pid: u16,
    },
}

/// Options controlling discovery, worker threading, timeout, and reconnect behavior.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenOptions {
    /// Device selection mode.
    pub mode: OpenMode,
    /// Optional master VID filter for `Scan`/`Port` (`None` = auto-discover by HID fingerprint).
    pub vid: Option<u16>,
    /// Optional master PID filter for `Scan`/`Port` (`None` = auto-discover by HID fingerprint).
    pub pid: Option<u16>,
    /// Use a dedicated I/O worker thread on Windows (default `true`).
    pub io_thread: bool,
    /// Raise the I/O worker thread to `THREAD_PRIORITY_TIME_CRITICAL` on Windows.
    pub high_priority: bool,
    /// Optional per-command timeout for OVERLAPPED GET requests.
    pub command_timeout: Option<std::time::Duration>,
    /// Periodically issue idle keepalive `GetFeature` calls on Windows.
    pub keepalive: bool,
    /// Attempt one automatic reconnect on disconnect errors.
    pub auto_reconnect: bool,
}

impl Default for OpenOptions {
    fn default() -> Self {
        Self {
            mode: OpenMode::Scan,
            vid: None,
            pid: None,
            io_thread: true,
            high_priority: true,
            command_timeout: None,
            keepalive: true,
            auto_reconnect: false,
        }
    }
}

/// Transport I/O counters for watchdogs and health monitoring.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct IoStats {
    /// Successfully completed commands.
    pub commands_ok: u64,
    /// Number of `0xCC` busy re-reads performed.
    pub busy_retries: u64,
    /// Number of transport I/O errors observed.
    pub io_errors: u64,
    /// Number of command timeouts.
    pub timeouts: u64,
    /// Number of idle keepalive probes completed.
    pub keepalives: u64,
}

/// Diagnostic snapshot returned by [`Device::diagnostics`].
#[derive(Debug, Clone)]
pub struct DeviceDiagnostics {
    /// Device serial number.
    pub serial: String,
    /// Master head VID.
    pub master_vid: u16,
    /// Master head PID.
    pub master_pid: u16,
    /// Slave head VID, if present.
    pub slave_vid: Option<u16>,
    /// Slave head PID, if present.
    pub slave_pid: Option<u16>,
    /// Absolute move pixel calibration offset.
    pub calibration: (i32, i32),
    /// Session absolute-mode flag.
    pub abs_enabled: bool,
    /// Configured resolution `(width, height)`.
    pub resolution: (u32, u32),
    /// Transport I/O counters.
    pub stats: IoStats,
    /// Most recent error `(unix_secs, message)`.
    pub last_error: Option<(u64, String)>,
}

/// Maps a Windows virtual-key code to its HID usage (`0` if unsupported).
#[inline]
pub fn vk_to_hid(vk: u8) -> u8 {
    vk_table::TRANSLATE[vk as usize]
}

/// Returns the boot-protocol modifier bit for modifier keys (`0xE0..=0xE7`), else `0`.
#[inline]
pub fn vk_modifier_bit(vk: u8) -> u8 {
    let u = vk_to_hid(vk);
    if (0xE0..=0xE7).contains(&u) {
        1 << (u - 0xE0)
    } else {
        0
    }
}

pub(crate) mod vk_table {
    pub const TRANSLATE: [u8; 256] = [
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x2A, 0x2B, 0x00, 0x00, 0x00, 0x28, 0x00,
        0x00, 0xE1, 0xE0, 0xE2, 0x48, 0x39, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x29, 0x00, 0x00,
        0x00, 0x00, 0x2C, 0x4B, 0x4E, 0x4D, 0x4A, 0x50, 0x52, 0x4F, 0x51, 0x00, 0x00, 0x00, 0x46,
        0x49, 0x4C, 0x00, 0x27, 0x1E, 0x1F, 0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0A, 0x0B, 0x0C, 0x0D,
        0x0E, 0x0F, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1A, 0x1B, 0x1C,
        0x1D, 0xE3, 0xE7, 0x00, 0x00, 0x00, 0x62, 0x59, 0x5A, 0x5B, 0x5C, 0x5D, 0x5E, 0x5F, 0x60,
        0x61, 0x55, 0x57, 0x58, 0x56, 0x63, 0x54, 0x3A, 0x3B, 0x3C, 0x3D, 0x3E, 0x3F, 0x40, 0x41,
        0x42, 0x43, 0x44, 0x45, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x53, 0x47, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xE1, 0xE5, 0xE0, 0xE4, 0xE2,
        0xE6, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x33, 0x2E, 0x36, 0x2D, 0x37, 0x38, 0x35, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x2F, 0x31, 0x30, 0x34, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00,
    ];
}

/// Field selector for [`Device::get_vid_pid`] (`M_GetVidPid`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VidPidField {
    /// Master head VID.
    MasterVid = 1,
    /// Master head PID.
    MasterPid = 2,
    /// Slave head VID.
    SlaveVid = 3,
    /// Slave head PID.
    SlavePid = 4,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vk_translate_spots() {
        assert_eq!(
            (
                vk_to_hid(0x41),
                vk_to_hid(0x31),
                vk_to_hid(0x20),
                vk_to_hid(0x0D)
            ),
            (0x04, 0x1E, 0x2C, 0x28)
        );
        assert_eq!(
            (
                vk_to_hid(0x25),
                vk_to_hid(0x90),
                vk_to_hid(0xA0),
                vk_to_hid(0xA1),
                vk_to_hid(0x7C)
            ),
            (0x50, 0x53, 0xE1, 0xE5, 0)
        );
        assert_eq!(
            (
                vk_modifier_bit(0xA0),
                vk_modifier_bit(0xA1),
                vk_modifier_bit(0x41)
            ),
            (0x02, 0x20, 0)
        );
    }
}
