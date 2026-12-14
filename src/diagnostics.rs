//! Bounded local Pulse diagnostics. Public producers never receive a path,
//! free-form text, packet samples, watch identity, or a disk error.
mod events;
mod report;
#[cfg(any(test, feature = "arm-calibration"))]
pub(crate) mod forensics;
pub(crate) use events::*;

use std::{
    collections::VecDeque,
    fs::{self, File, OpenOptions},
    io::{self, ErrorKind, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{
        OnceLock,
        atomic::{AtomicU64, AtomicUsize, Ordering},
        mpsc::{self, Receiver, SyncSender, TrySendError},
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const FILE: &str = "pulse.log";
const PREVIOUS: &str = "pulse.log.1";
const FILES: [&str; 4] = [FILE, PREVIOUS, "pulse.log.2", "pulse.log.3"];
const MAX_FILE: u64 = 1024 * 1024;
const REPLAY_FILES: [&str; 4] = ["vr-replay.jsonl", "vr-replay.jsonl.1", "vr-replay.jsonl.2", "vr-replay.jsonl.3"];
const MOTION_FILES: [&str; 4] = ["motion-replay.jsonl","motion-replay.jsonl.1","motion-replay.jsonl.2","motion-replay.jsonl.3"];
const VERSION: &str = env!("CARGO_PKG_VERSION");
const QUEUE: usize = 256;
const NORMAL: usize = QUEUE - 32;
const MAX_FLUSH: Duration = Duration::from_millis(250);
const RETRY_IO: Duration = Duration::from_secs(3);

macro_rules! names {
    ($vis:vis enum $name:ident { $($item:ident => $value:literal),+ $(,)? }) => {
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        $vis enum $name { $($item),+ }
        impl $name {
            fn text(self) -> &'static str { match self { $(Self::$item => $value),+ } }
        }
    };
}

names!(pub(crate) enum EventKind {
    Start => "start", Phase => "phase", Reason => "reason", Accept => "accept",
    Retry => "retry", Timeout => "timeout", Stop => "stop",
    // One-second limiter keys must distinguish transitory movement, a
    // single noisy rest and a final non-overlapping pair of witnesses.
    RotationWindow => "rotation_window", RestWindow => "rest_window",
    PairedWindows => "paired_windows",
});
names!(pub(crate) enum Phase {
    Prepare => "prepare", Still => "still", Turn => "turn", Hold => "hold",
    Retry => "retry", Closing => "closing", Complete => "complete", Unverified => "unverified",
    Cancelled => "cancelled", Failed => "failed", Waiting => "waiting", Starting => "starting",
});
names!(pub(crate) enum Quality {
    Unknown => "unknown", Waiting => "waiting", Accepted => "accepted", Rejected => "rejected",
    Verified => "verified", Unverified => "unverified",
});
names!(pub(crate) enum MetricKind {
    Degrees => "deg", Counts => "counts", Milliseconds => "ms",
    Pairs => "pairs",
    Above => "samples", Percent => "percent", RadiansPerSecond => "rad/s",
});

/// The input string is never retained. Only this fixed code list is emitted.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Reason(Option<&'static str>);
impl Reason {
    pub(crate) const NONE: Self = Self(None);

    pub(crate) fn from_code(code: &str) -> Self {
        const ALLOWED: &[&str] = &[
            "D0",
            "P1",
            "P2",
            "P3",
            "P4",
            "P5",
            "M0",
            "M1",
            "M2",
            "M3",
            "H0",
            "H1",
            "H2",
            "H3",
            "H4",
            "H4p",
            "H4q",
            "H5",
            "H6",
            "H7",
            "H7d",
            "H7z",
            "H8",
            "H9",
            "R0",
            "R1",
            "R2",
            "R3",
            "R4",
            "R4p",
            "R4q",
            "R5",
            "R6",
            "R7",
            "R7d",
            "R7z",
            "R8",
            "R9",
            "R10",
            "R11",
            "R12",
            "T1",
            "U1",
            "A1",
            "A2",
            "A3",
            "S0",
            "S1",
            "S2",
            "S3",
            "S4",
            "S5",
            "F0",
            "F1",
            "F2",
            "F3",
            "F4",
            "F5",
            "F6",
            "F7",
            "F8",
            "F9",
            "V1",
            "V2",
            "V3",
            "V4",
            "V5",
            "V6",
            "V7",
            "V8",
            "V9",
            "V10",
            "X1",
            "X2",
            "X3",
            "X4",
            "X5",
            "X6",
            "X7",
            "X8",
            "X9",
            "B01",
            "B02",
            "B03",
            "B04",
            "B05",
            "B06",
            "B07",
            "B08",
            "B09",
            "B10",
            "B11",
            "B12",
            "B13",
            "T01",
            "T02",
            "U01",
            "U02",
            "U03",
            "U04",
            "U05",
            "U06",
            "U07",
            "U08",
            "U09",
            "H01",
            "H02",
            "H03",
            "H04",
            "H05",
            "H06",
            "S01",
            "S02",
            "S03",
            "S04",
            "S05",
            "S06",
            "S07",
            "S08",
            "CAPACITY",
            "TIMEOUT",
            "BLUR",
            "RESET",
            "DISCONNECT",
        ];
        Self(ALLOWED.iter().copied().find(|&v| v == code))
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Metric {
    pub(crate) kind: MetricKind,
    pub(crate) value: f64,
    pub(crate) threshold: Option<f64>,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Window {
    pub(crate) packet: Option<[Option<u64>; 5]>,
    pub(crate) ms: u32,
    pub(crate) pairs: u32,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Event {
    pub(crate) attempt: u32,
    pub(crate) kind: EventKind,
    pub(crate) step: Option<u8>,
    pub(crate) phase: Phase,
    pub(crate) reason: Reason,
    pub(crate) elapsed: Duration,
    pub(crate) metric: Option<Metric>,
    pub(crate) quality: Quality,
    pub(crate) window: Option<Window>,
}

impl Event {
    fn priority(self) -> bool {
        !matches!(
            self.kind,
            EventKind::Phase
                | EventKind::Reason
                | EventKind::RotationWindow
                | EventKind::RestWindow
                | EventKind::PairedWindows
        )
    }
}

fn ms(t: Duration) -> u64 {
    u64::try_from(t.as_millis()).unwrap_or(u64::MAX)
}

fn utc() -> Option<u64> {
    SystemTime::now().duration_since(UNIX_EPOCH).ok().map(ms)
}

fn json_number(v: Option<u64>) -> String {
    v.map_or_else(|| "null".into(), |n| n.to_string())
}

fn decimal(n: f64) -> Option<String> {
    (n.is_finite() && n.abs() <= 1e12).then(|| format!("{n:.6}"))
}

fn record_line(e: Event, abs: Option<u64>) -> String {
    let metric = e.metric.and_then(|m| {
        let value = decimal(m.value)?;
        let threshold = m
            .threshold
            .and_then(decimal)
            .unwrap_or_else(|| "null".into());
        Some(format!(
            "{{\"unit\":\"{}\",\"value\":{value},\"threshold\":{threshold}}}",
            m.kind.text()
        ))
    });
    let reason = e
        .reason
        .0
        .map_or_else(|| "null".into(), |r| format!("\"{r}\""));
    let step = json_number(e.step.filter(|n| (1..=3).contains(n)).map(u64::from));
    let attempt = e.attempt;
    let window = e.window.map_or_else(
        || "null".into(),
        |w| if let Some(fields)=w.packet {
            let [a,g,tick,gyro_tick,pc]=fields.map(json_number);
            format!("{{\"pairs\":{},\"acc_utc_delta_ms\":{a},\"gyro_utc_delta_ms\":{g},\"acc_tick_delta\":{tick},\"gyro_tick_delta\":{gyro_tick},\"host_arrival_delta_ms\":{pc}}}",w.pairs)
        } else {
            format!("{{\"window_ms\":{},\"pairs\":{}}}",w.ms,w.pairs)
        },
    );
    let operation = e.kind.text();
    let outcome = e.quality.text();
    let level = if matches!(e.kind, EventKind::Retry | EventKind::Timeout)
        || matches!(e.quality, Quality::Rejected | Quality::Unverified)
    {
        "WARN"
    } else {
        "INFO"
    };
    format!(
        "{{\"schema\":1,\"version\":\"{VERSION}\",\"utc_unix_ms\":{},\"elapsed_ms\":{},\"subsystem\":\"WristCalibration\",\"attempt\":{attempt},\"kind\":\"{operation}\",\"operation\":\"{operation}\",\"outcome\":\"{outcome}\",\"level\":\"{level}\",\"step\":{step},\"phase\":\"{}\",\"reason\":{reason},\"quality\":\"{outcome}\",\"metric\":{},\"window\":{window}}}\n",
        json_number(abs),
        ms(e.elapsed),
        e.phase.text(),
        metric.as_deref().unwrap_or("null"),
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Key(
    EventKind,
    Option<u8>,
    Phase,
    Reason,
    Quality,
    Option<MetricKind>,
);

#[derive(Default)]
struct Throttle(VecDeque<(Key, Instant)>);
impl Throttle {
    fn admit(&mut self, e: Event, now: Instant) -> bool {
        if e.kind == EventKind::Start {
            self.0.clear();
        }
        if e.priority() {
            return true;
        }
        let key = Key(
            e.kind,
            e.step,
            e.phase,
            e.reason,
            e.quality,
            e.metric.map(|m| m.kind),
        );
        self.0
            .retain(|(_, at)| now.saturating_duration_since(*at) < Duration::from_secs(1));
        if self.0.iter().any(|(k, _)| *k == key) {
            return false;
        }
        if self.0.len() == 32 {
            self.0.pop_front();
        }
        self.0.push_back((key, now));
        true
    }
}

struct Application {
    subsystem: Subsystem,
    operation: Operation,
    outcome: Outcome,
    elapsed_ms: u64,
    level: &'static str,
}

fn name(v: &impl std::fmt::Debug) -> Option<String> {
    // Refuse to serialize any accidentally data-bearing future variants.
    let id = format!("{v:?}");
    (!id.is_empty() && id.len() <= 48 && id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_'))
        .then_some(id)
}

impl Application {
    fn line(&self, abs: Option<u64>) -> Option<String> {
        let (sub, op, result) = (
            name(&self.subsystem)?,
            name(&self.operation)?,
            name(&self.outcome)?,
        );
        Some(format!(
            "{{\"schema\":1,\"version\":\"{VERSION}\",\"utc_unix_ms\":{},\"elapsed_ms\":{},\"subsystem\":\"{sub}\",\"operation\":\"{op}\",\"outcome\":\"{result}\",\"level\":\"{}\"}}\n",
            json_number(abs),
            self.elapsed_ms,
            self.level
        ))
    }
}

enum Item {
    Wrist(Event),
    Application(Application),
    #[cfg(feature = "arm-calibration")]
    Replay(String),
    Report(bool, SyncSender<Option<String>>),
    Flush(SyncSender<bool>),
}

struct Queued {
    item: Item,
    normal: bool,
    at: Instant,
    abs: Option<u64>,
    qpc_ns: Option<u64>,
}

#[derive(Default)]
struct Stats {
    normal: AtomicUsize,
    dropped: AtomicU64,
}

struct Port {
    tx: SyncSender<Queued>,
    stats: std::sync::Arc<Stats>,
    start: Instant,
}

static PORT: OnceLock<Option<Port>> = OnceLock::new();

fn permitted() -> bool {
    #[cfg(all(windows, not(test), not(feature = "study")))]
    {
        !crate::config::AUDIT.load(Ordering::Relaxed)
    }
    #[cfg(not(all(windows, not(test), not(feature = "study"))))]
    {
        false
    }
}

fn port() -> Option<&'static Port> {
    if !permitted() {
        return None;
    }
    PORT.get_or_init(|| {
        let (tx, rx) = mpsc::sync_channel(QUEUE);
        let stats = std::sync::Arc::new(Stats::default());
        let state = stats.clone();
        let start = Instant::now();
        thread::Builder::new()
            .name("pulse-diagnostics".into())
            .spawn(move || {
                // In test/study this branch is unreachable; never even resolve LocalAppData on UI.
                if let Some(dir) = std::env::var_os("LOCALAPPDATA")
                    .filter(|p| Path::new(p).is_absolute())
                    .map(|p| PathBuf::from(p).join("NyadesPulse"))
                {
                    if let Ok(guards) = checked_folder(&dir) {
                        run(rx, &state, Sink::new(dir, MAX_FILE), guards);
                    }
                }
            })
            .ok()?;
        Some(Port { tx, stats, start })
    })
    .as_ref()
}

fn clock_origin() -> Instant {
    static ZERO: OnceLock<Instant> = OnceLock::new();
    *ZERO.get_or_init(Instant::now)
}

#[cfg(all(windows, feature = "arm-calibration"))]
fn qpc_ns() -> Option<u64> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn QueryPerformanceCounter(value: *mut i64) -> i32;
        fn QueryPerformanceFrequency(value: *mut i64) -> i32;
    }
    static FREQUENCY: OnceLock<Option<u64>> = OnceLock::new();
    let hz = (*FREQUENCY.get_or_init(|| {
        let mut f = 0i64;
        // The API writes only to the initialized, live scalar.
        let ok = unsafe { QueryPerformanceFrequency(&raw mut f) };
        (ok != 0 && f > 0).then_some(f as u64)
    }))?;
    let mut counter = 0i64;
    let ok = unsafe { QueryPerformanceCounter(&raw mut counter) };
    if ok == 0 || counter < 0 { return None; }
    u64::try_from(u128::from(counter as u64) * 1_000_000_000u128 / u128::from(hz)).ok()
}
#[cfg(not(all(windows, feature = "arm-calibration")))]
fn qpc_ns() -> Option<u64> { None }

fn queue(tx: &SyncSender<Queued>, stats: &Stats, item: Item, priority: bool) {
    let normal = !priority;
    if normal
        && stats
            .normal
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
                (n < NORMAL).then_some(n + 1)
            })
            .is_err()
    {
        stats.dropped.fetch_add(1, Ordering::Relaxed);
        return;
    }
    let _ = clock_origin();
    let at = Instant::now();
    if tx
        .try_send(Queued {
            item,
            normal,
            at,
            abs: utc(),
            qpc_ns: qpc_ns(),
        })
        .is_err()
    {
        if normal {
            stats.normal.fetch_sub(1, Ordering::Relaxed);
        }
        stats.dropped.fetch_add(1, Ordering::Relaxed);
    }
}

#[cfg(test)]
thread_local! {
    static TEST_EVENTS: std::cell::RefCell<Option<Vec<Event>>> = const {
        std::cell::RefCell::new(None)
    };
}

/// Only calls to emit on this thread, while f is running, are captured.
/// There is no production writer in tests and nothing calls LocalAppData.
#[cfg(test)]
pub(crate) fn testing(f: impl FnOnce()) -> Vec<Event> {
    struct Clear;
    impl Drop for Clear {
        fn drop(&mut self) {
            TEST_EVENTS.with(|slot| {
                slot.borrow_mut().take();
            });
        }
    }
    TEST_EVENTS.with(|slot| {
        let mut slot = slot.borrow_mut();
        assert!(slot.is_none(), "diagnostic test capture is not nestable");
        *slot = Some(Vec::new());
    });
    let _reset = Clear;
    f();
    TEST_EVENTS.with(|slot| slot.borrow_mut().take().unwrap_or_default())
}

/// Nonblocking local wrist event; failure cannot change calibration or Stop.
pub(crate) fn emit(event: Event) {
    #[cfg(test)]
    TEST_EVENTS.with(|slot| {
        if let Some(events) = slot.borrow_mut().as_mut() {
            events.push(event);
        }
    });
    if let Some(p) = port() {
        queue(&p.tx, &p.stats, Item::Wrist(event), event.priority());
    }
}

#[cfg(all(test, feature = "arm-calibration", not(feature = "study")))]
thread_local! {
    static SIM_PORT: std::cell::RefCell<Option<Port>> = const { std::cell::RefCell::new(None) };
}
/// Exercise the production typed event serialization, dedupe and disk sink
/// under the synthetic profile only. No global worker or app profile lookup.
#[cfg(all(test, feature = "arm-calibration", not(feature = "study")))]
pub(crate) fn with_auto_log(f: impl FnOnce()) -> PathBuf {
    struct Clear;
    impl Drop for Clear {
        fn drop(&mut self) {
            SIM_PORT.with(|v| v.borrow_mut().take());
        }
    }
    let root = std::env::current_dir()
        .unwrap()
        .join("target")
        .join("arm-fixtures");
    assert_eq!(std::env::var_os("LOCALAPPDATA").unwrap(), root.as_os_str());
    let dir = root.join(format!("auto-proof-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let (tx, rx) = mpsc::sync_channel(QUEUE);
    let stats = std::sync::Arc::new(Stats::default());
    SIM_PORT.with(|v| {
        assert!(
            v.borrow_mut()
                .replace(Port {
                    tx,
                    stats: stats.clone(),
                    start: Instant::now()
                })
                .is_none()
        )
    });
    let reset = Clear;
    f();
    drop(reset);
    run(rx, &stats, Sink::new(dir.clone(), MAX_FILE), vec![]);
    assert_eq!(stats.dropped.load(Ordering::Relaxed), 0);
    dir.join(FILE)
}
/// Nonblocking application event. Enum debug names, never a formatted error string.
pub(crate) fn record(sub: Subsystem, op: Operation, outcome: Outcome) {
    #[cfg(all(test, feature = "arm-calibration", not(feature = "study")))]
    SIM_PORT.with(|v| {
        if let Some(p) = v.borrow().as_ref() {
            record_at(p, sub, op, outcome)
        }
    });
    if let Some(p) = port() {
        record_at(p, sub, op, outcome)
    }
}
#[cfg(all(feature = "arm-calibration", not(test)))]
fn enqueue_replay(line: String) {
    if let Some(p) = port() { queue(&p.tx, &p.stats, Item::Replay(line), false); }
}

fn record_at(p: &Port, sub: Subsystem, op: Operation, outcome: Outcome) {
    let level = match outcome.level() {
        "ERROR" => "ERROR",
        "WARN" => "WARN",
        "TRACE" => "TRACE",
        "DEBUG" => "DEBUG",
        _ => "INFO",
    };
    let item = Application {
        subsystem: sub,
        operation: op,
        outcome,
        level,
        elapsed_ms: ms(p.start.elapsed()),
    };
    queue(
        &p.tx,
        &p.stats,
        Item::Application(item),
        matches!(level, "ERROR" | "WARN"),
    );
}

/// Best-effort normal-exit drain. Never call this from sensor/Stop dispatch.
/// This does not start a worker when there were no diagnostics.
pub(crate) fn flush(timeout: Duration) -> bool {
    let Some(Some(p)) = PORT.get() else {
        return true;
    };
    let deadline = Instant::now() + timeout.min(MAX_FLUSH);
    let (a, b) = mpsc::sync_channel(1);
    let mut command = Queued {
        item: Item::Flush(a),
        normal: false,
        at: Instant::now(),
        abs: None,
        qpc_ns: qpc_ns(),
    };
    loop {
        match p.tx.try_send(command) {
            Ok(()) => break,
            Err(TrySendError::Disconnected(_)) => return false,
            Err(TrySendError::Full(c)) => {
                command = c;
                let left = deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return false;
                }
                thread::sleep(left.min(Duration::from_millis(1)));
            }
        }
    }
    b.recv_timeout(deadline.saturating_duration_since(Instant::now()))
        .unwrap_or(false)
}

pub(crate) fn bug_report(include_motion: bool) -> Option<String> {
    let p = port()?;
    let (reply, result) = mpsc::sync_channel(1);
    queue(&p.tx, &p.stats, Item::Report(include_motion, reply), true);
    result.recv_timeout(Duration::from_millis(1500)).ok().flatten()
}

fn dropped_line(n: u64) -> String {
    format!(
        "{{\"schema\":1,\"version\":\"{VERSION}\",\"utc_unix_ms\":{},\"kind\":\"dropped\",\"count\":{n}}}\n",
        json_number(utc())
    )
}

fn run(rx: Receiver<Queued>, stats: &Stats, mut sink: Sink, _guards: Vec<File>) {
    #[cfg(feature = "arm-calibration")]
    let mut replay = Sink::new(sink.dir.clone(), if cfg!(feature="vr-diagnostic-capture") {32*1024*1024} else {8*1024*1024});
    #[cfg(feature = "arm-calibration")]
    { replay.names = if cfg!(feature="vr-diagnostic-capture") {REPLAY_FILES} else {MOTION_FILES}; }
    let started = clock_origin();
    let session = format!("{}-{}", utc().unwrap_or_default(), std::process::id());
    let mut throttle = Throttle::default();
    let mut app_recent: VecDeque<((Subsystem, Operation, Outcome), Instant)> = VecDeque::new();
    let mut backoff = None;
    #[cfg(feature = "arm-calibration")]
    let mut replay_backoff = None;
    #[cfg(feature = "arm-calibration")]
    let mut last_replay_sync = Instant::now();
    let mut last_app_sync = Instant::now();
    for q in rx {
        if q.normal {
            stats.normal.fetch_sub(1, Ordering::Relaxed);
        }
        let line = match q.item {
            Item::Wrist(e) => throttle.admit(e, q.at).then(|| record_line(e, q.abs)),
            Item::Application(a) => {
                let key = (a.subsystem, a.operation, a.outcome);
                app_recent
                    .retain(|(_, at)| q.at.saturating_duration_since(*at) < Duration::from_secs(1));
                if !matches!(
                    a.operation,
                    Operation::Startup | Operation::Shutdown | Operation::Panic
                ) && app_recent.iter().any(|(k, _)| *k == key)
                {
                    None
                } else {
                    if app_recent.len() == 64 {
                        app_recent.pop_front();
                    }
                    app_recent.push_back((key, q.at));
                    a.line(q.abs)
                }
            }
            #[cfg(feature = "arm-calibration")]
            Item::Replay(line) => {
                let now = Instant::now();
                if replay_backoff.is_some_and(|until| now < until) {
                    stats.dropped.fetch_add(1, Ordering::Relaxed);
                    continue;
                }
                let stamped = stamp(line, &session, q.abs, started, q.at, q.qpc_ns);
                if replay.persist(&stamped).is_err() {
                    stats.dropped.fetch_add(1, Ordering::Relaxed);
                    replay_backoff = Some(now + RETRY_IO);
                } else {
                    replay_backoff = None;
                    if now.duration_since(last_replay_sync) >= Duration::from_secs(2) {
                        if replay.file.as_ref().is_some_and(|f| f.sync_data().is_err()) {
                            stats.dropped.fetch_add(1, Ordering::Relaxed);
                        }
                        last_replay_sync = now;
                    }
                }
                continue;
            }
            Item::Report(include_motion, reply) => {
                let _ = reply.try_send(report::gather_report(&sink.dir,include_motion));
                continue;
            }
            Item::Flush(reply) => {
                let lost = stats.dropped.swap(0, Ordering::Relaxed);
                let mut ok = true;
                if lost != 0 && sink.persist(&stamp(dropped_line(lost), &session, utc(), started, q.at, q.qpc_ns)).is_err() {
                    stats.dropped.fetch_add(lost, Ordering::Relaxed);
                    ok = false;
                }
                if let Some(file) = &sink.file {
                    ok &= file.sync_data().is_ok();
                }
                #[cfg(feature = "arm-calibration")]
                if let Some(file) = &replay.file { ok &= file.sync_data().is_ok(); }
                let _ = reply.try_send(ok);
                continue;
            }
        };
        let Some(line) = line else {
            continue;
        };
        if backoff.is_some_and(|t| Instant::now() < t) {
            stats.dropped.fetch_add(1, Ordering::Relaxed);
            continue;
        }
        let dropped = stats.dropped.swap(0, Ordering::Relaxed);
        if dropped != 0 && sink.persist(&stamp(dropped_line(dropped), &session, utc(), started, q.at, q.qpc_ns)).is_err() {
            stats.dropped.fetch_add(dropped, Ordering::Relaxed);
        }
        if sink.persist(&stamp(line, &session, q.abs, started, q.at, q.qpc_ns)).is_err() {
            stats.dropped.fetch_add(1, Ordering::Relaxed);
            backoff = Some(Instant::now() + RETRY_IO);
        } else {
            backoff = None;
            if last_app_sync.elapsed() >= Duration::from_secs(2) {
                if sink.file.as_ref().is_some_and(|f| f.sync_data().is_err()) {
                    stats.dropped.fetch_add(1, Ordering::Relaxed);
                }
                last_app_sync = Instant::now();
            }
        }
    }
}

fn stamp(row: String, session: &str, utc_ms: Option<u64>, zero: Instant, at: Instant, qpc: Option<u64>) -> String {
    let tail = row.strip_prefix('{').unwrap_or_default().trim_end();
    let micros = at.saturating_duration_since(zero).as_micros();
    let qpc = qpc.map_or_else(|| "null".into(), |n| format!("\"{n}\""));
    format!("{{\"session\":\"{session}\",\"session_us\":{micros},\"qpc_ns\":{qpc},\"logged_utc_ms\":{},{tail}\n", json_number(utc_ms))
}

fn denied() -> io::Error {
    io::Error::new(
        ErrorKind::PermissionDenied,
        "diagnostics path is not a plain local path",
    )
}

fn ordinary(meta: &fs::Metadata) -> bool {
    if meta.is_symlink() {
        return false;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Reject reparse points, offline placeholders and files requiring recall.
        if meta.file_attributes() & (0x400 | 0x1000 | 0x0040_0000) != 0 {
            return false;
        }
    }
    true
}

#[cfg(windows)]
fn checked_folder(dir: &Path) -> io::Result<Vec<File>> {
    use std::{
        os::windows::{ffi::OsStrExt, fs::OpenOptionsExt},
        path::{Component, Prefix},
    };
    let disk = match dir.components().next() {
        Some(Component::Prefix(p)) => match p.kind() {
            Prefix::Disk(letter) => letter,
            _ => return Err(denied()),
        },
        _ => return Err(denied()),
    };
    #[cfg(all(not(test), not(feature = "study")))]
    let fixed = crate::win::is_local_profile_drive(disk);
    #[cfg(any(test, feature = "study"))]
    let fixed = {
        let _ = disk;
        false
    };
    if !fixed
        || !dir.is_absolute()
        || dir
            .as_os_str()
            .encode_wide()
            .skip(2)
            .any(|c| c == 58 || c == 0)
        || dir.components().any(|c| match c {
            Component::ParentDir | Component::CurDir => true,
            Component::Normal(s) => s.to_string_lossy().ends_with(['.', ' ']),
            _ => false,
        })
    {
        return Err(denied());
    }
    let mut guards = Vec::new();
    for p in dir.ancestors().collect::<Vec<_>>().into_iter().rev() {
        let meta = match fs::symlink_metadata(p) {
            Ok(m) => m,
            Err(e) if p == dir && e.kind() == ErrorKind::NotFound => {
                match fs::create_dir(dir) {
                    Ok(()) => (),
                    Err(e) if e.kind() == ErrorKind::AlreadyExists => (),
                    Err(e) => return Err(e),
                }
                fs::symlink_metadata(dir)?
            }
            Err(e) => return Err(e),
        };
        if !meta.is_dir() || !ordinary(&meta) {
            return Err(denied());
        }
        if p.parent().is_some() {
            let f = OpenOptions::new()
                .access_mode(0x80)
                .share_mode(3)
                .custom_flags(0x0200_0000 | 0x0020_0000 | 0x0010_0000)
                .open(p)?;
            let m = f.metadata()?;
            if !m.is_dir() || !ordinary(&m) {
                return Err(denied());
            }
            guards.push(f);
        }
    }
    // A second instance must not move any archives while another writer owns
    // them. This empty lock is removed by Windows when the handle closes.
    let lock = OpenOptions::new()
        .write(true)
        .create_new(true)
        .share_mode(0)
        .access_mode(0x4000_0000 | 0x0001_0000)
        .custom_flags(0x0400_0000 | 0x0020_0000)
        .open(dir.join("pulse.log.lock"))?;
    guards.push(lock);
    Ok(guards)
}

#[cfg(not(windows))]
fn checked_folder(_dir: &Path) -> io::Result<Vec<File>> {
    Err(denied())
}

struct Sink {
    dir: PathBuf,
    file: Option<File>,
    size: u64,
    limit: u64,
    names: [&'static str; 4],
}

impl Sink {
    fn new(dir: PathBuf, limit: u64) -> Self {
        Self {
            dir,
            file: None,
            size: 0,
            limit,
            names: FILES,
        }
    }

    fn has_plain(&self, path: &Path) -> io::Result<bool> {
        match fs::symlink_metadata(path) {
            Ok(m) if m.is_file() && ordinary(&m) && m.len() <= self.limit => Ok(true),
            Ok(_) => Err(denied()),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e),
        }
    }

    fn open_next(&mut self) -> io::Result<()> {
        self.file = None;
        let paths = self.names.map(|n| self.dir.join(n));
        let present: Vec<bool> = paths
            .iter()
            .map(|p| self.has_plain(p))
            .collect::<io::Result<_>>()?;
        if present[0] {
            if present[3] {
                fs::remove_file(&paths[3])?;
            }
            for i in (0..3).rev() {
                if present[i] {
                    fs::rename(&paths[i], &paths[i + 1])?;
                }
            }
        }
        // Never append to an existing path even if apparently plain: it can
        // be a hard link. We only write a new, exclusively created handle.
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options
                .share_mode(1)
                .custom_flags(0x0020_0000 | 0x0010_0000);
        }
        let file = options.open(&paths[0])?;
        let meta = file.metadata()?;
        if !meta.is_file() || !ordinary(&meta) || meta.len() != 0 {
            return Err(denied());
        }
        self.file = Some(file);
        self.size = 0;
        Ok(())
    }

    fn persist(&mut self, line: &str) -> io::Result<()> {
        let len = line.len() as u64;
        if len > self.limit {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "diagnostic record too large",
            ));
        }
        if self.file.is_none() || self.size + len > self.limit {
            self.open_next()?;
        }
        let file = self.file.as_mut().expect("opened above");
        if let Err(e) = file.write_all(line.as_bytes()) {
            // Recover a short write without gluing the next JSON record to
            // a partial line. If recovery fails, rotate before the next write.
            if file
                .set_len(self.size)
                .and_then(|_| file.seek(SeekFrom::Start(self.size)))
                .is_err()
            {
                self.file = None;
            }
            return Err(e);
        }
        self.size += len;
        Ok(())
    }
}

/// Exercise the production queue, limiter, serialization and disk sink only
/// inside this explicit ignored fixture. A real user profile fails the guard.
#[cfg(all(test, feature = "arm-calibration"))]
pub(crate) fn proof_file(events: &[Event]) -> PathBuf {
    let root = std::env::current_dir()
        .unwrap()
        .join("target")
        .join("arm-fixtures");
    assert_eq!(std::env::var_os("LOCALAPPDATA").unwrap(), root.as_os_str());
    let dir = root.join(format!("diagnostic-proof-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let (tx, rx) = mpsc::sync_channel(QUEUE);
    let stats = Stats::default();
    for &e in events {
        queue(&tx, &stats, Item::Wrist(e), e.priority());
    }
    drop(tx);
    run(rx, &stats, Sink::new(dir.clone(), MAX_FILE), vec![]);
    assert_eq!(stats.dropped.load(Ordering::Relaxed), 0);
    dir.join(FILE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

    fn event(kind: EventKind, reason: Reason) -> Event {
        Event {
            attempt: 1,
            kind,
            step: Some(2),
            phase: Phase::Hold,
            reason,
            elapsed: Duration::from_millis(724),
            metric: Some(Metric {
                kind: MetricKind::Degrees,
                value: 1.25,
                threshold: Some(1.5),
            }),
            quality: Quality::Waiting,
            window: Some(Window {
                ms: 511,
                pairs: 60,
                packet: None,
            }),
        }
    }

    fn scratch() -> std::path::PathBuf {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        std::env::temp_dir().join(format!(
            "nyades-arm-log-test-{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed),
        ))
    }

    #[test]
    fn only_structured_reason_and_metrics_emitted() {
        let issue = event(EventKind::Reason, Reason::from_code("H7"));
        let row = record_line(issue, Some(1_800_000_000_123));
        assert!(row.contains("\"reason\":\"H7\""));
        assert!(row.contains("\"elapsed_ms\":724"));
        assert!(row.contains("\"utc_unix_ms\":1800000000123"));
        assert!(row.contains("\"value\":1.250000,\"threshold\":1.500000"));
        assert!(row.contains("\"window_ms\":511,\"pairs\":60"));
        for private in [
            "AA:BB:CC:DD:EE:FF",
            "wrist=left",
            "not-a-token",
            "H7\nprivate",
        ] {
            let strange = event(EventKind::Reason, Reason::from_code(private));
            let row = record_line(strange, None);
            assert!(row.contains("\"reason\":null"));
            assert!(!row.contains(private));
            assert_eq!(row.lines().count(), 1);
        }
        let mut malformed = issue;
        malformed.step = Some(99);
        malformed.metric.as_mut().unwrap().value = f64::NAN;
        let row = record_line(malformed, None);
        assert!(row.contains("\"step\":null"));
        assert!(row.contains("\"metric\":null"));
        assert!(!row.contains("NaN"));
    }

    #[test]
    fn rotates_and_bounds_both_files() {
        let dir = scratch();
        fs::create_dir(&dir).unwrap();
        let limit = 1024;
        {
            let mut out = Sink::new(dir.clone(), limit);
            for _ in 0..128 {
                out.persist(&record_line(
                    event(EventKind::Reason, Reason::from_code("R7")),
                    Some(123),
                ))
                .unwrap();
            }
        }
        for name in [FILE, PREVIOUS] {
            let path = dir.join(name);
            assert!(fs::metadata(&path).unwrap().len() <= limit);
            let text = fs::read_to_string(path).unwrap();
            assert!(text.contains("\"reason\":\"R7\""));
            assert!(text.ends_with('\n'));
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn provisional_checks_cannot_suppress_paired_window_metrics() {
        let t = Instant::now();
    let mut throttle = Throttle::default();
        for code in ["V8", "V9", "V10"] {
            for kind in [
                EventKind::RotationWindow,
                EventKind::RestWindow,
                EventKind::PairedWindows,
            ] {
                let e = event(kind, Reason::from_code(code));
                assert!(throttle.admit(e, t));
                assert!(!throttle.admit(e, t));
            }
        }
    }

    #[test]
    fn repeated_transition_is_throttled_but_stop_is_not() {
        let t = Instant::now();
    let mut throttle = Throttle::default();
        let e = event(EventKind::Reason, Reason::from_code("R7"));
        assert!(throttle.admit(e, t));
        assert!(throttle.admit(event(EventKind::Reason, Reason::from_code("R4")), t));
        assert!(!throttle.admit(e, t + Duration::from_millis(150)));
        assert!(throttle.admit(e, t + Duration::from_secs(3)));
        let e = event(EventKind::Stop, Reason::from_code("S02"));
        assert!(throttle.admit(e, t));
        assert!(throttle.admit(e, t));
    }

    #[test]
    fn queue_full_does_not_wait_for_disk() {
        use std::sync::atomic::Ordering;
        let (sender, _reader) = std::sync::mpsc::sync_channel(1);
        let stats = Stats::default();
        let e = event(EventKind::Start, Reason::from_code(""));
        queue(&sender, &stats, Item::Wrist(e), e.priority());
        queue(&sender, &stats, Item::Wrist(e), e.priority());
        assert_eq!(stats.dropped.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn new_writer_preserves_the_three_previous_logs() {
        let dir = scratch();
        fs::create_dir(&dir).unwrap();
        for n in 0..5 {
            let mut out = Sink::new(dir.clone(), 1024);
            let line = record_line(event(EventKind::Start, Reason::NONE), Some(n));
            out.persist(&line).unwrap();
        }
        for (i, name) in FILES.into_iter().enumerate() {
            let s = fs::read_to_string(dir.join(name)).unwrap();
            assert!(s.contains(&format!("\"utc_unix_ms\":{},", 4 - i)));
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn app_event_contains_only_the_closed_names_and_level() {
        let ev = Application {
            subsystem: Subsystem::Bluetooth,
            operation: Operation::OpenChannel,
            outcome: Outcome::Failed,
            elapsed_ms: 10,
            level: Outcome::Failed.level(),
        };
        let row = ev.line(Some(1234)).unwrap();
        assert!(row.contains("\"subsystem\":\"Bluetooth\",\"operation\":\"OpenChannel\",\"outcome\":\"Failed\",\"level\":\"ERROR\""));
        assert!(!row.contains("address"));
    }

    #[test]
    fn synthetic_capture_is_explicit_and_thread_local() {
        let e = event(EventKind::Start, Reason::NONE);
        emit(e);
        let got = testing(|| {
            emit(e);
            std::thread::spawn(move || emit(e)).join().unwrap();
        });
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].kind, EventKind::Start);
        assert!(testing(|| {}).is_empty());
    }
}

#[cfg(test)]
mod forensics_tests;
