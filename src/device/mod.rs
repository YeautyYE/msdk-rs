//! `Device` handle (`Arc<DeviceInner>`), session state, open sequence, and reconnect.

pub(crate) mod config;
pub(crate) mod identity;
pub(crate) mod io;
pub(crate) mod keyboard;
pub(crate) mod mouse;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::error::{MsdkError, MsdkResult};
use crate::hid::{HidError, HidTransport};
use crate::protocol::{self, InfoTable};
use crate::{OpenMode, OpenOptions, VidPidField};
use keyboard::KeyboardState;

/// Shared handle to an opened Yijianshu master head (`release_all` runs only on last drop).
#[derive(Clone)]
pub struct Device(Arc<DeviceInner>);

struct DeviceInner {
    primary: Arc<io::Transport>,
    reconnected: RwLock<Option<Arc<io::Transport>>>,
    has_reconnected: AtomicBool,
    state: Mutex<Session>,
    options: OpenOptions,
}

impl std::fmt::Debug for Device {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Device").finish_non_exhaustive()
    }
}
impl Drop for DeviceInner {
    fn drop(&mut self) {
        drop(release_all_inner(self));
    }
}

/// Opens a device according to `options`: info block → auth challenge → device table.
pub fn open(options: OpenOptions) -> MsdkResult<Device> {
    let (transport, vid, pid) = build_transport(&options)?;
    let dev = make_device(Arc::new(transport), vid, pid, options);
    dev.init_session()?;
    Ok(dev)
}

fn make_device(primary: Arc<io::Transport>, vid: u16, pid: u16, options: OpenOptions) -> Device {
    Device(Arc::new(DeviceInner {
        primary,
        reconnected: RwLock::new(None),
        has_reconnected: AtomicBool::new(false),
        state: Mutex::new(Session::new(vid, pid)),
        options,
    }))
}

#[inline]
const fn effective_filter(o: &OpenOptions) -> (Option<u16>, Option<u16>) {
    match o.mode {
        OpenMode::VidPid { vid, pid } => (Some(vid), Some(pid)),
        OpenMode::Scan | OpenMode::Port(_) => (o.vid, o.pid),
    }
}

#[cfg(any(windows, feature = "mock"))]
fn select_device(options: &OpenOptions) -> MsdkResult<(String, u16, u16)> {
    let (vid, pid) = effective_filter(options);
    if let (Some(v), Some(p)) = (vid, pid) {
        let paths = crate::hid::find_all_hid_paths(v, p);
        let chosen = match options.mode {
            OpenMode::Port(n) => paths.get(usize::from(n.saturating_sub(1))),
            OpenMode::Scan | OpenMode::VidPid { .. } => paths.first(),
        };
        return chosen
            .cloned()
            .map(|path| (path, v, p))
            .ok_or_else(|| missing_box_error(options));
    }
    let boxes: Vec<_> = crate::discovery::list_devices(vid, pid)
        .into_iter()
        .filter(|d| d.usage_page == 0xFFA0 && d.usage == 1)
        .collect();
    let chosen = match options.mode {
        OpenMode::Port(n) => boxes.get(usize::from(n.saturating_sub(1))),
        OpenMode::Scan | OpenMode::VidPid { .. } => boxes.first(),
    };
    chosen
        .map(|d| (d.path.clone(), d.vid, d.pid))
        .ok_or_else(|| missing_box_error(options))
}

fn build_transport(options: &OpenOptions) -> MsdkResult<(io::Transport, u16, u16)> {
    #[cfg(feature = "mock")]
    if crate::mock::enabled() {
        let (_, vid, pid) = select_device(options)?;
        return Ok((
            io::Transport::custom(Arc::new(crate::mock::GlobalMockTransport)),
            vid,
            pid,
        ));
    }
    #[cfg(windows)]
    {
        let (path, vid, pid) = select_device(options)?;
        if options.io_thread {
            let dev = crate::hid::open_hid_path_ol(&path).map_err(MsdkError::from_hid)?;
            check_feature_len(dev.caps().map_err(MsdkError::from_hid)?.feature_report_len)?;
            return Ok((io::Transport::worker(dev, *options), vid, pid));
        }
        let dev = crate::hid::open_hid_path(&path).map_err(MsdkError::from_hid)?;
        check_feature_len(dev.caps().map_err(MsdkError::from_hid)?.feature_report_len)?;
        Ok((io::Transport::direct(dev), vid, pid))
    }
    #[cfg(not(windows))]
    {
        let _ = options;
        Err(MsdkError::Open(
            "native HID requires Windows; enable feature `mock` on this platform".into(),
        ))
    }
}

#[cfg(windows)]
fn check_feature_len(len: u16) -> MsdkResult<()> {
    if len < 65 {
        return Err(MsdkError::Open(format!(
            "feature report length {len} < 65 is unsupported"
        )));
    }
    Ok(())
}

#[cfg(any(windows, feature = "mock"))]
fn fmt_filter(vid: Option<u16>, pid: Option<u16>) -> String {
    match (vid, pid) {
        (Some(v), Some(p)) => format!("VID {v:04X}/PID {p:04X}"),
        (Some(v), None) => format!("VID {v:04X}"),
        (None, Some(p)) => format!("PID {p:04X}"),
        (None, None) => "HID usagePage=0xFFA0/usage=1".to_owned(),
    }
}

#[cfg(any(windows, feature = "mock"))]
fn missing_box_error(options: &OpenOptions) -> MsdkError {
    match options.mode {
        OpenMode::VidPid { vid, pid } => {
            MsdkError::Open(format!("未找到 VID {vid:04X} PID {pid:04X} 的盒子"))
        }
        OpenMode::Port(n) => MsdkError::Open(format!(
            "未检测到易键鼠（飞易来）盒子（{}，端口 {n}）",
            fmt_filter(options.vid, options.pid)
        )),
        OpenMode::Scan => MsdkError::Open(format!(
            "未检测到易键鼠（飞易来）盒子（{}）",
            fmt_filter(options.vid, options.pid)
        )),
    }
}

pub(super) struct SessionSnap {
    pub(super) vid: u16,
    pub(super) pid: u16,
    pub(super) info: Option<InfoTable>,
    pub(super) resolution: (i32, i32),
    pub(super) pos: Option<(i64, i64)>,
    pub(super) abs_enabled: bool,
    pub(super) calib: (i32, i32),
}

pub(super) struct Session {
    pub(super) vid: u16,
    pub(super) pid: u16,
    pub(super) serial: String,
    pub(super) info: Option<InfoTable>,
    pub(super) abs_enabled: bool,
    pub(super) auth_prodstr: bool,
    pub(super) auth_skip1: bool,
    pub(super) auth_enc: bool,
    pub(super) resolution: (i32, i32),
    pub(super) pos: Option<(i64, i64)>,
    pub(super) leds: u8,
    pub(super) calib: (i32, i32),
    pub(super) keyboard: KeyboardState,
    pub(super) mouse_buttons: u8,
    pub(super) params: [i32; 24],
}

impl Session {
    fn new(vid: u16, pid: u16) -> Self {
        let mut params = [0i32; 24];
        init_param_defaults(&mut params);
        Self {
            vid,
            pid,
            serial: String::new(),
            info: None,
            abs_enabled: false,
            auth_prodstr: false,
            auth_skip1: false,
            auth_enc: false,
            resolution: (0, 0),
            pos: None,
            leds: 0,
            calib: (0, 0),
            keyboard: KeyboardState::default(),
            mouse_buttons: 0,
            params,
        }
    }
}

fn init_param_defaults(params: &mut [i32; 24]) {
    const PAIRS: [(usize, i32, i32); 7] = [
        (0, 50, 80),
        (2, 40, 80),
        (8, 50, 80),
        (10, 500, 900),
        (12, 60, 110),
        (14, 500, 900),
        (20, 10, 20),
    ];
    params.fill(0);
    for (i, a, b) in PAIRS {
        if let Some(s) = params.get_mut(i) {
            *s = a;
        }
        if let Some(s) = params.get_mut(i + 1) {
            *s = b;
        }
    }
}

fn release_all_inner(inner: &DeviceInner) -> MsdkResult<()> {
    let (need_key, need_mouse) = {
        let mut s = inner.state.lock().unwrap_or_else(|e| e.into_inner());
        let k = !s.keyboard.is_empty();
        let m = s.mouse_buttons != 0;
        if k {
            s.keyboard = KeyboardState::default();
        }
        if m {
            s.mouse_buttons = 0;
        }
        (k, m)
    };
    let mut frame = [0u8; 65];
    if need_key {
        protocol::release_keys(&mut frame);
        inner.transact_raw(&frame).map_err(MsdkError::from_hid)?;
    }
    if need_mouse {
        protocol::MouseReport::default().write_to(&mut frame);
        inner.transact_raw(&frame).map_err(MsdkError::from_hid)?;
    }
    Ok(())
}

impl DeviceInner {
    #[inline]
    fn current_transport(&self) -> Arc<io::Transport> {
        if !self.has_reconnected.load(Ordering::Acquire) {
            return Arc::clone(&self.primary);
        }
        self.reconnected
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map_or_else(|| Arc::clone(&self.primary), Arc::clone)
    }
    #[inline]
    fn transact_raw(&self, frame: &[u8; 65]) -> Result<[u8; 65], HidError> {
        if !self.has_reconnected.load(Ordering::Acquire) {
            return self.primary.transact(frame);
        }
        self.current_transport().transact(frame)
    }
}

impl Device {
    /// Constructs a [`Device`] from a custom [`HidTransport`] and runs the standard handshake.
    pub fn from_transport(
        transport: Arc<dyn HidTransport>,
        options: OpenOptions,
    ) -> MsdkResult<Self> {
        let (vid, pid) = effective_filter(&options);
        let dev = make_device(
            Arc::new(io::Transport::custom(transport)),
            vid.unwrap_or(0),
            pid.unwrap_or(0),
            options,
        );
        dev.init_session()?;
        Ok(dev)
    }

    #[inline]
    pub(super) fn lock(&self) -> MutexGuard<'_, Session> {
        self.0.state.lock().unwrap_or_else(|e| e.into_inner())
    }
    #[inline]
    pub(super) fn snapshot(&self) -> SessionSnap {
        let s = self.lock();
        SessionSnap {
            vid: s.vid,
            pid: s.pid,
            info: s.info,
            resolution: s.resolution,
            pos: s.pos,
            abs_enabled: s.abs_enabled,
            calib: s.calib,
        }
    }
    #[inline]
    pub(super) fn transact(&self, frame: &[u8; 65]) -> MsdkResult<[u8; 65]> {
        match self.0.transact_raw(frame) {
            Ok(resp) => Ok(resp),
            Err(HidError::DeviceGone(_)) if self.0.options.auto_reconnect => {
                self.reconnect()?;
                self.0.transact_raw(frame).map_err(MsdkError::from_hid)
            }
            Err(e) => Err(MsdkError::from_hid(e)),
        }
    }
    #[inline]
    pub(super) fn cursor_pos(&self) -> MsdkResult<(i32, i32)> {
        self.0
            .current_transport()
            .cursor_pos()
            .map_err(MsdkError::from_hid)
    }

    /// Re-opens the transport backend with short hot-plug retries and restores session metadata.
    pub fn reconnect(&self) -> MsdkResult<()> {
        let (transport, vid, pid) = self.retry_build_transport()?;
        *self
            .0
            .reconnected
            .write()
            .unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(transport));
        self.0.has_reconnected.store(true, Ordering::Release);
        {
            let mut s = self.lock();
            s.vid = vid;
            s.pid = pid;
        }
        drop(self.release_all());
        self.init_session()
    }
    fn retry_build_transport(&self) -> MsdkResult<(io::Transport, u16, u16)> {
        let mut last_err = None;
        for attempt in 0..5u32 {
            match self.try_build_once(attempt) {
                Ok(t) => return Ok(t),
                Err(e) => last_err = Some(e),
            }
        }
        Err(last_err.unwrap_or_else(|| MsdkError::Open("reconnect failed".into())))
    }
    fn try_build_once(&self, attempt: u32) -> MsdkResult<(io::Transport, u16, u16)> {
        let res = build_transport(&self.0.options);
        if res.is_err() && attempt < 4 {
            std::thread::sleep(Duration::from_millis(200 * u64::from(attempt + 1)));
        }
        res
    }

    /// Returns a diagnostic snapshot of device identity, session settings, and I/O stats.
    pub fn diagnostics(&self) -> crate::DeviceDiagnostics {
        let t = self.0.current_transport();
        let (stats, last_error) = (t.stats(), t.last_error());
        let s = self.lock();
        let (info, vid, pid, serial, calib, abs_enabled, (rw, rh)) = (
            s.info,
            s.vid,
            s.pid,
            s.serial.clone(),
            s.calib,
            s.abs_enabled,
            s.resolution,
        );
        drop(s);
        crate::DeviceDiagnostics {
            serial,
            master_vid: info.map_or(vid, |i| i.master_vid),
            master_pid: info.map_or(pid, |i| i.master_pid),
            slave_vid: info.map(|i| i.slave_vid),
            slave_pid: info.map(|i| i.slave_pid),
            calibration: calib,
            abs_enabled,
            resolution: (rw.max(0) as u32, rh.max(0) as u32),
            stats,
            last_error,
        }
    }

    /// Returns transport I/O counters.
    #[inline]
    pub fn io_stats(&self) -> crate::IoStats {
        self.0.current_transport().stats()
    }
    /// Releases all pressed keys and mouse buttons (idempotent; zero frames if idle).
    pub fn release_all(&self) -> MsdkResult<()> {
        release_all_inner(&self.0)
    }

    fn init_session(&self) -> MsdkResult<()> {
        let mut frame = [0u8; 65];
        protocol::cfg::info_query(&mut frame);
        let info = self.transact(&frame)?;
        self.lock().serial = String::from_utf8_lossy(protocol::info_block_sn(&info)).into_owned();
        self.auth()?;
        protocol::cfg::write(&mut frame, &[0x08, 0x09])?;
        let table = self.transact(&frame)?;
        self.lock().info = protocol::parse_info_table(&table);
        Ok(())
    }

    fn auth(&self) -> MsdkResult<()> {
        const MASK: [u8; 19] = [
            0x19, 0x01, 0x41, 0x20, 0x01, 0x01, 0x19, 0x20, 0x4B, 0x43, 0x46, 0x41, 0x52, 0x55,
            0x44, 0x41, 0x49, 0x47, 0x00,
        ];
        let mut ch = [0u8; 10];
        for b in &mut ch {
            *b = rand_byte();
        }
        let mut frame = [0u8; 65];
        protocol::cfg::auth(&mut frame, &ch);
        let resp = self.transact(&frame)?;
        let bl = ch[0] ^ ch[1];
        let mut out = [0u8; 19];
        for i in 0..usize::from(resp[4]).min(MASK.len()) {
            out[i] = resp[5 + i] ^ MASK[i] ^ bl;
        }
        let mut s = self.lock();
        let bc = out[0] == b'B' && out[1] == b'C';
        (s.auth_prodstr, s.auth_skip1, s.auth_enc) = (
            bc && out[3] == b'S',
            bc && out[4] == b'A',
            bc && out[5] == b'E',
        );
        Ok(())
    }

    /// `M_GetDevSn`: cached device serial number.
    pub fn serial(&self) -> MsdkResult<String> {
        Ok(self.lock().serial.clone())
    }
    /// `M_GetVidPid`: raw cached VID/PID field.
    pub fn get_vid_pid(&self, field: VidPidField) -> MsdkResult<i32> {
        let info = self
            .lock()
            .info
            .ok_or_else(|| MsdkError::NotReady("设备表未读取".into()))?;
        Ok(i32::from(match field {
            VidPidField::MasterVid => info.master_vid,
            VidPidField::MasterPid => info.master_pid,
            VidPidField::SlaveVid => info.slave_vid,
            VidPidField::SlavePid => info.slave_pid,
        }))
    }

    fn led_mask_live(&self) -> MsdkResult<u8> {
        let mut frame = [0u8; 65];
        protocol::led_query(&mut frame);
        let mask = protocol::led_mask(&self.transact(&frame)?);
        self.lock().leds = mask;
        Ok(mask)
    }
    /// `M_NumLockLedState`.
    pub fn numlock_led(&self) -> MsdkResult<bool> {
        Ok(self.led_mask_live()? & 0x01 != 0)
    }
    /// `M_CapsLockLedState`.
    pub fn caps_lock_led(&self) -> MsdkResult<bool> {
        Ok(self.led_mask_live()? & 0x02 != 0)
    }
    /// `M_ScrollLockLedState`.
    pub fn scroll_lock_led(&self) -> MsdkResult<bool> {
        Ok(self.led_mask_live()? & 0x04 != 0)
    }

    /// `M_Delay`: blocking sleep in milliseconds (negative treated as 0).
    pub fn delay(&self, ms: i32) -> MsdkResult<()> {
        std::thread::sleep(Duration::from_millis(ms.max(0) as u64));
        Ok(())
    }
    /// `M_DelayRandom`: sleeps a random duration in `[min, max]` milliseconds.
    pub fn delay_random(&self, min: i32, max: i32) -> MsdkResult<()> {
        self.delay(self.random(min, max)?)
    }
    /// `M_RandDomNbr`: random integer in `[min, max]` (`max <= min` yields `min`).
    pub fn random(&self, min: i32, max: i32) -> MsdkResult<i32> {
        if max <= min {
            return Ok(min);
        }
        let span = (i64::from(max) - i64::from(min) + 1) as u64;
        Ok(min + (rand_u64() % span) as i32)
    }
    /// `M_SetParam`: stores a `(min, max)` timing pair in session state.
    pub fn set_param(&self, idx: i32, a: i32, b: i32) -> MsdkResult<()> {
        if !(0..24).contains(&idx) {
            return Err(MsdkError::api("M_SetParam(索引越界)", -1));
        }
        let mut s = self.lock();
        if let Some(slot) = s.params.get_mut(idx as usize) {
            *slot = a;
        }
        if let Some(slot) = s.params.get_mut(idx as usize + 1) {
            *slot = b;
        }
        Ok(())
    }
    /// `M_InitParam`: restores default vendor timing pairs.
    pub fn init_param(&self) -> MsdkResult<()> {
        init_param_defaults(&mut self.lock().params);
        Ok(())
    }
    /// Reads the stored timing pair at `idx`.
    pub fn param(&self, idx: i32) -> Option<(i32, i32)> {
        if !(0..24).contains(&idx) {
            return None;
        }
        let s = self.lock();
        Some((
            s.params.get(idx as usize).copied()?,
            s.params.get(idx as usize + 1).copied().unwrap_or(0),
        ))
    }
}

pub(crate) fn rand_byte() -> u8 {
    (rand_u64() & 0xFF) as u8
}
pub(crate) fn rand_u64() -> u64 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64);
    let mut x = (nanos ^ 0x9E37_79B9_7F4A_7C15).rotate_left(17) | 1;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    x.wrapping_mul(0x2545_F491_4F6C_DD1D)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn param_defaults_and_clone_drop() {
        let mut p = [0i32; 24];
        init_param_defaults(&mut p);
        assert_eq!(
            (&p[0..2], &p[10..12], &p[20..22]),
            (&[50, 80][..], &[500, 900][..], &[10, 20][..])
        );
        #[cfg(feature = "mock")]
        {
            let dev = Device::from_transport(
                Arc::new(crate::mock::MockTransport::new()),
                OpenOptions::default(),
            )
            .unwrap();
            let a = crate::keys::Vk::from(crate::keys::Key::A);
            dev.key_down(a).unwrap();
            let c = dev.clone();
            drop(c);
            assert!(dev.key_state(a).unwrap());
        }
    }
}
