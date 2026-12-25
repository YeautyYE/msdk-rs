//! Device transport multiplexer: Windows `Direct`/`Worker` and cross-platform `Custom`.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::hid::{HidError, HidTransport, FEATURE_REPORT_LEN};
use crate::IoStats;

const BUSY_RETRY: u32 = 8;

/// Unified transport wrapper owning I/O statistics and last-error tracking.
pub(super) struct Transport {
    stats: Arc<Stats>,
    inner: Inner,
    last_error: Mutex<Option<(u64, String)>>,
}

enum Inner {
    Custom(Arc<dyn HidTransport>),
    #[cfg(windows)]
    Direct(crate::hid::HidDevice),
    #[cfg(windows)]
    Worker(worker::Worker),
}

impl std::fmt::Debug for Transport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Transport").finish_non_exhaustive()
    }
}

impl Transport {
    pub(super) fn custom(t: Arc<dyn HidTransport>) -> Self {
        Self {
            stats: Arc::new(Stats::default()),
            inner: Inner::Custom(t),
            last_error: Mutex::new(None),
        }
    }
    #[cfg(windows)]
    pub(super) fn direct(dev: crate::hid::HidDevice) -> Self {
        Self {
            stats: Arc::new(Stats::default()),
            inner: Inner::Direct(dev),
            last_error: Mutex::new(None),
        }
    }
    #[cfg(windows)]
    pub(super) fn worker(dev: crate::hid::HidOverlapped, opts: crate::OpenOptions) -> Self {
        let stats = Arc::new(Stats::default());
        Self {
            inner: Inner::Worker(worker::Worker::new(dev, opts, Arc::clone(&stats))),
            stats,
            last_error: Mutex::new(None),
        }
    }

    #[inline]
    pub(super) fn transact(
        &self,
        frame: &[u8; FEATURE_REPORT_LEN],
    ) -> Result<[u8; FEATURE_REPORT_LEN], HidError> {
        let res = match &self.inner {
            Inner::Custom(t) => transact_retry(|f| t.transact(f), frame, &self.stats),
            #[cfg(windows)]
            Inner::Direct(d) => transact_retry(
                |f| {
                    d.set_feature_frame(f)?;
                    let mut r = [0u8; FEATURE_REPORT_LEN];
                    d.get_feature_frame(&mut r)?;
                    Ok(r)
                },
                frame,
                &self.stats,
            ),
            #[cfg(windows)]
            Inner::Worker(w) => w.transact(frame),
        };
        if let Err(e) = &res {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            *self.last_error.lock().unwrap_or_else(|e| e.into_inner()) = Some((now, e.to_string()));
        }
        res
    }

    #[inline]
    pub(super) fn cursor_pos(&self) -> Result<(i32, i32), HidError> {
        match &self.inner {
            Inner::Custom(t) => t.cursor_pos(),
            #[cfg(windows)]
            Inner::Direct(_) | Inner::Worker(_) => crate::hid::system_cursor_pos(),
        }
    }
    #[inline]
    pub(super) fn stats(&self) -> IoStats {
        self.stats.snapshot()
    }
    pub(super) fn last_error(&self) -> Option<(u64, String)> {
        self.last_error
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
}

#[inline]
fn transact_retry(
    mut send: impl FnMut(&[u8; FEATURE_REPORT_LEN]) -> Result<[u8; FEATURE_REPORT_LEN], HidError>,
    frame: &[u8; FEATURE_REPORT_LEN],
    stats: &Stats,
) -> Result<[u8; FEATURE_REPORT_LEN], HidError> {
    for _ in 0..BUSY_RETRY {
        let resp = send(frame).inspect_err(|_| {
            stats.io_err.fetch_add(1, Ordering::Relaxed);
        })?;
        if resp[2] == 0xCC {
            stats.busy.fetch_add(1, Ordering::Relaxed);
            continue;
        }
        stats.ok.fetch_add(1, Ordering::Relaxed);
        return Ok(resp);
    }
    stats.io_err.fetch_add(1, Ordering::Relaxed);
    Err(HidError::Io("设备持续忙（应答 0xCC）".into()))
}

#[derive(Default)]
struct Stats {
    ok: AtomicU64,
    busy: AtomicU64,
    io_err: AtomicU64,
    timeout: AtomicU64,
    keepalive: AtomicU64,
}
impl Stats {
    #[inline]
    fn snapshot(&self) -> IoStats {
        IoStats {
            commands_ok: self.ok.load(Ordering::Relaxed),
            busy_retries: self.busy.load(Ordering::Relaxed),
            io_errors: self.io_err.load(Ordering::Relaxed),
            timeouts: self.timeout.load(Ordering::Relaxed),
            keepalives: self.keepalive.load(Ordering::Relaxed),
        }
    }
}

#[cfg(windows)]
#[expect(
    clippy::excessive_nesting,
    reason = "Windows worker thread and slot state machine live inside a submodule"
)]
mod worker {
    use super::{Stats, BUSY_RETRY};
    use crate::hid::{HidError, HidOverlapped, FEATURE_REPORT_LEN};
    use crate::OpenOptions;
    use std::collections::VecDeque;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Condvar, Mutex};
    use std::thread::JoinHandle;
    use std::time::{Duration, Instant};

    const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(1);
    const SLOT_COUNT: usize = 64;

    pub(super) struct Worker {
        shared: Arc<Shared>,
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

    struct Shared {
        dev: Arc<HidOverlapped>,
        slots: Box<[Slot]>,
        free: Mutex<VecDeque<usize>>,
        free_cv: Condvar,
        ready: Mutex<VecDeque<usize>>,
        ready_cv: Condvar,
        shutdown: AtomicBool,
        command_timeout: Option<Duration>,
        keepalive: bool,
        stats: Arc<Stats>,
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

    impl Worker {
        pub(super) fn new(dev: HidOverlapped, opts: OpenOptions, stats: Arc<Stats>) -> Self {
            let slots = (0..SLOT_COUNT)
                .map(|_| Slot {
                    m: Mutex::new(SlotInner::default()),
                    cv: Condvar::new(),
                })
                .collect();
            let shared = Arc::new(Shared {
                dev: Arc::new(dev),
                slots,
                free: Mutex::new((0..SLOT_COUNT).collect()),
                free_cv: Condvar::new(),
                ready: Mutex::new(VecDeque::new()),
                ready_cv: Condvar::new(),
                shutdown: AtomicBool::new(false),
                command_timeout: opts.command_timeout,
                keepalive: opts.keepalive,
                stats,
            });
            let s2 = Arc::clone(&shared);
            let thread = spawn_worker(s2, opts.high_priority);
            Self { shared, thread }
        }

        pub(super) fn transact(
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
            let deadline = self.shared.command_timeout.map(|t| Instant::now() + t);
            let mut m = slot.m.lock().unwrap_or_else(|e| e.into_inner());
            while m.state != 2 {
                let Some(d) = deadline else {
                    m = slot.cv.wait(m).unwrap_or_else(|e| e.into_inner());
                    continue;
                };
                let now = Instant::now();
                if now >= d {
                    m.state = 3;
                    drop(m);
                    self.shared.stats.timeout.fetch_add(1, Ordering::Relaxed);
                    return Err(HidError::TimedOut(
                        self.shared
                            .command_timeout
                            .map_or(0, |t| t.as_millis() as u32),
                    ));
                }
                m = slot
                    .cv
                    .wait_timeout(m, d - now)
                    .unwrap_or_else(|e| e.into_inner())
                    .0;
            }
            let (resp, err) = (m.resp, m.err.take());
            m.state = 0;
            drop(m);
            self.release_slot(idx);
            err.map_or(Ok(resp), Err)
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

    fn next_job(shared: &Shared) -> Option<usize> {
        let mut q = shared.ready.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if shared.shutdown.load(Ordering::Relaxed) {
                return None;
            }
            if let Some(i) = q.pop_front() {
                return Some(i);
            }
            if !shared.keepalive {
                q = shared.ready_cv.wait(q).unwrap_or_else(|e| e.into_inner());
                continue;
            }
            q = shared
                .ready_cv
                .wait_timeout(q, KEEPALIVE_INTERVAL)
                .unwrap_or_else(|e| e.into_inner())
                .0;
            let mut r = [0u8; FEATURE_REPORT_LEN];
            if shared
                .dev
                .get_feature_frame_ol(&mut r, shared.command_timeout)
                .is_ok()
            {
                shared.stats.keepalive.fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    fn run(shared: Arc<Shared>) {
        while let Some(idx) = next_job(&shared) {
            let Some(slot) = shared.slots.get(idx) else {
                continue;
            };
            let frame = slot.m.lock().unwrap_or_else(|e| e.into_inner()).frame;
            let result = execute(&shared, &frame);
            let mut m = slot.m.lock().unwrap_or_else(|e| e.into_inner());
            if m.state == 3 {
                m.state = 0;
                drop(m);
                shared
                    .free
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push_back(idx);
                shared.free_cv.notify_one();
                continue;
            }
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

    fn execute(
        shared: &Shared,
        frame: &[u8; FEATURE_REPORT_LEN],
    ) -> Result<[u8; FEATURE_REPORT_LEN], HidError> {
        shared
            .dev
            .set_feature_frame_ol(frame, shared.command_timeout)?;
        let mut resp = [0u8; FEATURE_REPORT_LEN];
        for _ in 0..BUSY_RETRY {
            shared
                .dev
                .get_feature_frame_ol(&mut resp, shared.command_timeout)?;
            if resp[2] == 0xCC {
                shared.stats.busy.fetch_add(1, Ordering::Relaxed);
                continue;
            }
            return Ok(resp);
        }
        Err(HidError::Io("设备持续忙（应答 0xCC）".into()))
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "worker falls back gracefully if OS thread spawn fails"
    )]
    fn spawn_worker(shared: Arc<Shared>, high_priority: bool) -> Option<JoinHandle<()>> {
        std::thread::Builder::new()
            .name("msdk-hid-io".into())
            .spawn(move || {
                if high_priority {
                    set_time_critical();
                }
                run(shared);
            })
            .ok()
    }

    fn set_time_critical() {
        use windows_sys::Win32::System::Threading::{
            GetCurrentProcess, GetCurrentThread, SetProcessPriorityBoost, SetThreadPriority,
            THREAD_PRIORITY_TIME_CRITICAL,
        };
        // SAFETY: Current thread pseudo-handle is always valid.
        let t = unsafe { GetCurrentThread() };
        // SAFETY: Setting priority on the current thread is safe.
        let _ = unsafe { SetThreadPriority(t, THREAD_PRIORITY_TIME_CRITICAL) };
        // SAFETY: Current process pseudo-handle is always valid.
        let p = unsafe { GetCurrentProcess() };
        // SAFETY: Disabling priority boost on the current process is safe.
        let _ = unsafe { SetProcessPriorityBoost(p, 1) };
    }
}
