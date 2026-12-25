//! Hot-path microbenchmarks: Criterion suites + interleaved A/B report (`MSDK_BENCH_AB=1`).
//!
//! Measures pure software submission, framing, path filtering, and lookup overheads
//! independently of physical USB control-transfer latency (~7.8 ms p50 on real hardware),
//! comparing queued-worker vs direct-transport paths and allocating vs zero-alloc parsers
//! on identical inputs with correctness checks (`errors == 0`).

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::hint::black_box;
use std::io::{self, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, RwLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use criterion::{criterion_group, Criterion};
use msdk_rs::hid::{HidError, FEATURE_REPORT_LEN};
use msdk_rs::mock::MockTransport;
use msdk_rs::protocol::{KeyboardReport, MouseReport};
use msdk_rs::{
    abs_coord_to_hid, ascii_key, parse_vid_pid_from_path, segment_move_delta, vk_to_hid, Device,
    HidTransport, Hotkey, Key, OpenOptions,
};

const BUSY_RETRY: u32 = 8;
const SLOT_COUNT: usize = 64;
const MOVE_SEGMENT: i32 = 126;
const AB_WARMUP: usize = 2;
const AB_ROUNDS: usize = 9;

const HID_PATHS: [&str; 32] = [
    r"\\?\HID#VID_046D&PID_C53F&MI_00#7&1a2b3c4d&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}",
    r"\\?\hid#vid_045e&pid_07fd&mi_01&col02#8&22a1f0&0&0001#{4d1e55b2-f16f-11cf-88cb-001111000030}",
    r"\\?\HID#VID_1532&PID_0084&MI_00#7&9911aa22&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}",
    r"\\?\hid#vid_c103&pid_0103#6&11223344&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}",
    r"\\?\HID#VID_05AC&PID_024F&MI_01#7&33445566&0&0001#{4d1e55b2-f16f-11cf-88cb-001111000030}",
    r"\\?\hid#vid_258a&pid_002a&mi_01&col03#7&55667788&0&0002#{4d1e55b2-f16f-11cf-88cb-001111000030}",
    r"\\?\HID#VID_04D9&PID_FC4D&MI_02#7&778899aa&0&0002#{4d1e55b2-f16f-11cf-88cb-001111000030}",
    r"\\?\hid#vid_0951&pid_16e6&mi_03#8&aabbccdd&0&0003#{4d1e55b2-f16f-11cf-88cb-001111000030}",
    r"\\?\HID#VID_1B1C&PID_1B49&MI_00#7&12345678&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}",
    r"\\?\hid#vid_0b05&pid_193c&mi_02#7&87654321&0&0002#{4d1e55b2-f16f-11cf-88cb-001111000030}",
    r"\\?\HID#VID_320F&PID_5055&MI_01#7&0f0e0d0c&0&0001#{4d1e55b2-f16f-11cf-88cb-001111000030}",
    r"\\?\hid#vid_24ae&pid_2013&mi_00#8&0a0b0c0d&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}",
    r"\\?\HID#VID_04F2&PID_0111#6&deadbeef&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}",
    r"\\?\hid#vid_1d57&pid_fa60&mi_01#7&cafebabe&0&0001#{4d1e55b2-f16f-11cf-88cb-001111000030}",
    r"\\?\HID#GENERIC_DEVICE#6&01020304&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}",
    r"\\?\hid#vid_c216&pid_0102&mi_00#7&05060708&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}",
    r"\\?\HID#VID_046D&PID_C08B&MI_01&COL02#7&10203040&0&0001#{4d1e55b2-f16f-11cf-88cb-001111000030}",
    r"\\?\hid#vid_046d&pid_c52b&mi_02&col01#7&50607080&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}",
    r"\\?\HID#VID_1038&PID_183A&MI_00#7&13579bdf&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}",
    r"\\?\hid#vid_0738&pid_1705&mi_00#8&2468ace0&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}",
    r"\\?\HID#VID_2DC8&PID_3106#6&a1b2c3d4&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}",
    r"\\?\hid#vid_054c&pid_0ce6&mi_03#7&e5f6a7b8&0&0003#{4d1e55b2-f16f-11cf-88cb-001111000030}",
    r"\\?\HID#VID_045E&PID_0B12#6&11112222&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}",
    r"\\?\hid#vid_0c45&pid_7663&mi_01#7&33334444&0&0001#{4d1e55b2-f16f-11cf-88cb-001111000030}",
    r"\\?\HID#VID_048D&PID_C100#6&55556666&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}",
    r"\\?\hid#vid_3554&pid_f58a&mi_01#7&77778888&0&0001#{4d1e55b2-f16f-11cf-88cb-001111000030}",
    r"\\?\HID#VID_3434&PID_0151&MI_01#7&9999aaaa&0&0001#{4d1e55b2-f16f-11cf-88cb-001111000030}",
    r"\\?\hid#vid_0c10&pid_0103&mi_00#7&bbbbcccc&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}",
    r"\\?\HID#VID_260D&PID_1071&MI_00#7&ddddeeee&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}",
    r"\\?\hid#vid_zzzz&pid_0103#6&0000ffff&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}",
    r"\\?\HID#VID_C103&PID_0103&MI_01#7&abcdef01&0&0001#{4d1e55b2-f16f-11cf-88cb-001111000030}",
    r"\\?\hid#vid_c103&pid_0103&mi_02#7&10fedcba&0&0002#{4d1e55b2-f16f-11cf-88cb-001111000030}",
];

const HOTKEY_SAMPLES: [&str; 12] = [
    "Ctrl+Shift+Esc",
    "Alt+Tab",
    "Win+R",
    "ctrl+alt+del",
    "Shift+F10",
    "Ctrl+C",
    "Control+Alt+Delete",
    "Super+Shift+Left",
    "Ctrl+Shift+PageDown",
    "Alt+Backslash",
    "Ctrl+Minus",
    "Ctrl+Shift+Alt+Win+Enter",
];

const COMPACT_REPORTS: [KeyboardReport; 8] = [
    KeyboardReport {
        modifier: 0x00,
        usages: [0x04, 0, 0, 0, 0, 0],
    },
    KeyboardReport {
        modifier: 0x01,
        usages: [0x04, 0x05, 0, 0, 0, 0],
    },
    KeyboardReport {
        modifier: 0x03,
        usages: [0x04, 0x05, 0x06, 0, 0, 0],
    },
    KeyboardReport {
        modifier: 0x05,
        usages: [0x04, 0x05, 0x06, 0x07, 0, 0],
    },
    KeyboardReport {
        modifier: 0x07,
        usages: [0x04, 0x05, 0x06, 0x07, 0x08, 0],
    },
    KeyboardReport {
        modifier: 0x0F,
        usages: [0x04, 0x05, 0x06, 0x07, 0x08, 0x09],
    },
    KeyboardReport {
        modifier: 0x20,
        usages: [0; 6],
    },
    KeyboardReport {
        modifier: 0x02,
        usages: [0x2C, 0x28, 0, 0, 0, 0],
    },
];

const ABS_SAMPLES: [(i32, i32, i32, i32); 8] = [
    (0, 0, 1920, 1080),
    (500, 400, 1920, 1080),
    (300, 250, 1920, 1080),
    (1, 1, 1920, 1080),
    (1919, 1079, 1920, 1080),
    (1280, 800, 2560, 1600),
    (2559, 1599, 2560, 1600),
    (1920, 1080, 3840, 2160),
];

const ACK_KEYMOUSE: [u8; FEATURE_REPORT_LEN] = {
    let mut r = [0u8; FEATURE_REPORT_LEN];
    r[4] = 0x02;
    r[6] = 0x01;
    r
};

struct NoopTransport {
    cursor_x: AtomicU64,
}

impl NoopTransport {
    const fn new() -> Self {
        Self {
            cursor_x: AtomicU64::new(0),
        }
    }
}

fn noop_cfg_resp(len_byte: u8) -> [u8; FEATURE_REPORT_LEN] {
    let mut r = [0u8; FEATURE_REPORT_LEN];
    r[1] = 0xFF;
    match len_byte {
        0x01 => {
            r[4] = 0x1C;
            r[5] = 0xFF;
        }
        0x0A => {
            r[4] = 0x13;
        }
        _ => {
            r[4] = 34;
            r[5] = 0x01;
            r[21] = 0x01;
        }
    }
    r
}

impl HidTransport for NoopTransport {
    fn transact(
        &self,
        frame: &[u8; FEATURE_REPORT_LEN],
    ) -> Result<[u8; FEATURE_REPORT_LEN], HidError> {
        if frame[1] == 0xFF {
            return Ok(noop_cfg_resp(frame[4]));
        }
        let dx = if frame[1] == 0x00 && frame[4] == 0x05 {
            i64::from(frame[7] as i8)
        } else {
            0
        };
        if dx > 0 {
            self.cursor_x.fetch_add(dx as u64, Ordering::Relaxed);
        }
        Ok(ACK_KEYMOUSE)
    }

    fn cursor_pos(&self) -> Result<(i32, i32), HidError> {
        Ok((self.cursor_x.load(Ordering::Relaxed) as i32, 0))
    }
}

#[expect(
    clippy::excessive_nesting,
    reason = "faithful reconstruction of legacy HEAD worker thread and parsers"
)]
mod legacy {
    use super::{
        Arc, AtomicBool, AtomicU64, Condvar, Duration, HidError, HidTransport, Instant, JoinHandle,
        Key, KeyboardReport, MockTransport, MouseReport, Mutex, Ordering, RwLock, VecDeque,
        BUSY_RETRY, FEATURE_REPORT_LEN, MOVE_SEGMENT, SLOT_COUNT,
    };

    #[derive(Default)]
    struct Stats {
        ok: AtomicU64,
        busy: AtomicU64,
        io_err: AtomicU64,
    }
    struct Slot {
        m: Mutex<SlotInner>,
        cv: Condvar,
    }
    struct SlotInner {
        state: u8,
        frame: [u8; FEATURE_REPORT_LEN],
        resp: [u8; FEATURE_REPORT_LEN],
        err: Option<HidError>,
    }
    impl Default for SlotInner {
        fn default() -> Self {
            Self {
                state: 0,
                frame: [0; FEATURE_REPORT_LEN],
                resp: [0; FEATURE_REPORT_LEN],
                err: None,
            }
        }
    }

    struct WorkerShared {
        transport: Arc<dyn HidTransport>,
        slots: Box<[Slot]>,
        free: Mutex<VecDeque<usize>>,
        free_cv: Condvar,
        ready: Mutex<VecDeque<usize>>,
        ready_cv: Condvar,
        shutdown: AtomicBool,
        command_timeout: Option<Duration>,
        stats: Arc<Stats>,
    }

    struct Worker {
        shared: Arc<WorkerShared>,
        thread: Option<JoinHandle<()>>,
    }
    impl Drop for Worker {
        fn drop(&mut self) {
            self.shared.shutdown.store(true, Ordering::Relaxed);
            self.shared.ready_cv.notify_all();
            if let Some(t) = self.thread.take() {
                drop(t.join());
            }
        }
    }

    impl Worker {
        #[expect(
            clippy::disallowed_methods,
            reason = "match HEAD Worker::new thread spawn fallback"
        )]
        fn new(transport: Arc<dyn HidTransport>, stats: Arc<Stats>) -> Self {
            let mut free_ids = VecDeque::with_capacity(SLOT_COUNT);
            free_ids.extend(0..SLOT_COUNT);
            let slots = (0..SLOT_COUNT)
                .map(|_| Slot {
                    m: Mutex::new(SlotInner::default()),
                    cv: Condvar::new(),
                })
                .collect();
            let shared = Arc::new(WorkerShared {
                transport,
                slots,
                free: Mutex::new(free_ids),
                free_cv: Condvar::new(),
                ready: Mutex::new(VecDeque::new()),
                ready_cv: Condvar::new(),
                shutdown: AtomicBool::new(false),
                command_timeout: None,
                stats,
            });
            let s2 = Arc::clone(&shared);
            let thread = std::thread::Builder::new()
                .name("legacy-hid-io".to_owned())
                .spawn(move || worker_run(s2))
                .ok();
            Self { shared, thread }
        }

        fn transact(
            &self,
            frame: &[u8; FEATURE_REPORT_LEN],
        ) -> Result<[u8; FEATURE_REPORT_LEN], HidError> {
            let idx = self.claim_slot();
            let slot = self.shared.slots.get(idx).ok_or(HidError::Null)?;
            {
                let mut m = slot.m.lock().unwrap_or_else(|e| e.into_inner());
                m.frame.copy_from_slice(frame);
                m.err = None;
                m.state = 1;
            }
            self.shared
                .ready
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push_back(idx);
            self.shared.ready_cv.notify_one();
            let (resp, err) = self.wait_slot(slot);
            self.release_slot(idx);
            err.map_or(Ok(resp), Err)
        }

        fn wait_slot(&self, slot: &Slot) -> ([u8; FEATURE_REPORT_LEN], Option<HidError>) {
            let deadline = self.shared.command_timeout.map(|t| Instant::now() + t);
            let mut m = slot.m.lock().unwrap_or_else(|e| e.into_inner());
            while m.state != 2 {
                let Some(d) = deadline else {
                    m = slot.cv.wait(m).unwrap_or_else(|e| e.into_inner());
                    continue;
                };
                m = slot
                    .cv
                    .wait_timeout(m, d.saturating_duration_since(Instant::now()))
                    .unwrap_or_else(|e| e.into_inner())
                    .0;
            }
            let out = (m.resp, m.err.take());
            m.state = 0;
            out
        }

        fn claim_slot(&self) -> usize {
            let mut free = self.shared.free.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if let Some(i) = free.pop_front() {
                    return i;
                }
                free = self
                    .shared
                    .free_cv
                    .wait(free)
                    .unwrap_or_else(|e| e.into_inner());
            }
        }

        fn release_slot(&self, idx: usize) {
            self.shared
                .free
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push_back(idx);
            self.shared.free_cv.notify_one();
        }
    }

    fn next_job(shared: &WorkerShared) -> Option<usize> {
        let mut q = shared.ready.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if shared.shutdown.load(Ordering::Relaxed) {
                return None;
            }
            if let Some(i) = q.pop_front() {
                return Some(i);
            }
            q = shared.ready_cv.wait(q).unwrap_or_else(|e| e.into_inner());
        }
    }

    fn worker_run(shared: Arc<WorkerShared>) {
        while let Some(idx) = next_job(&shared) {
            let Some(slot) = shared.slots.get(idx) else {
                continue;
            };
            let frame = slot.m.lock().unwrap_or_else(|e| e.into_inner()).frame;
            let result = execute_tx(&shared, &frame);
            let mut m = slot.m.lock().unwrap_or_else(|e| e.into_inner());
            match result {
                Ok(resp) => {
                    m.resp = resp;
                    m.err = None;
                    shared.stats.ok.fetch_add(1, Ordering::Relaxed);
                }
                Err(e) => {
                    m.err = Some(e);
                    shared.stats.io_err.fetch_add(1, Ordering::Relaxed);
                }
            }
            m.state = 2;
            slot.cv.notify_one();
        }
    }

    fn execute_tx(
        shared: &WorkerShared,
        frame: &[u8; FEATURE_REPORT_LEN],
    ) -> Result<[u8; FEATURE_REPORT_LEN], HidError> {
        for _ in 0..BUSY_RETRY {
            let resp = shared.transport.transact(frame)?;
            if resp[2] == 0xCC {
                shared.stats.busy.fetch_add(1, Ordering::Relaxed);
                continue;
            }
            return Ok(resp);
        }
        Err(HidError::Io("busy".to_owned()))
    }

    enum TransportInner {
        Worker(Arc<Worker>),
        Direct(Arc<dyn HidTransport>),
    }
    struct LegacyTransport {
        stats: Arc<Stats>,
        inner: TransportInner,
        last_error: Mutex<Option<(u64, String)>>,
    }
    impl LegacyTransport {
        fn worker(t: Arc<dyn HidTransport>) -> Self {
            let stats = Arc::new(Stats::default());
            let w = Worker::new(t, Arc::clone(&stats));
            Self {
                stats,
                inner: TransportInner::Worker(Arc::new(w)),
                last_error: Mutex::new(None),
            }
        }
        fn direct(t: Arc<dyn HidTransport>) -> Self {
            Self {
                stats: Arc::new(Stats::default()),
                inner: TransportInner::Direct(t),
                last_error: Mutex::new(None),
            }
        }
        fn transact(
            &self,
            frame: &[u8; FEATURE_REPORT_LEN],
        ) -> Result<[u8; FEATURE_REPORT_LEN], HidError> {
            let r = match &self.inner {
                TransportInner::Worker(w) => w.transact(frame),
                TransportInner::Direct(d) => direct_transact(d, frame, &self.stats),
            };
            if let Err(e) = &r {
                self.record_error(&e.to_string());
            }
            r
        }
        fn record_error(&self, msg: &str) {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            if let Ok(mut g) = self.last_error.lock() {
                *g = Some((now, msg.to_owned()));
            }
        }
    }

    fn direct_transact(
        d: &Arc<dyn HidTransport>,
        frame: &[u8; FEATURE_REPORT_LEN],
        stats: &Stats,
    ) -> Result<[u8; FEATURE_REPORT_LEN], HidError> {
        for _ in 0..BUSY_RETRY {
            let resp = d.transact(frame).inspect_err(|_| {
                stats.io_err.fetch_add(1, Ordering::Relaxed);
            })?;
            if resp[2] == 0xCC {
                stats.busy.fetch_add(1, Ordering::Relaxed);
                continue;
            }
            stats.ok.fetch_add(1, Ordering::Relaxed);
            return Ok(resp);
        }
        Err(HidError::Io("busy".to_owned()))
    }

    struct Session {
        pos: Option<(i64, i64)>,
        mouse_buttons: u8,
    }
    pub struct LegacyDevice {
        io: Arc<RwLock<Arc<LegacyTransport>>>,
        state: Arc<Mutex<Session>>,
    }

    impl LegacyDevice {
        pub fn worker_with(t: Arc<dyn HidTransport>) -> Self {
            Self {
                io: Arc::new(RwLock::new(Arc::new(LegacyTransport::worker(t)))),
                state: Arc::new(Mutex::new(Session {
                    pos: Some((0, 0)),
                    mouse_buttons: 0,
                })),
            }
        }
        pub fn direct_with(t: Arc<dyn HidTransport>) -> Self {
            Self {
                io: Arc::new(RwLock::new(Arc::new(LegacyTransport::direct(t)))),
                state: Arc::new(Mutex::new(Session {
                    pos: Some((0, 0)),
                    mouse_buttons: 0,
                })),
            }
        }
        pub fn pos(&self) -> Option<(i64, i64)> {
            self.state.lock().unwrap_or_else(|e| e.into_inner()).pos
        }
        fn transact(
            &self,
            frame: &[u8; FEATURE_REPORT_LEN],
        ) -> Result<[u8; FEATURE_REPORT_LEN], HidError> {
            let t = Arc::clone(&self.io.read().unwrap_or_else(|e| e.into_inner()));
            t.transact(frame)
        }
        fn send_mouse(&self, buttons: u8, dx: i8, dy: i8, wheel: i8) -> Result<(), HidError> {
            let mut frame = [0u8; FEATURE_REPORT_LEN];
            MouseReport {
                buttons,
                dx,
                dy,
                wheel,
            }
            .write_to(&mut frame);
            self.transact(&frame)?;
            Ok(())
        }
        pub fn move_r(&self, dx: i32, dy: i32) -> Result<(), HidError> {
            let (mut x, mut y) = (dx.clamp(-32767, 32767), dy.clamp(-32767, 32767));
            while x != 0 || y != 0 {
                let (sx, sy) = (
                    x.clamp(-MOVE_SEGMENT, MOVE_SEGMENT),
                    y.clamp(-MOVE_SEGMENT, MOVE_SEGMENT),
                );
                let btns = {
                    let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some((px, py)) = &mut s.pos {
                        *px += i64::from(sx);
                        *py += i64::from(sy);
                    }
                    s.mouse_buttons
                };
                self.send_mouse(btns, sx as i8, sy as i8, 0)?;
                x -= sx;
                y -= sy;
            }
            Ok(())
        }
    }

    pub fn mock_worker() -> (LegacyDevice, MockTransport) {
        let mock = MockTransport::without_recording();
        let dev = LegacyDevice::worker_with(Arc::new(mock.clone()));
        (dev, mock)
    }

    pub fn vid_pid_from_path(path: &str) -> Option<(u16, u16)> {
        let lower = path.to_ascii_lowercase();
        Some((hex_after(&lower, "vid_")?, hex_after(&lower, "pid_")?))
    }
    #[expect(clippy::disallowed_methods, reason = "faithful copy of HEAD hex_after")]
    fn hex_after(s: &str, key: &str) -> Option<u16> {
        let i = s.find(key)? + key.len();
        u16::from_str_radix(s.get(i..i + 4)?, 16).ok()
    }

    pub fn hotkey_parse(s: &str) -> Option<(u8, Key)> {
        let (mut modifiers, mut key) = (0u8, None);
        let parts: Vec<&str> = s
            .split('+')
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .collect();
        if parts.is_empty() {
            return None;
        }
        for p in parts {
            let lower = p.to_ascii_lowercase();
            if let Some(bit) = legacy_mod_bit(&lower) {
                modifiers |= 1 << bit;
                continue;
            }
            if key.is_some() {
                return None;
            }
            key = Some(legacy_key_token(p, &lower)?);
        }
        key.map(|k| (modifiers, k))
    }
    fn legacy_mod_bit(lower: &str) -> Option<u8> {
        match lower {
            "ctrl" | "control" | "lctrl" | "lcontrol" => Some(0),
            "shift" | "lshift" => Some(1),
            "alt" | "lalt" | "lmenu" => Some(2),
            "win" | "meta" | "super" | "lwin" | "lgui" => Some(3),
            _ => None,
        }
    }
    fn legacy_key_token(raw: &str, lower: &str) -> Option<Key> {
        Key::from_name(raw).or(match lower {
            "esc" => Some(Key::Escape),
            "enter" | "return" => Some(Key::Enter),
            "del" | "delete" => Some(Key::Delete),
            "ins" | "insert" => Some(Key::Insert),
            "pgup" => Some(Key::PageUp),
            "pgdn" => Some(Key::PageDown),
            "backspace" | "bspace" => Some(Key::Backspace),
            "space" | "spc" => Some(Key::Space),
            "tab" => Some(Key::Tab),
            "left" => Some(Key::Left),
            "right" => Some(Key::Right),
            "up" => Some(Key::Up),
            "down" => Some(Key::Down),
            "home" => Some(Key::Home),
            "end" => Some(Key::End),
            "minus" | "hyphen" => Some(Key::Minus),
            "equal" | "equals" | "plus" => Some(Key::Equal),
            "lbracket" | "[" => Some(Key::LeftBracket),
            "rbracket" | "]" => Some(Key::RightBracket),
            "backslash" | "\\" => Some(Key::Backslash),
            "semicolon" | ";" => Some(Key::Semicolon),
            "quote" | "'" => Some(Key::Quote),
            "grave" | "`" => Some(Key::Grave),
            "comma" | "," => Some(Key::Comma),
            "period" | "." => Some(Key::Period),
            "slash" | "/" => Some(Key::Slash),
            _ => None,
        })
    }

    pub fn ascii_key(c: u8) -> (Option<u8>, bool) {
        let (vk, shift) = match c {
            b'a'..=b'z' => (c - 0x20, false),
            b'A'..=b'Z' => (c, true),
            b'0'..=b'9' => (c, false),
            b' ' => (0x20, false),
            b'\t' => (0x09, false),
            b'-' => (0xBD, false),
            b'=' => (0xBB, false),
            b'[' => (0xDB, false),
            b']' => (0xDD, false),
            b'\\' => (0xDC, false),
            b';' => (0xBA, false),
            b'\'' => (0xDE, false),
            b'`' => (0xC0, false),
            b',' => (0xBC, false),
            b'.' => (0xBE, false),
            b'/' => (0xBF, false),
            b'!' => (0x31, true),
            b'@' => (0x32, true),
            b'#' => (0x33, true),
            b'$' => (0x34, true),
            b'%' => (0x35, true),
            b'^' => (0x36, true),
            b'&' => (0x37, true),
            b'*' => (0x38, true),
            b'(' => (0x39, true),
            b')' => (0x30, true),
            b'_' => (0xBD, true),
            b'+' => (0xBB, true),
            b'{' => (0xDB, true),
            b'}' => (0xDD, true),
            b'|' => (0xDC, true),
            b':' => (0xBA, true),
            b'"' => (0xDE, true),
            b'~' => (0xC0, true),
            b'<' => (0xBC, true),
            b'>' => (0xBE, true),
            b'?' => (0xBF, true),
            _ => return (None, false),
        };
        (Some(vk), shift)
    }

    pub fn keyboard_write_to(report: KeyboardReport, buf: &mut [u8; FEATURE_REPORT_LEN]) {
        buf.fill(0);
        let n = report.usages.iter().filter(|&&u| u != 0).count().max(1);
        buf[4] = (3 + n) as u8;
        buf[5] = 0x80 | (2 + n) as u8;
        buf[6] = report.modifier;
        if let (Some(dst), Some(src)) = (buf.get_mut(8..8 + n), report.usages.get(..n)) {
            dst.copy_from_slice(src);
        }
    }

    pub fn abs_coord_to_hid(x: i32, y: i32, width: i32, height: i32) -> (u16, u16) {
        (abs_encode(x, width, width), abs_encode(y, height, width))
    }
    fn abs_encode(xy: i32, axis_res: i32, bias_width: i32) -> u16 {
        let base = (xy.clamp(0, axis_res) as u64 * 0x7FFF / axis_res.max(1) as u64) as u16;
        let q = 0x7FFF / bias_width.max(1);
        let bias = (q + (q % 4)) >> 2;
        (u32::from(base) + bias as u32).min(0x7FFF) as u16
    }
}

fn work_seg_legacy(dx: i32, dy: i32) -> i32 {
    let (mut x, mut y, mut sum) = (dx.clamp(-32767, 32767), dy.clamp(-32767, 32767), 0i32);
    while x != 0 || y != 0 {
        let (sx, sy) = (
            x.clamp(-MOVE_SEGMENT, MOVE_SEGMENT),
            y.clamp(-MOVE_SEGMENT, MOVE_SEGMENT),
        );
        sum += sx + sy;
        x -= sx;
        y -= sy;
    }
    sum
}

fn work_seg_new(dx: i32, dy: i32) -> i32 {
    segment_move_delta(dx, dy).fold(0i32, |acc, (sx, sy)| acc + i32::from(sx) + i32::from(sy))
}

fn work_paths_legacy() -> usize {
    black_box(&HID_PATHS[..])
        .iter()
        .filter(|p| legacy::vid_pid_from_path(black_box(p)) == Some((0xC103, 0x0103)))
        .count()
}

fn work_paths_new() -> usize {
    black_box(&HID_PATHS[..])
        .iter()
        .filter(|p| parse_vid_pid_from_path(black_box(p)) == Some((0xC103, 0x0103)))
        .count()
}

fn work_hotkeys_legacy() -> u8 {
    black_box(&HOTKEY_SAMPLES[..])
        .iter()
        .filter_map(|s| legacy::hotkey_parse(black_box(s)))
        .fold(0u8, |a, (m, k)| a ^ m ^ k.hid_usage())
}

fn work_hotkeys_new() -> u8 {
    black_box(&HOTKEY_SAMPLES[..])
        .iter()
        .filter_map(|s| Hotkey::parse(black_box(s)))
        .fold(0u8, |a, h| a ^ h.modifiers ^ h.key.hid_usage())
}

fn work_ascii_legacy() -> u8 {
    (0u8..=255).fold(0u8, |a, c| {
        let (vk, sh) = legacy::ascii_key(black_box(c));
        a ^ vk.unwrap_or(0) ^ u8::from(sh)
    })
}

fn work_ascii_new() -> u8 {
    (0u8..=255).fold(0u8, |a, c| {
        let (vk, sh) = ascii_key(black_box(c));
        a ^ vk.unwrap_or(0) ^ u8::from(sh)
    })
}

fn work_vk_batch() -> u8 {
    (0u8..=255).fold(0u8, |a, v| a ^ vk_to_hid(black_box(v)))
}

fn work_kb_legacy(buf: &mut [u8; FEATURE_REPORT_LEN]) {
    for r in black_box(&COMPACT_REPORTS[..]) {
        legacy::keyboard_write_to(black_box(*r), buf);
        black_box(&*buf);
    }
}

fn work_kb_new(buf: &mut [u8; FEATURE_REPORT_LEN]) {
    for r in black_box(&COMPACT_REPORTS[..]) {
        black_box(*r).write_to(buf);
        black_box(&*buf);
    }
}

fn work_abs_legacy() -> u16 {
    black_box(&ABS_SAMPLES[..])
        .iter()
        .fold(0u16, |a, &(x, y, w, h)| {
            let (ux, uy) =
                legacy::abs_coord_to_hid(black_box(x), black_box(y), black_box(w), black_box(h));
            a ^ ux ^ uy
        })
}

fn work_abs_new() -> u16 {
    black_box(&ABS_SAMPLES[..])
        .iter()
        .filter_map(|&(x, y, w, h)| {
            abs_coord_to_hid(black_box(x), black_box(y), black_box(w), black_box(h))
        })
        .fold(0u16, |a, (ux, uy)| a ^ ux ^ uy)
}

fn verify_all() -> Result<(), String> {
    verify_transact()?;
    verify_move_r_32767()?;
    verify_pure()
}

fn verify_transact() -> Result<(), String> {
    let (old_dev, old_mock) = legacy::mock_worker();
    let new_mock = MockTransport::without_recording();
    let new_dev = Device::from_transport(Arc::new(new_mock.clone()), OpenOptions::default())
        .map_err(|e| e.to_string())?;
    new_dev.reset_mouse_pos().map_err(|e| e.to_string())?;
    for _ in 0..16 {
        old_dev.move_r(10, 5).map_err(|e| e.to_string())?;
        new_dev.move_r(10, 5).map_err(|e| e.to_string())?;
    }
    let old_cur = old_mock
        .firmware()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .cursor;
    let new_cur = new_mock
        .firmware()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .cursor;
    let new_pos = new_dev.get_curr_mouse_pos().map_err(|e| e.to_string())?;
    if old_cur != (160, 80)
        || new_cur != (160, 80)
        || old_dev.pos() != Some((160, 80))
        || new_pos != (160, 80)
    {
        return Err(format!(
            "transact mismatch: old={old_cur:?} new={new_cur:?} pos={new_pos:?}"
        ));
    }
    Ok(())
}

fn verify_move_r_32767() -> Result<(), String> {
    let (old_dev, old_mock) = legacy::mock_worker();
    let new_mock = MockTransport::without_recording();
    let new_dev = Device::from_transport(Arc::new(new_mock.clone()), OpenOptions::default())
        .map_err(|e| e.to_string())?;
    new_dev.reset_mouse_pos().map_err(|e| e.to_string())?;
    old_dev.move_r(32767, 0).map_err(|e| e.to_string())?;
    new_dev.move_r(32767, 0).map_err(|e| e.to_string())?;
    let cnt = segment_move_delta(32767, 0).count();
    let old_cur = old_mock
        .firmware()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .cursor;
    let new_cur = new_mock
        .firmware()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .cursor;
    if cnt != 261
        || work_seg_new(32767, 0) != 32767
        || old_cur != (32767, 0)
        || new_cur != (32767, 0)
    {
        return Err(format!(
            "move_r_32767 mismatch: cnt={cnt} old={old_cur:?} new={new_cur:?}"
        ));
    }
    Ok(())
}

fn verify_pure() -> Result<(), String> {
    if !HID_PATHS
        .iter()
        .all(|p| legacy::vid_pid_from_path(p) == parse_vid_pid_from_path(p))
    {
        return Err("path parse mismatch".to_owned());
    }
    if !HOTKEY_SAMPLES
        .iter()
        .all(|s| legacy::hotkey_parse(s) == Hotkey::parse(s).map(|h| (h.modifiers, h.key)))
    {
        return Err("hotkey parse mismatch".to_owned());
    }
    if !(0u8..=255).all(|c| legacy::ascii_key(c) == ascii_key(c)) {
        return Err("ascii_key mismatch".to_owned());
    }
    let (mut f_old, mut f_new) = ([0u8; FEATURE_REPORT_LEN], [0u8; FEATURE_REPORT_LEN]);
    for r in COMPACT_REPORTS {
        legacy::keyboard_write_to(r, &mut f_old);
        r.write_to(&mut f_new);
        if f_old != f_new {
            return Err("keyboard compact frame mismatch".to_owned());
        }
    }
    KeyboardReport {
        modifier: 0x01,
        usages: [0, 0x04, 0, 0x05, 0, 0],
    }
    .write_to(&mut f_new);
    if (f_new[4], f_new[8], f_new[9]) != (0x05, 0x04, 0x05) {
        return Err("Bug A sparse compaction check failed".to_owned());
    }
    if !ABS_SAMPLES.iter().all(|&(x, y, w, h)| {
        abs_coord_to_hid(x, y, w, h) == Some(legacy::abs_coord_to_hid(x, y, w, h))
    }) {
        return Err("abs_coord_to_hid mismatch".to_owned());
    }
    Ok(())
}

struct AbStats {
    median_ns: f64,
    min_ns: f64,
    max_ns: f64,
}

fn summarize(mut samples: Vec<f64>) -> AbStats {
    samples.sort_by(f64::total_cmp);
    let mid = samples.len() / 2;
    let median_ns = if samples.len() % 2 == 1 {
        samples[mid]
    } else {
        (samples[mid - 1] + samples[mid]) * 0.5
    };
    AbStats {
        median_ns,
        min_ns: samples[0],
        max_ns: samples[samples.len() - 1],
    }
}

fn time_one(f: &mut impl FnMut() -> Result<(), String>) -> (Duration, usize) {
    let t0 = Instant::now();
    let err = usize::from(f().is_err());
    (t0.elapsed(), err)
}

fn format_raw(xs: &[f64]) -> String {
    let mut s = String::with_capacity(xs.len() * 10);
    for (i, &v) in xs.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        if write!(s, "{v:.1}").is_err() {
            break;
        }
    }
    s
}

fn verdict(sa: &AbStats, sb: &AbStats, speedup: f64, errors: usize) -> &'static str {
    if errors > 0 {
        return "INCONCLUSIVE (errors)";
    }
    if sb.max_ns < sa.min_ns {
        return "faster (disjoint)";
    }
    if sa.max_ns < sb.min_ns {
        return "slower (disjoint)";
    }
    if (speedup - 1.0).abs() < 0.05 {
        "no measurable difference"
    } else {
        "INCONCLUSIVE (overlap)"
    }
}

fn run_ab_pair(
    out: &mut impl Write,
    name: &str,
    ops: usize,
    mut a: impl FnMut() -> Result<(), String>,
    mut b: impl FnMut() -> Result<(), String>,
) -> io::Result<()> {
    let mut errors = 0usize;
    for _ in 0..AB_WARMUP {
        errors += usize::from(a().is_err()) + usize::from(b().is_err());
    }
    let (mut a_ns, mut b_ns) = (Vec::with_capacity(AB_ROUNDS), Vec::with_capacity(AB_ROUNDS));
    for round in 0..AB_ROUNDS {
        let (da, db) = run_round(round, &mut a, &mut b, &mut errors);
        a_ns.push(da.as_nanos() as f64 / ops as f64);
        b_ns.push(db.as_nanos() as f64 / ops as f64);
    }
    let (sa, sb) = (summarize(a_ns.clone()), summarize(b_ns.clone()));
    let speedup = sa.median_ns / sb.median_ns.max(1e-9);
    writeln!(
        out,
        "{name:<32} | A_med={:>10.1}ns [{:>10.1}..{:>10.1}] | B_med={:>10.1}ns [{:>10.1}..{:>10.1}] | {:>7.2}x | err={errors} | {}",
        sa.median_ns, sa.min_ns, sa.max_ns, sb.median_ns, sb.min_ns, sb.max_ns, speedup, verdict(&sa, &sb, speedup, errors)
    )?;
    writeln!(out, "  raw_A_ns: {}", format_raw(&a_ns))?;
    writeln!(out, "  raw_B_ns: {}", format_raw(&b_ns))
}

fn run_round(
    round: usize,
    a: &mut impl FnMut() -> Result<(), String>,
    b: &mut impl FnMut() -> Result<(), String>,
    errors: &mut usize,
) -> (Duration, Duration) {
    if round % 2 == 0 {
        let (ta, e1) = time_one(a);
        let (tb, e2) = time_one(b);
        *errors += e1 + e2;
        (ta, tb)
    } else {
        let (tb, e2) = time_one(b);
        let (ta, e1) = time_one(a);
        *errors += e1 + e2;
        (ta, tb)
    }
}

fn make_new_dev<T: HidTransport + 'static>(t: T) -> Result<Device, String> {
    let dev =
        Device::from_transport(Arc::new(t), OpenOptions::default()).map_err(|e| e.to_string())?;
    dev.reset_mouse_pos().map_err(|e| e.to_string())?;
    Ok(dev)
}

fn repeat_move_old(dev: &legacy::LegacyDevice, n: usize, dx: i32, dy: i32) -> Result<(), String> {
    for _ in 0..n {
        dev.move_r(dx, dy).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn repeat_move_new(dev: &Device, n: usize, dx: i32, dy: i32) -> Result<(), String> {
    for _ in 0..n {
        dev.move_r(dx, dy).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn run_ab_report() -> Result<(), String> {
    verify_all()?;
    let stdout = io::stdout();
    let mut out = stdout.lock();
    writeln!(out, "=== msdk-rs Interleaved A/B Report (rounds={AB_ROUNDS}, warmup={AB_WARMUP}, verify=OK) ===")
        .map_err(|e| e.to_string())?;
    run_transport_ab(&mut out).map_err(|e| e.to_string())?;
    run_move_r_ab(&mut out).map_err(|e| e.to_string())?;
    run_pure_ab(&mut out).map_err(|e| e.to_string())?;
    Ok(())
}

fn run_transport_ab(out: &mut impl Write) -> io::Result<()> {
    let old_w = legacy::LegacyDevice::worker_with(Arc::new(MockTransport::without_recording()));
    let old_d = legacy::LegacyDevice::direct_with(Arc::new(MockTransport::without_recording()));
    let old_wn = legacy::LegacyDevice::worker_with(Arc::new(NoopTransport::new()));
    let Ok(new_m) = make_new_dev(MockTransport::without_recording()) else {
        return Ok(());
    };
    let Ok(new_n) = make_new_dev(NoopTransport::new()) else {
        return Ok(());
    };

    run_ab_pair(
        out,
        "transact_pipeline (worker/new)",
        4_096,
        || repeat_move_old(&old_w, 4_096, 10, 5),
        || repeat_move_new(&new_m, 4_096, 10, 5),
    )?;
    run_ab_pair(
        out,
        "transact_direct (rwlock/atomic)",
        40_000,
        || repeat_move_old(&old_d, 40_000, 10, 5),
        || repeat_move_new(&new_m, 40_000, 10, 5),
    )?;
    run_ab_pair(
        out,
        "transact_noop (worker/new)",
        4_096,
        || repeat_move_old(&old_wn, 4_096, 10, 5),
        || repeat_move_new(&new_n, 4_096, 10, 5),
    )?;
    run_ab_pair(
        out,
        "transact_new (mock_fw/noop)",
        40_000,
        || repeat_move_new(&new_m, 40_000, 10, 5),
        || repeat_move_new(&new_n, 40_000, 10, 5),
    )
}

fn run_move_r_ab(out: &mut impl Write) -> io::Result<()> {
    let old_w = legacy::LegacyDevice::worker_with(Arc::new(MockTransport::without_recording()));
    let old_d = legacy::LegacyDevice::direct_with(Arc::new(MockTransport::without_recording()));
    let Ok(new_m) = make_new_dev(MockTransport::without_recording()) else {
        return Ok(());
    };
    let Ok(new_n) = make_new_dev(NoopTransport::new()) else {
        return Ok(());
    };

    run_ab_pair(
        out,
        "move_r_32767 (worker/new)",
        4,
        || repeat_move_old(&old_w, 4, 32767, 0),
        || repeat_move_new(&new_m, 4, 32767, 0),
    )?;
    run_ab_pair(
        out,
        "move_r_32767 (direct/new)",
        100,
        || repeat_move_old(&old_d, 100, 32767, 0),
        || repeat_move_new(&new_m, 100, 32767, 0),
    )?;
    run_ab_pair(
        out,
        "move_r_32767_new (mock/noop)",
        100,
        || repeat_move_new(&new_m, 100, 32767, 0),
        || repeat_move_new(&new_n, 100, 32767, 0),
    )?;
    run_ab_pair(
        out,
        "segment_move_delta (32767)",
        5_000,
        || {
            for _ in 0..5_000 {
                black_box(work_seg_legacy(black_box(32767), 0));
            }
            Ok(())
        },
        || {
            for _ in 0..5_000 {
                black_box(work_seg_new(black_box(32767), 0));
            }
            Ok(())
        },
    )
}

fn run_pure_ab(out: &mut impl Write) -> io::Result<()> {
    run_ab_pair(
        out,
        "path_vid_pid_filter (x32)",
        2_000,
        || repeat_pure(2_000, work_paths_legacy),
        || repeat_pure(2_000, work_paths_new),
    )?;
    run_ab_pair(
        out,
        "hotkey_parse (x12)",
        2_000,
        || repeat_pure(2_000, work_hotkeys_legacy),
        || repeat_pure(2_000, work_hotkeys_new),
    )?;
    run_ab_pair(
        out,
        "ascii_key (0..=255)",
        20_000,
        || repeat_pure(20_000, work_ascii_legacy),
        || repeat_pure(20_000, work_ascii_new),
    )?;
    run_ab_pair(
        out,
        "vk_to_hid (0..=255 ref)",
        40_000,
        || repeat_pure(40_000, work_vk_batch),
        || repeat_pure(40_000, work_vk_batch),
    )?;
    run_ab_pair(
        out,
        "keyboard_6kro_encode (x8)",
        50_000,
        || {
            let mut b = [0; 65];
            for _ in 0..50_000 {
                work_kb_legacy(&mut b);
            }
            Ok(())
        },
        || {
            let mut b = [0; 65];
            for _ in 0..50_000 {
                work_kb_new(&mut b);
            }
            Ok(())
        },
    )?;
    run_ab_pair(
        out,
        "abs_coord_to_hid (x8)",
        100_000,
        || repeat_pure(100_000, work_abs_legacy),
        || repeat_pure(100_000, work_abs_new),
    )
}

fn repeat_pure<T>(n: usize, mut f: impl FnMut() -> T) -> Result<(), String> {
    for _ in 0..n {
        black_box(f());
    }
    Ok(())
}

fn bench_transact_pipeline(c: &mut Criterion) {
    let old_w = legacy::LegacyDevice::worker_with(Arc::new(MockTransport::without_recording()));
    let old_d = legacy::LegacyDevice::direct_with(Arc::new(MockTransport::without_recording()));
    let Ok(new_m) = make_new_dev(MockTransport::without_recording()) else {
        return;
    };
    let Ok(new_n) = make_new_dev(NoopTransport::new()) else {
        return;
    };

    let mut g = c.benchmark_group("transact_pipeline");
    g.bench_function("legacy_worker_rwlock", |b| {
        b.iter(|| black_box(old_w.move_r(black_box(10), black_box(5)).is_ok()))
    });
    g.bench_function("legacy_direct_rwlock", |b| {
        b.iter(|| black_box(old_d.move_r(black_box(10), black_box(5)).is_ok()))
    });
    g.bench_function("new_atomic_mock_fw", |b| {
        b.iter(|| black_box(new_m.move_r(black_box(10), black_box(5)).is_ok()))
    });
    g.bench_function("new_atomic_noop", |b| {
        b.iter(|| black_box(new_n.move_r(black_box(10), black_box(5)).is_ok()))
    });
    g.finish();
}

fn bench_move_r_32767(c: &mut Criterion) {
    let old_w = legacy::LegacyDevice::worker_with(Arc::new(MockTransport::without_recording()));
    let Ok(new_m) = make_new_dev(MockTransport::without_recording()) else {
        return;
    };
    let Ok(new_n) = make_new_dev(NoopTransport::new()) else {
        return;
    };

    let mut g = c.benchmark_group("move_r_32767");
    g.sample_size(20);
    g.bench_function("legacy_worker_per_seg_lock", |b| {
        b.iter(|| black_box(old_w.move_r(black_box(32767), black_box(0)).is_ok()))
    });
    g.bench_function("new_single_lock_mock_fw", |b| {
        b.iter(|| black_box(new_m.move_r(black_box(32767), black_box(0)).is_ok()))
    });
    g.bench_function("new_single_lock_noop", |b| {
        b.iter(|| black_box(new_n.move_r(black_box(32767), black_box(0)).is_ok()))
    });
    g.bench_function("segment_move_delta_only", |b| {
        b.iter(|| black_box(work_seg_new(black_box(32767), 0)))
    });
    g.finish();
}

fn bench_path_vid_pid_filter(c: &mut Criterion) {
    let mut g = c.benchmark_group("path_vid_pid_filter");
    g.bench_function("legacy_lowercase_heap", |b| {
        b.iter(|| black_box(work_paths_legacy()))
    });
    g.bench_function("new_zero_alloc_scan", |b| {
        b.iter(|| black_box(work_paths_new()))
    });
    g.finish();
}

fn bench_hotkey_and_ascii(c: &mut Criterion) {
    let mut g = c.benchmark_group("hotkey_and_ascii");
    g.bench_function("hotkey_parse_legacy_heap", |b| {
        b.iter(|| black_box(work_hotkeys_legacy()))
    });
    g.bench_function("hotkey_parse_new_stack", |b| {
        b.iter(|| black_box(work_hotkeys_new()))
    });
    g.bench_function("ascii_key_legacy_match", |b| {
        b.iter(|| black_box(work_ascii_legacy()))
    });
    g.bench_function("ascii_key_new_const_lut", |b| {
        b.iter(|| black_box(work_ascii_new()))
    });
    g.bench_function("vk_to_hid_256", |b| b.iter(|| black_box(work_vk_batch())));
    g.finish();
}

fn bench_keyboard_6kro_and_abs(c: &mut Criterion) {
    let mut g = c.benchmark_group("keyboard_6kro_and_abs");
    let mut buf = [0u8; FEATURE_REPORT_LEN];
    g.bench_function("kb_6kro_legacy", |b| b.iter(|| work_kb_legacy(&mut buf)));
    g.bench_function("kb_6kro_new_compact", |b| b.iter(|| work_kb_new(&mut buf)));
    g.bench_function("abs_coord_legacy", |b| {
        b.iter(|| black_box(work_abs_legacy()))
    });
    g.bench_function("abs_coord_new", |b| b.iter(|| black_box(work_abs_new())));
    g.finish();
}

criterion_group!(
    hot_paths,
    bench_transact_pipeline,
    bench_move_r_32767,
    bench_path_vid_pid_filter,
    bench_hotkey_and_ascii,
    bench_keyboard_6kro_and_abs
);

fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::var_os("MSDK_BENCH_AB").is_some() {
        run_ab_report()?;
        return Ok(());
    }
    if let Err(e) = verify_all() {
        return Err(e.into());
    }
    hot_paths();
    Criterion::default().configure_from_args().final_summary();
    Ok(())
}
