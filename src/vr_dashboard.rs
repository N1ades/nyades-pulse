//! Same-process supervisor; OpenVR lives only in the explicitly spawned child.
use std::{
    io::Write,
    os::windows::process::CommandExt,
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

#[path = "dashboard_supervisor.rs"]
mod supervisor;
use supervisor::{ChildControl, Intent, Phase, Supervisor};

const BYTES: usize = 480;
type Packet = [u8; BYTES];
const ZERO: Packet = [0; BYTES];
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const CHILD: &str = "--pulse-dashboard-child";
#[cfg(not(test))]
const PROOF: &str = "--pulse-dashboard-proof";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Status {
    Unavailable,
    Off,
    Starting,
    Enabled,
    Closing,
    Ended,
}
impl Status {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Unavailable => "Unavailable in this build",
            Self::Off => "Off",
            Self::Starting => "Starting panel worker",
            Self::Enabled => "Open SteamVR dashboard → Nyades",
            Self::Closing => "Closing panel",
            Self::Ended => "Panel stopped. Select to retry.",
        }
    }
}

struct Latest {
    stamp: u64,
    intent: u64,
    value: Packet,
}
impl Default for Latest {
    fn default() -> Self {
        Self {
            stamp: 0,
            intent: 0,
            value: ZERO,
        }
    }
}
#[derive(Default)]
struct Shared {
    intent: AtomicU64, // upper bits: generation; low bit: explicit request
    status: AtomicU64, // intent generation + current phase
    latest: Mutex<Latest>,
    quitting: AtomicBool,
}
struct Service {
    shared: Arc<Shared>,
    actor: thread::JoinHandle<()>,
}
static SERVICE: OnceLock<Mutex<Option<Service>>> = OnceLock::new();
fn service() -> &'static Mutex<Option<Service>> {
    SERVICE.get_or_init(|| Mutex::new(None))
}
fn read_intent(x: u64) -> Intent {
    Intent {
        serial: x >> 1,
        enabled: x & 1 != 0,
    }
}
fn encode_status(i: u64, s: Phase) -> u64 {
    let code = match s {
        Phase::Off => 0,
        Phase::Enabled => 1,
        Phase::Closing => 2,
        Phase::Ended => 3,
    };
    ((i >> 1) << 2) | code
}
fn status_of(shared: &Shared) -> Status {
    let i = shared.intent.load(Ordering::Acquire);
    let s = shared.status.load(Ordering::Acquire);
    if s >> 2 != i >> 1 {
        return if i & 1 == 1 {
            Status::Starting
        } else {
            Status::Closing
        };
    }
    match s & 3 {
        1 => Status::Enabled,
        2 => Status::Closing,
        3 => Status::Ended,
        _ => Status::Off,
    }
}
#[cfg(test)]
thread_local! { static TEST_STATUS:std::cell::Cell<Option<Status>> = const { std::cell::Cell::new(None) }; }
#[cfg(test)]
pub(crate) fn with_status<T>(status: Status, f: impl FnOnce() -> T) -> T {
    struct Reset(Option<Status>);
    impl Drop for Reset {
        fn drop(&mut self) {
            TEST_STATUS.set(self.0);
        }
    }
    let _reset = Reset(TEST_STATUS.replace(Some(status)));
    f()
}
pub(crate) fn status() -> Status {
    #[cfg(test)]
    if let Some(status) = TEST_STATUS.get() {
        return status;
    }
    if !cfg!(any(dashboard_native, test)) {
        return Status::Unavailable;
    }
    SERVICE
        .get()
        .and_then(|s| s.try_lock().ok())
        .and_then(|s| s.as_ref().map(|instance| status_of(&instance.shared)))
        .unwrap_or(Status::Off)
}
pub(crate) fn request(enabled: bool) -> Result<(), &'static str> {
    if !cfg!(all(dashboard_native, not(test))) {
        return Err("The SteamVR dashboard worker is not linked in this build.");
    }
    let mut slot = service()
        .lock()
        .map_err(|_| "The dashboard did not start.")?;
    if slot.is_none() {
        if !enabled {
            return Ok(());
        }
        let shared = Arc::new(Shared::default());
        let observer = Arc::clone(&shared);
        let actor = thread::Builder::new()
            .name("pulse-dashboard".into())
            .spawn(move || supervise(observer))
            .map_err(|_| "The dashboard did not start.")?;
        *slot = Some(Service { shared, actor });
    }
    let Some(s) = slot.as_ref() else {
        return Err("The dashboard did not start.");
    };
    if s.shared.quitting.load(Ordering::Acquire) {
        return Err("Pulse is exiting.");
    }
    let phase = status_of(&s.shared);
    match (enabled, phase) {
        (true, Status::Enabled | Status::Starting | Status::Closing)
        | (false, Status::Off | Status::Closing) => return Ok(()),
        _ => {}
    }
    set_intent(&s.shared, enabled);
    s.actor.thread().unpark();
    Ok(())
}
fn set_intent(shared: &Shared, desired: bool) {
    let past = shared.intent.load(Ordering::Relaxed);
    shared.intent.store(
        (past & !1).wrapping_add(2) | u64::from(desired),
        Ordering::Release,
    );
}
pub(crate) fn shutdown() {
    // Drop the control lock before waiting. Window focus/Quit cannot block a
    // worker readiness notification, nor can a new Start race after shutdown.
    if let Some(slot) = SERVICE.get()
        && let Ok(lock) = slot.lock()
        && let Some(s) = lock.as_ref()
    {
        s.shared.quitting.store(true, Ordering::Release);
        set_intent(&s.shared, false);
        s.actor.thread().unpark();
        drop(lock);
        let until = Instant::now() + Duration::from_millis(1700);
        while Instant::now() < until {
            let finished = slot
                .try_lock()
                .ok()
                .is_some_and(|s| s.as_ref().is_none_or(|s| s.actor.is_finished()));
            if finished {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
    }
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetTickCount64() -> u64;
}

#[cfg_attr(test, allow(dead_code))]
pub(crate) fn offer(diagnostic: Option<crate::elbow::temporal::Diagnostic>) {
    let Some(lock) = SERVICE.get().and_then(|s| s.try_lock().ok()) else {
        return;
    };
    let Some(s) = lock.as_ref() else {
        return;
    };
    let i = s.shared.intent.load(Ordering::Acquire);
    if i & 1 == 0 || !matches!(status_of(&s.shared), Status::Starting | Status::Enabled) {
        return;
    }
    let Some(mut latest) = s.shared.latest.try_lock().ok() else {
        return;
    };
    let packet = diagnostic.map_or(ZERO, |x| {
        x.fixture_bytes(Instant::now(), unsafe { GetTickCount64() })
    });
    if latest.intent == i && latest.value == packet {
        return;
    }
    latest.stamp = latest.stamp.wrapping_add(1);
    latest.intent = i;
    latest.value = packet;
}
fn supervise(shared: Arc<Shared>) {
    let mut life = Supervisor::<NativeChild>::default();
    let mut quitting = None;
    loop {
        let now = Instant::now();
        if shared.quitting.load(Ordering::Acquire) {
            quitting.get_or_insert(now);
        }
        let raw = shared.intent.load(Ordering::Acquire);
        let mut i = read_intent(raw);
        if quitting.is_some() {
            i.enabled = false;
        }
        let phase = life.tick(now, i, || NativeChild::start(&shared, raw));
        shared
            .status
            .store(encode_status(raw, phase), Ordering::Release);
        if quitting.is_some_and(|since| {
            phase == Phase::Off
                || now.saturating_duration_since(since) >= Duration::from_millis(1600)
        }) {
            return;
        }
        thread::park_timeout(Duration::from_millis(35));
    }
}

struct NativeChild {
    child: Child,
    close: Arc<AtomicBool>,
    writer: thread::Thread,
}
impl NativeChild {
    fn start(shared: &Arc<Shared>, intent: u64) -> Option<Self> {
        let mut child = spawn("live").ok()?;
        let Some(mut input) = child.stdin.take() else {
            let _ = child.kill();
            return None;
        };
        let close = Arc::new(AtomicBool::new(false));
        let halt = Arc::clone(&close);
        let pending = Arc::clone(shared);
        let writer = thread::Builder::new()
            .name("pulse-panel-input".into())
            .spawn(move || {
                let mut last = None;
                loop {
                    if halt.load(Ordering::Acquire)
                        || pending.quitting.load(Ordering::Acquire)
                        || pending.intent.load(Ordering::Acquire) != intent
                    {
                        break;
                    }
                    let packet = pending.latest.lock().ok().and_then(|x| {
                        (x.intent == intent && last != Some(x.stamp)).then_some((x.stamp, x.value))
                    });
                    if let Some((stamp, p)) = packet {
                        if input.write_all(&p).is_err() {
                            break;
                        }
                        last = Some(stamp);
                    }
                    thread::park_timeout(Duration::from_millis(30));
                }
            });
        let Ok(writer) = writer else {
            let _ = child.kill();
            return None;
        };
        Some(Self {
            child,
            close,
            writer: writer.thread().clone(),
        })
    }
}
impl ChildControl for NativeChild {
    fn exited(&mut self) -> bool {
        self.child.try_wait().is_ok_and(|s| s.is_some())
    }
    fn close_pipe(&mut self) {
        self.close.store(true, Ordering::Release);
        self.writer.unpark();
    }
    fn kill_owned(&mut self) {
        // Only this private Child handle. Never enumerates or kills SteamVR.
        let _ = self.child.kill();
    }
}
impl Drop for NativeChild {
    fn drop(&mut self) {
        self.close_pipe();
    }
}

fn spawn(mode: &str) -> std::io::Result<Child> {
    spawn_as(std::process::id(), mode)
}
fn spawn_as(parent: u32, mode: &str) -> std::io::Result<Child> {
    Command::new(std::env::current_exe()?)
        .arg(CHILD)
        .arg(parent.to_string())
        .arg(mode)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
}

/// Checked before normal config/logging/tray/watch work. Any malformed child
/// flag exits without falling through to ordinary Pulse startup.
#[cfg(not(test))]
pub(crate) fn early_entry() -> Option<i32> {
    let mut args = std::env::args_os().skip(1);
    let first = args.next()?;
    if first == CHILD {
        let id = args
            .next()
            .and_then(|a| a.to_str()?.parse::<u32>().ok())
            .filter(|id| *id != 0 && *id != std::process::id());
        let mode = args.next();
        if let (Some(parent), Some(mode), None) = (id, mode, args.next()) {
            match mode.to_str() {
                Some("live") => Some(child_entry(1, parent)),
                Some("absent-proof") => Some(child_entry(2, parent)),
                Some("render-proof") => Some(child_entry(3, parent)),
                _ => Some(64),
            }
        } else {
            Some(64)
        }
    } else if first == "--elbow-dashboard-wait" {
        Some(if args.next().is_none() {
            wait_host()
        } else {
            64
        })
    } else if first == "--elbow-dashboard-stop" {
        Some(if args.next().is_none() {
            native_call(5, 0, 0)
        } else {
            64
        })
    } else if first == PROOF {
        Some(if args.next().is_none() { proof() } else { 64 })
    } else {
        None
    }
}
#[cfg(not(test))]
fn child_entry(action: u32, parent: u32) -> i32 {
    use std::os::windows::io::AsRawHandle;
    let input = std::io::stdin().as_raw_handle() as usize;
    if input == 0 || input == usize::MAX {
        return 64;
    }
    native_call(action, parent, input)
}
#[cfg(all(dashboard_native, not(test)))]
fn native_call(action: u32, parent: u32, input: usize) -> i32 {
    unsafe extern "C" {
        fn PulseDashboardMain(action: u32, parent_pid: u32, inherited_input: usize) -> i32;
    }
    // Managed actions check parent image/user/session plus stdin. Only action
    // 1 may bind a real runtime; action 5 touches the versioned panel event.
    unsafe { PulseDashboardMain(action, parent, input) }
}
#[cfg(all(not(dashboard_native), not(test)))]
fn native_call(_: u32, _: u32, _: usize) -> i32 {
    78
}

#[cfg(not(test))]
fn proof() -> i32 {
    if !cfg!(dashboard_native) {
        return 78;
    }
    let mut child = match spawn("absent-proof") {
        Ok(x) => x,
        Err(_) => return 79,
    };
    // This same-image worker must wait with no provider loaded. Include a
    // partial packet then EOF to exercise a mid-record shutdown.
    let Some(mut input) = child.stdin.take() else {
        let _ = child.kill();
        return 80;
    };
    if input.write_all(&[0; 85]).is_err() {
        let _ = child.kill();
        return 81;
    }
    thread::sleep(Duration::from_millis(220));
    if !child.try_wait().is_ok_and(|s| s.is_none()) {
        return 82;
    }
    let Ok(mut duplicate) = spawn("absent-proof") else {
        let _ = child.kill();
        return 87;
    };
    if child_result(&mut duplicate) != Some(27) {
        let _ = child.kill();
        return 88;
    }
    let Ok(mut bad_parent) = spawn_as(1, "absent-proof") else {
        let _ = child.kill();
        return 89;
    };
    if child_result(&mut bad_parent) != Some(29) {
        let _ = child.kill();
        return 90;
    }
    drop(input);
    if child_result(&mut child) != Some(0) {
        return 83;
    }
    let Ok(mut render) = spawn("render-proof") else {
        return 84;
    };
    if child_result(&mut render) != Some(0) {
        return 85;
    }
    0
}
#[cfg(not(test))]
fn child_result(c: &mut Child) -> Option<i32> {
    let t = Instant::now() + Duration::from_secs(4);
    while Instant::now() < t {
        match c.try_wait() {
            Ok(Some(s)) => return s.code(),
            Ok(None) => thread::sleep(Duration::from_millis(15)),
            Err(_) => break,
        }
    }
    let _ = c.kill();
    None
}

#[cfg(dashboard_native)]
pub(crate) fn teaching_image(side: u32, view: u32,tick:u32) -> Option<Vec<u8>> {
    unsafe extern "C" {
        fn PulseArmatureExample(pixels: *mut u8, count: u32, side: u32, view: u32,tick:u32) -> i32;
    }
    const N: usize = 1700 * 446 * 4;
    let mut image = vec![0_u8; N];
    // SAFETY: exactly N mutable BGRA bytes; the linked renderer checks the
    // length, copies synchronously and never retains the pointer or opens VR.
    let ok = unsafe { PulseArmatureExample(image.as_mut_ptr(), N as u32, side, view,tick) };
    (ok == 1).then_some(image)
}
#[cfg(not(dashboard_native))]
pub(crate) fn teaching_image(_: u32, _: u32,_:u32) -> Option<Vec<u8>> {
    None
}

#[cfg(dashboard_native)]
mod abi {
    use std::time::{Duration, Instant};
    #[repr(C)]
    pub(crate) struct Optical {
        epoch: u64,
        side: u32,
        age: u32,
        head: [f32; 3],
        hand: [f32; 3],
        right: [f32; 3],
        up: [f32; 3],
        forward: [f32; 3],
    }
    #[derive(Default)]
    #[repr(C)]
    pub(crate) struct Baseline {
        ok: u32,
        shoulder: [f32; 3],
        elbow: [f32; 3],
    }
    #[repr(C)]
    pub(crate) struct FrameBytes {
        bytes: [u8; super::BYTES],
    }
    const _: () = {
        assert!(std::mem::size_of::<Optical>() == 80);
        assert!(std::mem::offset_of!(Optical, head) == 16);
        assert!(std::mem::size_of::<Baseline>() == 28);
        assert!(std::mem::size_of::<FrameBytes>() == 480);
    };
    #[repr(C)]
    struct SkeletalPreview {
        optical: Optical,
        observed_ms:u64, accepted_ms:u64, epoch:u64, origin:u64,
        selected:u32,index:u32,side:u32,level:u32,
        position:[f32;3],
    }
    const _: () = {
        assert!(std::mem::size_of::<SkeletalPreview>()==144);
        assert!(std::mem::offset_of!(SkeletalPreview,selected)==112);
        assert!(std::mem::offset_of!(SkeletalPreview,position)==128);
    };
    // This is a synchronous, in-process stack argument. An untrusted V1
    // packet cannot upgrade a raw hand to a wrist by setting a flag.
    #[unsafe(no_mangle)]
    extern "C" fn nyades_skeletal_preview(value:SkeletalPreview)->Baseline{
        use crate::elbow::endpoint::{WristEvidence,wrist_preview};
        let raw=value.optical;
        // SAFETY: kernel32's monotonic clock takes no arguments and retains
        // no state from us. Same clock as the native observation and receipt.
        let tick=unsafe{super::GetTickCount64()};
        if raw.side>1 || raw.epoch==0 || raw.age>80 || value.selected!=value.index ||
           value.observed_ms==0 || tick<value.accepted_ms ||
           value.accepted_ms.checked_sub(value.observed_ms)!=Some(u64::from(raw.age)){
            return Baseline::default();
        }
        let age=tick-value.observed_ms;
        if age>80{return Baseline::default();}
        let now=Instant::now();
        let Some(at)=now.checked_sub(Duration::from_millis(age)) else{return Baseline::default()};
        let pose=crate::vr_source::Pose{at,epoch:raw.epoch,
            head:raw.head.map(f64::from), hand:raw.hand.map(f64::from), right:raw.right.map(f64::from),
            forward:raw.forward.map(f64::from), up:raw.up.map(f64::from)};
        let evidence=WristEvidence{epoch:value.epoch,origin:value.origin,index:value.index,side:value.side,
            level:value.level,age_ms:age as u32,position:value.position.map(f64::from)};
        let Some((shoulder,elbow))=wrist_preview(now,pose,raw.side==0,evidence) else {
            return Baseline::default();
        };
        Baseline{ok:1,shoulder:shoulder.map(|v|v as f32),elbow:elbow.map(|v|v as f32)}
    }
    #[unsafe(no_mangle)]
    extern "C" fn nyades_baseline(src: Optical) -> Baseline {
        if src.side > 1 || src.age > 80 || src.epoch == 0 {
            return Baseline::default();
        }
        let now = Instant::now();
        let Some(at) = now.checked_sub(Duration::from_millis(u64::from(src.age))) else {
            return Baseline::default();
        };
        let p = crate::vr_source::Pose {
            at,
            epoch: src.epoch,
            head: src.head.map(f64::from),
            hand: src.hand.map(f64::from),
            right: src.right.map(f64::from),
            up: src.up.map(f64::from),
            forward: src.forward.map(f64::from),
        };
        let Some(frame) = crate::elbow::Estimator::default().render(now, p, src.side == 0) else {
            return Baseline::default();
        };
        Baseline {
            ok: 1,
            shoulder: frame.shoulder.map(|v| v as f32),
            elbow: frame.estimate.map(|v| v as f32),
        }
    }
    #[unsafe(no_mangle)]
    extern "C" fn nyades_replay(side: u32, index: u32) -> FrameBytes {
        const LEFT: &[u8; 31200] = include_bytes!(concat!(env!("OUT_DIR"), "/dashboard-left.bin"));
        const RIGHT: &[u8; 31200] =
            include_bytes!(concat!(env!("OUT_DIR"), "/dashboard-right.bin"));
        let mut result = FrameBytes { bytes: super::ZERO };
        let src = match side {
            0 => LEFT,
            1 => RIGHT,
            _ => return result,
        };
        let offset = index as usize * super::BYTES;
        if let Some(frame) = src.get(offset..offset + super::BYTES) {
            result.bytes.copy_from_slice(frame);
        }
        result
    }
}
#[cfg(not(test))]
fn wait_host() -> i32 {
    if !cfg!(dashboard_native) {
        return 78;
    }
    let Ok(mut c) = spawn("live") else {
        return 79;
    };
    // This no-app parent keeps stdin open solely as an ownership lease.
    // The verified native overlay has its own new-build stop event/key.
    let Some(_lease) = c.stdin.take() else {
        let _ = c.kill();
        return 80;
    };
    c.wait().ok().and_then(|s| s.code()).unwrap_or(86)
}
