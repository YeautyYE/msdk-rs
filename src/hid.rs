//! Cross-platform HID transport abstraction and Windows native backend.
//!
//! All `unsafe` code is isolated inside `#[cfg(windows)] mod win_hid`, one operation per block.

use std::fmt;

/// Fixed 65-byte feature report length (1-byte report id + 64-byte payload).
pub const FEATURE_REPORT_LEN: usize = 65;

/// Transport-layer error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HidError {
    /// No matching device found during enumeration.
    NotFound(String),
    /// Failed to open a device handle.
    Open(String),
    /// Underlying HID / OS I/O error.
    Io(String),
    /// OVERLAPPED IOCTL timed out (milliseconds).
    TimedOut(u32),
    /// Device disconnected / invalidated (raw OS error code).
    DeviceGone(u32),
    /// Invalid buffer length or unsupported device capability.
    Invalid(String),
    /// Null/empty handle sentinel.
    Null,
}

impl fmt::Display for HidError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound(m) => write!(f, "未找到 HID 设备：{m}"),
            Self::Open(m) => write!(f, "打开 HID 设备失败：{m}"),
            Self::Io(m) => write!(f, "HID 调用失败：{m}"),
            Self::TimedOut(ms) => write!(f, "HID I/O 超时（{ms}ms，已尝试取消）"),
            Self::DeviceGone(code) => write!(f, "HID 设备已掉线（last_error={code}）"),
            Self::Invalid(m) => write!(f, "HID 参数/能力非法：{m}"),
            Self::Null => write!(f, "HID 句柄为空"),
        }
    }
}
impl std::error::Error for HidError {}

/// HID device attributes (`HidD_GetAttributes`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HidAttributes {
    /// Vendor ID.
    pub vid: u16,
    /// Product ID.
    pub pid: u16,
    /// Firmware version number.
    pub version: u16,
}

/// HID collection capabilities (`HidP_GetCaps`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HidCaps {
    /// HID usage page (`0xFFA0` for msdk master interface).
    pub usage_page: u16,
    /// HID usage (`1` for msdk master interface).
    pub usage: u16,
    /// Input report byte length including report id.
    pub input_report_len: u16,
    /// Output report byte length including report id.
    pub output_report_len: u16,
    /// Feature report byte length including report id (`65`).
    pub feature_report_len: u16,
}

/// Platform-agnostic 65-byte feature-report transport.
pub trait HidTransport: Send + Sync {
    /// Executes one request/response transaction (`SetFeature` + `GetFeature`).
    fn transact(
        &self,
        frame: &[u8; FEATURE_REPORT_LEN],
    ) -> Result<[u8; FEATURE_REPORT_LEN], HidError>;
    /// Reads the host cursor position (optional; used by `move_r2`/`move_to2`).
    fn cursor_pos(&self) -> Result<(i32, i32), HidError> {
        Err(HidError::Invalid(
            "cursor_pos not supported by this transport".into(),
        ))
    }
    /// Returns a snapshot of transport I/O counters.
    fn stats(&self) -> crate::IoStats {
        crate::IoStats::default()
    }
    /// Returns the most recent transport error `(unix_secs, message)`.
    fn last_error(&self) -> Option<(u64, String)> {
        None
    }
}

/// Classifies Windows error codes indicating device removal / surprise disconnect.
#[inline]
pub const fn is_device_gone_code(code: u32) -> bool {
    matches!(code, 2 | 5 | 31 | 433 | 1167 | 1617)
}

/// Zero-allocation case-insensitive parser for `vid_<hex>` and `pid_<hex>` in a HID path.
pub fn parse_vid_pid_from_path(path: &str) -> Option<(u16, u16)> {
    let b = path.as_bytes();
    Some((hex_after_ci(b, b"vid_")?, hex_after_ci(b, b"pid_")?))
}

fn hex_after_ci(haystack: &[u8], needle: &[u8]) -> Option<u16> {
    let start = haystack
        .windows(needle.len())
        .position(|w| w.eq_ignore_ascii_case(needle))?
        + needle.len();
    let (mut val, mut digits) = (0u32, 0usize);
    for &ch in haystack.get(start..)? {
        let Some(d) = hex_digit(ch) else { break };
        val = val.checked_mul(16)?.checked_add(d)?;
        if val > u32::from(u16::MAX) {
            return None;
        }
        digits += 1;
    }
    (digits > 0).then_some(val as u16)
}

#[inline]
const fn hex_digit(ch: u8) -> Option<u32> {
    match ch {
        b'0'..=b'9' => Some((ch - b'0') as u32),
        b'a'..=b'f' => Some((ch - b'a' + 10) as u32),
        b'A'..=b'F' => Some((ch - b'A' + 10) as u32),
        _ => None,
    }
}

pub(crate) fn path_prefilter_matches(path: &str, vid: u16, pid: u16) -> bool {
    parse_vid_pid_from_path(path).is_none_or(|(v, p)| v == vid && p == pid)
}

/// Packs a payload or full 65-byte report into a fixed feature-report buffer.
pub fn pack_feature(report: &[u8]) -> Result<[u8; FEATURE_REPORT_LEN], HidError> {
    if report.len() > FEATURE_REPORT_LEN {
        return Err(HidError::Invalid(format!(
            "set_feature payload too long: {} > {FEATURE_REPORT_LEN}",
            report.len()
        )));
    }
    let mut buf = [0u8; FEATURE_REPORT_LEN];
    if report.len() == FEATURE_REPORT_LEN {
        buf.copy_from_slice(report);
    } else if let Some(dst) = buf.get_mut(1..1 + report.len()) {
        dst.copy_from_slice(report);
    }
    Ok(buf)
}

#[cfg(feature = "mock")]
const fn mock_attrs() -> HidAttributes {
    HidAttributes {
        vid: crate::mock::VID,
        pid: crate::mock::PID,
        version: crate::mock::VERSION,
    }
}

#[cfg(feature = "mock")]
const fn mock_caps() -> HidCaps {
    HidCaps {
        usage_page: 0xFFA0,
        usage: 1,
        input_report_len: 1025,
        output_report_len: 65,
        feature_report_len: 65,
    }
}

#[cfg(windows)]
pub use win_hid::{
    enumerate_all_paths, find_all_hid_paths, find_hid_path, open_hid, open_hid_path,
    open_hid_path_ol, system_cursor_pos, HidDevice, HidOverlapped,
};

#[cfg(windows)]
#[expect(
    clippy::excessive_nesting,
    reason = "Windows SetupAPI/HID FFI wrapper keeps RAII guards and unsafe calls co-located"
)]
mod win_hid {
    use super::{
        is_device_gone_code, pack_feature, path_prefilter_matches, HidAttributes, HidCaps,
        HidError, FEATURE_REPORT_LEN,
    };
    use std::{ffi::c_void, mem::size_of, ptr, time::Duration};
    use windows_sys::core::GUID;
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
        SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW,
        SetupDiGetDeviceInterfaceDetailW, DIGCF_DEVICEINTERFACE, DIGCF_PRESENT,
        SP_DEVICE_INTERFACE_DATA, SP_DEVICE_INTERFACE_DETAIL_DATA_W,
    };
    use windows_sys::Win32::Devices::HumanInterfaceDevice::{
        HidD_FreePreparsedData, HidD_GetAttributes, HidD_GetFeature, HidD_GetHidGuid,
        HidD_GetPreparsedData, HidD_SetFeature, HidP_GetCaps, HIDD_ATTRIBUTES, HIDP_CAPS,
        HIDP_STATUS_SUCCESS,
    };
    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_INSUFFICIENT_BUFFER, ERROR_IO_PENDING,
        ERROR_NO_MORE_ITEMS, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE, POINT,
        TRUE, WAIT_FAILED, WAIT_TIMEOUT,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ,
        FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows_sys::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
    use windows_sys::Win32::System::IO::{
        CancelIoEx, DeviceIoControl, GetOverlappedResult, OVERLAPPED,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;

    const IOCTL_HID_GET_FEATURE: u32 = 0x000B_0192;
    const WAIT_INFINITE: u32 = 0xFFFF_FFFF;

    /// Opened HID device handle with RAII `CloseHandle` and shared read/write access.
    #[derive(Debug)]
    pub struct HidDevice(isize);
    /// OVERLAPPED-capable HID handle used by the dedicated I/O worker thread.
    #[derive(Debug)]
    pub struct HidOverlapped(isize);

    impl HidDevice {
        /// Raw Windows `HANDLE` (still owned by `self`).
        #[inline]
        pub fn raw_handle(&self) -> isize {
            self.0
        }
        /// Reads VID/PID/version via `HidD_GetAttributes`.
        #[inline]
        pub fn attributes(&self) -> Result<HidAttributes, HidError> {
            #[cfg(feature = "mock")]
            if crate::mock::enabled() {
                return Ok(super::mock_attrs());
            }
            let mut a = HIDD_ATTRIBUTES {
                Size: size_of::<HIDD_ATTRIBUTES>() as u32,
                VendorID: 0,
                ProductID: 0,
                VersionNumber: 0,
            };
            // SAFETY: `self.0` is valid and `a.Size` matches `HIDD_ATTRIBUTES`.
            if !unsafe { HidD_GetAttributes(self.0 as HANDLE, &mut a) } {
                return Err(HidError::Io(format!(
                    "HidD_GetAttributes failed: {}",
                    last_error()
                )));
            }
            Ok(HidAttributes {
                vid: a.VendorID,
                pid: a.ProductID,
                version: a.VersionNumber,
            })
        }
        /// Reads usage page, usage, and report byte lengths via `HidP_GetCaps`.
        #[inline]
        pub fn caps(&self) -> Result<HidCaps, HidError> {
            read_caps(self.0)
        }
        /// Writes a payload or full 65-byte feature report (`report[0]` forced to `0`).
        #[inline]
        pub fn set_feature(&self, report: &[u8]) -> Result<(), HidError> {
            let mut buf = pack_feature(report)?;
            buf[0] = 0;
            self.set_feature_frame(&buf)
        }
        /// Writes a pre-packed 65-byte feature report frame.
        #[inline]
        pub fn set_feature_frame(&self, buf: &[u8; FEATURE_REPORT_LEN]) -> Result<(), HidError> {
            win_set_feature(self.0, buf)
        }
        /// Reads up to 65 bytes of a feature report into `report`.
        #[inline]
        pub fn get_feature(&self, report: &mut [u8]) -> Result<(), HidError> {
            if report.is_empty() || report.len() > FEATURE_REPORT_LEN {
                return Err(HidError::Invalid(format!(
                    "get_feature length must be 1..={FEATURE_REPORT_LEN}"
                )));
            }
            let mut buf = [0u8; FEATURE_REPORT_LEN];
            self.get_feature_frame(&mut buf)?;
            if let Some(src) = buf.get(..report.len()) {
                report.copy_from_slice(src);
            }
            Ok(())
        }
        /// Reads a 65-byte feature report frame.
        #[inline]
        pub fn get_feature_frame(
            &self,
            buf: &mut [u8; FEATURE_REPORT_LEN],
        ) -> Result<(), HidError> {
            #[cfg(feature = "mock")]
            if crate::mock::enabled() {
                *buf = crate::mock::firmware()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .get_feature();
                return Ok(());
            }
            // SAFETY: `buf` is a live writable 65-byte buffer.
            if !unsafe {
                HidD_GetFeature(
                    self.0 as HANDLE,
                    buf.as_mut_ptr().cast::<c_void>(),
                    FEATURE_REPORT_LEN as u32,
                )
            } {
                return Err(classify_err("HidD_GetFeature", last_error()));
            }
            Ok(())
        }
        /// Reads the host cursor position via `GetCursorPos`.
        #[inline]
        pub fn get_cursor_pos(&self) -> Result<(i32, i32), HidError> {
            system_cursor_pos()
        }
    }
    impl Drop for HidDevice {
        fn drop(&mut self) {
            close_handle(self.0);
        }
    }

    impl HidOverlapped {
        /// Raw Windows `HANDLE` (still owned by `self`).
        #[inline]
        pub fn raw_handle(&self) -> isize {
            self.0
        }
        /// Sends a 65-byte feature frame (synchronous write per Windows HID stack behavior).
        #[inline]
        pub fn set_feature_frame_ol(
            &self,
            buf: &[u8; FEATURE_REPORT_LEN],
            _timeout: Option<Duration>,
        ) -> Result<(), HidError> {
            win_set_feature(self.0, buf)
        }
        /// Reads a 65-byte feature frame with optional timeout and `CancelIoEx`.
        #[inline]
        pub fn get_feature_frame_ol(
            &self,
            buf: &mut [u8; FEATURE_REPORT_LEN],
            timeout: Option<Duration>,
        ) -> Result<(), HidError> {
            #[cfg(feature = "mock")]
            if crate::mock::enabled() {
                *buf = crate::mock::firmware()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .get_feature();
                return Ok(());
            }
            ioctl_get_ol(self.0, buf, timeout)
        }
        /// Reads HID capabilities on the overlapped handle.
        #[inline]
        pub fn caps(&self) -> Result<HidCaps, HidError> {
            read_caps(self.0)
        }
    }
    impl Drop for HidOverlapped {
        fn drop(&mut self) {
            close_handle(self.0);
        }
    }

    /// Finds the first matching HID interface path, preferring `usage_page=0xFFA0, usage=1`.
    pub fn find_hid_path(vid: u16, pid: u16) -> Result<String, HidError> {
        let paths = enum_hid_paths()?;
        let mut fallback = None;
        for path in &paths {
            if !path_prefilter_matches(path, vid, pid) {
                continue;
            }
            let Ok(dev) = open_hid_path(path) else {
                continue;
            };
            let Ok(a) = dev.attributes() else { continue };
            if a.vid != vid || a.pid != pid {
                continue;
            }
            if matches!(dev.caps(), Ok(c) if c.usage_page == 0xFFA0 && c.usage == 1) {
                return Ok(path.clone());
            }
            if fallback.is_none() {
                fallback = Some(path.clone());
            }
        }
        fallback.ok_or_else(|| {
            HidError::NotFound(format!(
                "VID={vid:04X} PID={pid:04X} not found ({} interfaces)",
                paths.len()
            ))
        })
    }

    /// Enumerates all HID interface paths matching `(vid, pid)`.
    pub fn find_all_hid_paths(vid: u16, pid: u16) -> Vec<String> {
        let Ok(paths) = enum_hid_paths() else {
            return Vec::new();
        };
        paths
            .into_iter()
            .filter(|p| {
                path_prefilter_matches(p, vid, pid)
                    && open_hid_path(p)
                        .is_ok_and(|d| d.attributes().is_ok_and(|a| a.vid == vid && a.pid == pid))
            })
            .collect()
    }

    /// Enumerates all present HID interface paths (empty on error).
    pub fn enumerate_all_paths() -> Vec<String> {
        enum_hid_paths().unwrap_or_else(|_| Vec::new())
    }
    /// Opens a HID interface path in shared read/write mode.
    pub fn open_hid_path(path: &str) -> Result<HidDevice, HidError> {
        open_raw(path, FILE_ATTRIBUTE_NORMAL).map(HidDevice)
    }
    /// Opens a HID interface path with `FILE_FLAG_OVERLAPPED` in shared read/write mode.
    pub fn open_hid_path_ol(path: &str) -> Result<HidOverlapped, HidError> {
        open_raw(path, FILE_ATTRIBUTE_NORMAL | FILE_FLAG_OVERLAPPED).map(HidOverlapped)
    }
    /// Finds and opens the first matching HID interface.
    pub fn open_hid(vid: u16, pid: u16) -> Result<HidDevice, HidError> {
        open_hid_path(&find_hid_path(vid, pid)?)
    }

    /// Reads the host cursor position via `GetCursorPos`.
    pub fn system_cursor_pos() -> Result<(i32, i32), HidError> {
        #[cfg(feature = "mock")]
        if crate::mock::enabled() {
            let (x, y) = crate::mock::firmware()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .cursor;
            return Ok((x as i32, y as i32));
        }
        let mut pos = POINT { x: 0, y: 0 };
        // SAFETY: `pos` points to valid initialized stack memory.
        if unsafe { GetCursorPos(&mut pos) } == 0 {
            return Err(HidError::Io(format!(
                "GetCursorPos failed: {}",
                last_error()
            )));
        }
        Ok((pos.x, pos.y))
    }

    fn win_set_feature(handle: isize, buf: &[u8; FEATURE_REPORT_LEN]) -> Result<(), HidError> {
        #[cfg(feature = "mock")]
        if crate::mock::enabled() {
            crate::mock::firmware()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .set_feature(buf);
            return Ok(());
        }
        // SAFETY: `buf` is a live 65-byte buffer read by the kernel.
        if !unsafe {
            HidD_SetFeature(
                handle as HANDLE,
                buf.as_ptr().cast::<c_void>(),
                FEATURE_REPORT_LEN as u32,
            )
        } {
            return Err(classify_err("HidD_SetFeature", last_error()));
        }
        Ok(())
    }

    fn ioctl_get_ol(
        handle: isize,
        buf: &mut [u8; FEATURE_REPORT_LEN],
        timeout: Option<Duration>,
    ) -> Result<(), HidError> {
        // SAFETY: Anonymous manual-reset non-signaled event.
        let event = unsafe { CreateEventW(ptr::null(), TRUE, 0, ptr::null()) } as isize;
        if is_invalid(event) {
            return Err(HidError::Io(format!(
                "CreateEventW failed: {}",
                last_error()
            )));
        }
        // SAFETY: All-zero `OVERLAPPED` is a valid initial state.
        let mut ol: OVERLAPPED = unsafe { std::mem::zeroed() };
        ol.hEvent = event as *mut c_void;
        let mut ret = 0u32;
        // SAFETY: `buf` and `ol` stay alive through wait/cancel below.
        let ok = unsafe {
            DeviceIoControl(
                handle as HANDLE,
                IOCTL_HID_GET_FEATURE,
                ptr::null(),
                0,
                buf.as_mut_ptr().cast::<c_void>(),
                FEATURE_REPORT_LEN as u32,
                &mut ret,
                &mut ol,
            )
        };
        if ok != 0 {
            close_handle(event);
            return Ok(());
        }
        let err = last_error();
        if err != ERROR_IO_PENDING {
            close_handle(event);
            return Err(classify_err("IOCTL_HID_GET_FEATURE", err));
        }
        let ms = timeout.map_or(WAIT_INFINITE, |t| {
            t.as_millis().min(u128::from(u32::MAX)) as u32
        });
        // SAFETY: `event` is valid.
        let wr = unsafe { WaitForSingleObject(event as HANDLE, ms) };
        if wr == WAIT_TIMEOUT || wr == WAIT_FAILED {
            let e2 = (wr == WAIT_FAILED).then(last_error);
            // SAFETY: `handle` and `ol` are live.
            let _ = unsafe { CancelIoEx(handle as HANDLE, &ol) };
            // SAFETY: Allow brief drain on valid `event`.
            let _ = unsafe { WaitForSingleObject(event as HANDLE, 100) };
            close_handle(event);
            return Err(e2.map_or(HidError::TimedOut(ms), |c| {
                HidError::Io(format!("WaitForSingleObject failed: {c}"))
            }));
        }
        let mut bytes = 0u32;
        // SAFETY: Event signaled; `bWait = 0`.
        let ok2 = unsafe { GetOverlappedResult(handle as HANDLE, &ol, &mut bytes, 0) };
        close_handle(event);
        if ok2 == 0 {
            return Err(classify_err("GetOverlappedResult", last_error()));
        }
        Ok(())
    }

    #[inline]
    fn last_error() -> u32 {
        // SAFETY: `GetLastError` has no preconditions.
        unsafe { GetLastError() }
    }
    #[inline]
    fn is_invalid(h: isize) -> bool {
        h == 0 || h == INVALID_HANDLE_VALUE as isize
    }
    fn close_handle(h: isize) {
        #[cfg(feature = "mock")]
        if crate::mock::enabled() {
            return;
        }
        // SAFETY: `h` is owned and closed once.
        let _ = unsafe { CloseHandle(h as HANDLE) };
    }
    fn classify_err(what: &str, code: u32) -> HidError {
        if is_device_gone_code(code) {
            HidError::DeviceGone(code)
        } else {
            HidError::Io(format!("{what} failed: {code}"))
        }
    }

    fn open_raw(path: &str, flags: u32) -> Result<isize, HidError> {
        if path.is_empty() || path.contains('\0') {
            return Err(HidError::Invalid("invalid HID path".into()));
        }
        #[cfg(feature = "mock")]
        if crate::mock::enabled() {
            return Ok(0xA11CE);
        }
        let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: `wide` is NUL-terminated UTF-16 alive across the call.
        let h = unsafe {
            CreateFileW(
                wide.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                ptr::null(),
                OPEN_EXISTING,
                flags,
                ptr::null_mut(),
            )
        } as isize;
        if is_invalid(h) {
            return Err(HidError::Open(format!(
                "CreateFileW({path:?}) failed: {}",
                last_error()
            )));
        }
        Ok(h)
    }

    fn read_caps(handle: isize) -> Result<HidCaps, HidError> {
        #[cfg(feature = "mock")]
        if crate::mock::enabled() {
            return Ok(super::mock_caps());
        }
        struct Guard(isize);
        impl Drop for Guard {
            fn drop(&mut self) {
                // SAFETY: `self.0` was returned by `HidD_GetPreparsedData`.
                let _ = unsafe { HidD_FreePreparsedData(self.0) };
            }
        }
        let mut p = 0isize;
        // SAFETY: `handle` is open and `p` is writable.
        if !unsafe { HidD_GetPreparsedData(handle as HANDLE, &mut p) } {
            return Err(HidError::Io(format!(
                "HidD_GetPreparsedData failed: {}",
                last_error()
            )));
        }
        if p == 0 {
            return Err(HidError::Null);
        }
        let _g = Guard(p);
        let mut c = HIDP_CAPS::default();
        // SAFETY: `p` is valid and `c` is writable.
        let status = unsafe { HidP_GetCaps(p, &mut c) };
        if status != HIDP_STATUS_SUCCESS {
            return Err(HidError::Invalid(format!(
                "HidP_GetCaps failed: 0x{status:08X}"
            )));
        }
        Ok(HidCaps {
            usage_page: c.UsagePage,
            usage: c.Usage,
            input_report_len: c.InputReportByteLength,
            output_report_len: c.OutputReportByteLength,
            feature_report_len: c.FeatureReportByteLength,
        })
    }

    fn zero_guid() -> GUID {
        GUID {
            data1: 0,
            data2: 0,
            data3: 0,
            data4: [0; 8],
        }
    }

    fn collect_hid_paths(info: isize, guid: &GUID) -> Result<Vec<String>, HidError> {
        let (mut paths, mut first_err, mut idx) = (Vec::new(), None, 0u32);
        loop {
            let mut iface = SP_DEVICE_INTERFACE_DATA {
                cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
                InterfaceClassGuid: zero_guid(),
                Flags: 0,
                Reserved: 0,
            };
            // SAFETY: `info` is valid and `iface.cbSize` is initialized.
            let ok =
                unsafe { SetupDiEnumDeviceInterfaces(info, ptr::null(), guid, idx, &mut iface) };
            if ok == 0 {
                let err = last_error();
                if err == ERROR_NO_MORE_ITEMS {
                    break;
                }
                return Err(HidError::Io(format!(
                    "SetupDiEnumDeviceInterfaces(#{idx}) failed: {err}"
                )));
            }
            match interface_path(info, &iface) {
                Ok(p) => paths.push(p),
                Err(e) if first_err.is_none() => first_err = Some(e),
                Err(_) => {}
            }
            idx += 1;
        }
        if paths.is_empty() {
            return Err(first_err
                .unwrap_or_else(|| HidError::NotFound("no HID interfaces enumerated".into())));
        }
        Ok(paths)
    }

    fn enum_hid_paths() -> Result<Vec<String>, HidError> {
        #[cfg(feature = "mock")]
        if crate::mock::enabled() {
            return Ok(vec![crate::mock::MOCK_PATH.to_owned()]);
        }
        let mut guid = zero_guid();
        // SAFETY: `guid` is writable storage.
        unsafe { HidD_GetHidGuid(&mut guid) };
        // SAFETY: Standard present HID interface query.
        let info = unsafe {
            SetupDiGetClassDevsW(
                &guid,
                ptr::null(),
                ptr::null_mut(),
                DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
            )
        };
        if is_invalid(info) {
            return Err(HidError::Open(format!(
                "SetupDiGetClassDevsW failed: {}",
                last_error()
            )));
        }
        struct Guard(isize);
        impl Drop for Guard {
            fn drop(&mut self) {
                // SAFETY: `self.0` was returned by `SetupDiGetClassDevsW`.
                let _ = unsafe { SetupDiDestroyDeviceInfoList(self.0) };
            }
        }
        let _g = Guard(info);
        collect_hid_paths(info, &guid)
    }

    fn interface_path(info: isize, iface: &SP_DEVICE_INTERFACE_DATA) -> Result<String, HidError> {
        let mut req = 0u32;
        // SAFETY: First pass queries required byte count.
        let r1 = unsafe {
            SetupDiGetDeviceInterfaceDetailW(
                info,
                iface,
                ptr::null_mut(),
                0,
                &mut req,
                ptr::null_mut(),
            )
        };
        if r1 == 0 && last_error() != ERROR_INSUFFICIENT_BUFFER {
            return Err(HidError::Io(format!(
                "SetupDiGetDeviceInterfaceDetailW(size) failed: {}",
                last_error()
            )));
        }
        if req == 0 {
            return Err(HidError::Invalid("detail size 0".into()));
        }
        let mut buf = vec![0u8; req as usize];
        let detail = buf.as_mut_ptr().cast::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>();
        // SAFETY: `buf` is at least `req` bytes; struct is packed(1).
        unsafe { (*detail).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32 };
        // SAFETY: `detail` points to initialized `req`-byte buffer.
        if unsafe {
            SetupDiGetDeviceInterfaceDetailW(info, iface, detail, req, &mut req, ptr::null_mut())
        } == 0
        {
            return Err(HidError::Io(format!(
                "SetupDiGetDeviceInterfaceDetailW(path) failed: {}",
                last_error()
            )));
        }
        let units: Vec<u16> = buf
            .get(size_of::<u32>()..)
            .unwrap_or(&[])
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .take_while(|&u| u != 0)
            .collect();
        Ok(String::from_utf16_lossy(&units))
    }
}

#[cfg(not(windows))]
mod unix_stub {
    use super::{path_prefilter_matches, HidAttributes, HidCaps, HidError};

    /// Lightweight handle stub on non-Windows platforms (functional when `feature = "mock"` is active).
    #[derive(Debug)]
    pub struct HidDevice;
    impl HidDevice {
        /// Reads simulated attributes when `mock` is enabled.
        pub fn attributes(&self) -> Result<HidAttributes, HidError> {
            mock_attrs_or_err()
        }
        /// Reads simulated capabilities when `mock` is enabled.
        pub fn caps(&self) -> Result<HidCaps, HidError> {
            mock_caps_or_err()
        }
    }
    fn mock_attrs_or_err() -> Result<HidAttributes, HidError> {
        #[cfg(feature = "mock")]
        if crate::mock::enabled() {
            return Ok(super::mock_attrs());
        }
        Err(HidError::Open(
            "native HID requires Windows; enable feature `mock`".into(),
        ))
    }
    fn mock_caps_or_err() -> Result<HidCaps, HidError> {
        #[cfg(feature = "mock")]
        if crate::mock::enabled() {
            return Ok(super::mock_caps());
        }
        Err(HidError::Open(
            "native HID requires Windows; enable feature `mock`".into(),
        ))
    }
    /// Enumerates all visible HID paths (returns the virtual mock path when `mock` is enabled).
    pub fn enumerate_all_paths() -> Vec<String> {
        #[cfg(feature = "mock")]
        if crate::mock::enabled() {
            return vec![crate::mock::MOCK_PATH.to_owned()];
        }
        Vec::new()
    }
    /// Enumerates matching HID paths (mock-backed on non-Windows).
    pub fn find_all_hid_paths(vid: u16, pid: u16) -> Vec<String> {
        enumerate_all_paths()
            .into_iter()
            .filter(|p| path_prefilter_matches(p, vid, pid))
            .collect()
    }
    /// Finds the first matching HID path (mock-backed on non-Windows).
    pub fn find_hid_path(vid: u16, pid: u16) -> Result<String, HidError> {
        find_all_hid_paths(vid, pid)
            .into_iter()
            .next()
            .ok_or_else(|| HidError::NotFound(format!("VID={vid:04X} PID={pid:04X} not found")))
    }
    /// Opens a HID interface path (mock-backed on non-Windows).
    pub fn open_hid_path(path: &str) -> Result<HidDevice, HidError> {
        if path.is_empty() || path.contains('\0') {
            return Err(HidError::Invalid("invalid HID path".into()));
        }
        #[cfg(feature = "mock")]
        if crate::mock::enabled() {
            return Ok(HidDevice);
        }
        Err(HidError::Open(
            "native HID requires Windows; enable feature `mock`".into(),
        ))
    }
    /// Reads the cursor position (mock firmware cursor on non-Windows).
    pub fn system_cursor_pos() -> Result<(i32, i32), HidError> {
        #[cfg(feature = "mock")]
        if crate::mock::enabled() {
            let (x, y) = crate::mock::firmware()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .cursor;
            return Ok((x as i32, y as i32));
        }
        Err(HidError::Open("system cursor requires Windows".into()))
    }
}

#[cfg(not(windows))]
pub use unix_stub::{
    enumerate_all_paths, find_all_hid_paths, find_hid_path, open_hid_path, system_cursor_pos,
    HidDevice,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_parse_and_gone_codes() {
        let buf = pack_feature(&[0xAA, 0xBB, 0xCC]).unwrap();
        assert_eq!(&buf[0..5], &[0, 0xAA, 0xBB, 0xCC, 0]);
        assert!(matches!(
            pack_feature(&[0u8; 66]),
            Err(HidError::Invalid(_))
        ));
        assert_eq!(
            parse_vid_pid_from_path(r"\\?\hid#vid_0C103&PID_0103#x"),
            Some((0xC103, 0x0103))
        );
        assert_eq!(
            parse_vid_pid_from_path(r"\\?\hid#vid_10000&pid_0103#x"),
            None
        );
        assert!(path_prefilter_matches(
            r"\\?\root#system#0000",
            0xC103,
            0x0103
        ));
        assert!(!path_prefilter_matches(
            r"\\?\hid#vid_c203&pid_0203#x",
            0xC103,
            0x0103
        ));
        assert!([2, 5, 31, 433, 1167, 1617]
            .into_iter()
            .all(is_device_gone_code));
        assert!(!is_device_gone_code(87));
    }
}
