//! Read-only, manually armed OpenVR pose source with a one-snapshot mailbox.
#[path = "vr_space.rs"]
mod vr_space;
#[cfg(feature="forearm-bootstrap")]
#[path="forearm_bootstrap.rs"]
mod forearm_bootstrap;
#[allow(unused_imports)] // The pose publisher may read metadata, not build it.
pub(crate) use vr_space::{Binding, RawSpace};
use std::{
    fmt,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

const MAX_AGE: Duration = Duration::from_millis(150);

#[derive(Clone, Copy)]
pub(crate) struct Pose {
    pub at: Instant,
    pub head: [f64; 3],
    /// Raw controller origin only (V1 bytes 36..48). Not grip, aim or a wrist.
    pub hand: [f64; 3],
    pub right: [f64; 3],
    /// Local controller +Y in standing space; for display, not elbow inference.
    pub up: [f64; 3],
    pub forward: [f64; 3],
    pub epoch: u64,
}

impl fmt::Debug for Pose {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("Pose(<redacted>)")
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Fault {
    Off,
    Missing,
    Starting,
    Head,
    Hand,
    Stale,
    Changed,
    Failed,
}

impl Fault {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Off => "SteamVR input off",
            Self::Missing => "Open SteamVR yourself to continue",
            Self::Starting => "Waiting for SteamVR tracking",
            Self::Head => "Headset pose unavailable",
            Self::Hand => "Selected controller pose unavailable",
            Self::Stale => "No fresh SteamVR pose",
            Self::Changed => "SteamVR or tracking origin changed. Start again.",
            Self::Failed => "SteamVR input unavailable",
        }
    }
}

#[derive(Clone, Copy)]
struct Sample {
    standing: Pose,
    raw: Option<RawSpace>,
}

impl From<Pose> for Sample {
    fn from(standing: Pose) -> Self { Self { standing, raw: None } }
}

impl fmt::Debug for Sample {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("SteamVR optical sample (<redacted>)")
    }
}

struct Shared {
    stopped: AtomicBool,
    latest: Mutex<Result<Sample, Fault>>,
}

impl Shared {
    fn new(initial: Fault) -> Arc<Self> {
        Arc::new(Self {
            stopped: AtomicBool::new(false),
            latest: Mutex::new(Err(initial)),
        })
    }

    fn set(&self, value: Result<Pose, Fault>) {
        self.set_sample(value.map(Sample::from));
    }

    fn set_sample(&self, value: Result<Sample, Fault>) {
        if let Ok(mut snapshot) = self.latest.lock() {
            if !self.done() {
                *snapshot = value;
            }
        }
    }

    fn done(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }
}

pub(crate) struct Client {
    shared: Arc<Shared>,
    worker: Option<thread::Thread>,
}

impl fmt::Debug for Client {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("SteamVR pose client (<redacted>)")
    }
}

impl Client {
    /// Called only by the explicit Start action. No Win32/OpenVR in test or study.
    pub(crate) fn start(left: bool) -> Self {
        let shared = Shared::new(Fault::Off);
        #[allow(unused_mut)]
        let mut client = Self {
            shared,
            worker: None,
        };
        #[cfg(all(windows, target_arch = "x86_64", not(any(test, feature = "study"))))]
        if !crate::config::AUDIT.load(Ordering::Acquire) {
            client.shared.set(Err(Fault::Starting));
            let shared = Arc::clone(&client.shared);
            match thread::Builder::new()
                .name("steamvr-pose-source".to_owned())
                .spawn(move || {
                    native::drive(
                        &shared,
                        win::Runtime,
                        left,
                        thread::park_timeout,
                        &native::BUSY,
                    )
                }) {
                Ok(task) => client.worker = Some(task.thread().clone()),
                Err(_) => client.shared.set(Err(Fault::Failed)),
            }
        }
        let _ = left;
        client
    }

    pub(crate) fn latest(&self, now: Instant) -> Result<Pose, Fault> {
        self.latest_sample(now, MAX_AGE).map(|s| s.standing)
    }

    /// The standing read and its raw-space witness are one mailbox entry:
    /// loss, reset, change or Stop withdraws both at once.
    #[cfg(any(test, feature = "elbow-pose-transport"))]
    #[allow(dead_code)] // Not yet called by an enrolled estimator.
    pub(crate) fn latest_with_space(&self, now: Instant) -> Result<(Pose, RawSpace), Fault> {
        let s = self.latest_sample(now, Duration::from_nanos(vr_space::MAX_AGE_NS - 1))?;
        let witness = s.raw.filter(|w| w.binding().optical_epoch == s.standing.epoch)
            .ok_or(Fault::Stale)?;
        Ok((s.standing, witness))
    }

    fn latest_sample(&self, now: Instant, max_age: Duration) -> Result<Sample, Fault> {
        if self.shared.done() {
            return Err(Fault::Off);
        }
        let value = *self.shared.latest.lock().map_err(|_| Fault::Failed)?;
        if self.shared.done() {
            return Err(Fault::Off);
        }
        let sample = value?;
        // A sample may be replaced as the UI waits on the one-entry mailbox.
        // Re-read host time under the production clock; tests use injected time.
        #[cfg(not(test))]
        let now = now.max(Instant::now());
        if now
            .checked_duration_since(sample.standing.at)
            .is_none_or(|age| age > max_age)
        {
            return Err(Fault::Stale);
        }
        Ok(sample)
    }

    /// Synchronously retires the mailbox without waiting on the native runtime.
    pub(crate) fn stop(&mut self) {
        self.shared.stopped.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            worker.unpark();
        }
    }

    #[cfg(test)]
    pub(crate) fn simulated() -> (Self, SimFeed) {
        let shared = Shared::new(Fault::Starting);
        (
            Self {
                shared: Arc::clone(&shared),
                worker: None,
            },
            SimFeed(shared),
        )
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
pub(crate) struct SimFeed(Arc<Shared>);

#[cfg(test)]
impl SimFeed {
    pub(crate) fn push(&self, value: Result<Pose, Fault>) {
        self.0.set(value);
    }
}

#[cfg(any(test, all(windows, target_arch = "x86_64", not(feature = "study"))))]
mod native {
    use super::*;
    use std::{mem::size_of, sync::atomic::AtomicU64};

    const DEVICE_COUNT: usize = 64;
    const HMD: u32 = 0;
    const HMD_CLASS: i32 = 1;
    const CONTROLLER_CLASS: i32 = 2;
    const RUNNING_OK: i32 = 200;
    const STANDING: i32 = 1;
    const RAW_UNCALIBRATED: i32 = 2;
    const CURRENT_UNIVERSE: i32 = 2004;
    const PROPERTY_SUCCESS: i32 = 0;
    const LEFT: i32 = 1;
    const RIGHT: i32 = 2;
    const EVENT_BUDGET: usize = 32;
    const POLL: Duration = Duration::from_millis(16);
    const WAIT: Duration = Duration::from_millis(250);
    const START_GRACE: Duration = Duration::from_secs(8);
    static NEXT_EPOCH: AtomicU64 = AtomicU64::new(1);
    static NEXT_RAW_EPOCH: AtomicU64 = AtomicU64::new(1);

    // Valve OpenVR 2.18.4 openvr_capi.h, x64, IVRSystem_026.
    // These are C FnTable offsets, not C++ vtable offsets. Foreign booleans
    // are u8 so a damaged result cannot introduce an invalid Rust bool.
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    pub(super) struct TrackingPose {
        pub(super) matrix: [[f32; 4]; 3],
        pub(super) velocity: [f32; 3],
        pub(super) omega: [f32; 3],
        pub(super) result: i32,
        pub(super) valid: u8,
        pub(super) connected: u8,
    }

    #[repr(C)]
    #[derive(Default)]
    pub(super) struct VrEvent {
        pub(super) kind: u32,
        pub(super) device: u32,
        pub(super) age: f32,
        pub(super) data: [u64; 6],
    }

    // 48-byte by-value aggregate, MSVC x64 sret convention via extern system.
    #[repr(C)]
    pub(super) struct HmdMatrix34 {
        pub(super) m: vr_space::Matrix,
    }

    #[cfg(any(feature="private-optical-acceptance",feature="steamvr-forearm"))]
    type StringProperty = unsafe extern "system" fn(u32, i32, *mut u8, u32, *mut i32) -> u32;
    type RawToStanding = unsafe extern "system" fn() -> HmdMatrix34;
    type Uint64Property = unsafe extern "system" fn(u32, i32, *mut i32) -> u64;
    type Poses = unsafe extern "system" fn(i32, f32, *mut TrackingPose, u32);
    type Hint = unsafe extern "system" fn(i32) -> u32;
    type Role = unsafe extern "system" fn(u32) -> i32;
    type Class = unsafe extern "system" fn(u32) -> i32;
    type Connected = unsafe extern "system" fn(u32) -> u8;
    type Poll = unsafe extern "system" fn(*mut VrEvent, u32) -> u8;

    #[repr(C)]
    pub(super) struct FunctionTable {
        pub(super) _before_poses: [usize; 12],
        pub(super) poses: Option<Poses>,
        pub(super) _seated_to_standing: usize,
        pub(super) raw_to_standing: Option<RawToStanding>,
        pub(super) _before_hint: [usize; 3],
        pub(super) hint: Option<Hint>,
        pub(super) role: Option<Role>,
        pub(super) class: Option<Class>,
        pub(super) connected: Option<Connected>,
        pub(super) _before_uint64_property: [usize; 3],
        pub(super) uint64_property: Option<Uint64Property>,
        pub(super) _before_poll: [usize; 4],
        pub(super) poll: Option<Poll>,
    }

    // Only these read-only methods escape the validated prefix. The DLL
    // owner must outlive Tables and its calls must stay on the owner thread.
    #[derive(Clone, Copy)]
    pub(super) struct Tables {
        poses: Poses,
        hint: Hint,
        role: Role,
        class: Class,
        connected: Connected,
        poll: Poll,
        raw_to_standing: Option<RawToStanding>,
        uint64_property: Option<Uint64Property>,
        #[cfg(any(feature="private-optical-acceptance",feature="steamvr-forearm"))]
        string_property: Option<StringProperty>,
    }

    impl Tables {
        pub(super) fn from_prefix(p: &FunctionTable) -> Result<Self, Fault> {
            Ok(Self {
                poses: p.poses.ok_or(Fault::Failed)?,
                hint: p.hint.ok_or(Fault::Failed)?,
                role: p.role.ok_or(Fault::Failed)?,
                class: p.class.ok_or(Fault::Failed)?,
                connected: p.connected.ok_or(Fault::Failed)?,
                poll: p.poll.ok_or(Fault::Failed)?,
                raw_to_standing: p.raw_to_standing,
                uint64_property: p.uint64_property,
                #[cfg(any(feature="private-optical-acceptance",feature="steamvr-forearm"))]
                string_property: (p._before_poll[2] != 0).then(|| {
                    // SAFETY: pinned IVRSystem_026 v2.18.4 C slot 28; the existing
                    // read-only ABI table has passed its checked version/owner.
                    unsafe { std::mem::transmute::<usize,StringProperty>(p._before_poll[2]) }
                }),
            })
        }

        #[cfg(any(feature="private-optical-acceptance",feature="steamvr-forearm"))]
        fn string(self, index:u32, prop:i32) -> Option<String> {
            let f=self.string_property?;
            let mut out=[0u8;256]; let mut error=-1;
            // SAFETY: named nonmutating property and fixed writable buffer.
            let n=unsafe {f(index,prop,out.as_mut_ptr(),out.len() as u32,&mut error)};
            if error!=PROPERTY_SUCCESS {return None;}
            let b=out.get(..n as usize)?.strip_suffix(&[0])?;
            if b.is_empty() || b.iter().any(|c| !c.is_ascii_graphic()) {return None;}
            std::str::from_utf8(b).ok().map(str::to_owned)
        }

        #[cfg(feature="private-optical-acceptance")]
        fn optical_identity(self, index:u32) -> Option<crate::optical_acceptance::Identity> {
            use crate::optical_acceptance::{Identity,CONTROLLER,TRACKER};
            // SAFETY: never passes index beyond the Valve device array.
            let class=unsafe {(self.class)(index)};
            if !matches!(class,CONTROLLER|TRACKER){return None;}
            Some(Identity{
                index,class,serial:self.string(index,1002)?,system:self.string(index,1000)?,
                registered_type:self.string(index,1036)?,
                connected:unsafe{(self.connected)(index)}==1,
            })
        }

        #[cfg(feature="private-optical-acceptance")]
        fn trial_events(self) -> Result<(),crate::optical_acceptance::FrameFault> {
            use crate::optical_acceptance::FrameFault;
            for _ in 0..EVENT_BUDGET {
                let mut e=VrEvent::default();
                if unsafe{(self.poll)(&mut e,size_of::<VrEvent>() as u32)}==0{return Ok(());}
                match e.kind {
                    100 |101|106|107|108|112|113|700|704|705|800..=808 => return Err(FrameFault::Origin),
                    _=>{}
                }
            }
            Err(FrameFault::Origin)
        }

        #[cfg(feature="private-optical-acceptance")]
        pub(super) fn trial(self, request: &crate::optical_acceptance::Request,
                   qpc:impl Fn()->Option<u64>) -> Result<crate::optical_acceptance::Frame,crate::optical_acceptance::FrameFault> {
            use crate::optical_acceptance::{Frame,FrameFault,select};
            self.trial_events()?;
            let world=self.basis().ok_or(FrameFault::Basis)?;
            // Read role hints and serials outside the small native pose-call bracket.
            let roles=|| unsafe{((self.hint)(LEFT),(self.hint)(RIGHT))};
            let (left,right)=roles();
            let ids:Vec<_>=(1..DEVICE_COUNT as u32).filter_map(|i|self.optical_identity(i)).collect();
            let selection=select(request,&ids,left,right).map_err(FrameFault::Identity)?;
            if unsafe{(self.role)(left)}!=LEFT || unsafe{(self.role)(right)}!=RIGHT{return Err(FrameFault::Origin);}
            let mut raw=[TrackingPose::default();DEVICE_COUNT];
            let began=qpc().ok_or(FrameFault::Timing)?;
            // SAFETY: full SDK-sized caller-owned pose array. Only Standing is requested.
            unsafe{(self.poses)(STANDING,0.,raw.as_mut_ptr(),DEVICE_COUNT as u32)};
            let ended=qpc().ok_or(FrameFault::Timing)?;
            if !ended.checked_sub(began).is_some_and(|d| d<=5_000_000){return Err(FrameFault::Timing);}
            self.trial_events()?;
            if self.basis()!=Some(world) || roles()!=(left,right) ||
               unsafe{(self.role)(left)}!=LEFT || unsafe{(self.role)(right)}!=RIGHT ||
               unsafe{(self.class)(HMD)}!=HMD_CLASS || unsafe{(self.connected)(HMD)}!=1 {
                return Err(FrameFault::Origin);
            }
            for index in [Some(selection.reference),Some(selection.same_hand),selection.echo].into_iter().flatten(){
                let Some(before)=ids.iter().find(|d|d.index==index) else{return Err(FrameFault::Origin);};
                if !self.optical_identity(index).is_some_and(|after|before.same_device(&after)){return Err(FrameFault::Origin);}
            }
            // Identity property reads can block or dispatch events. Do not retain
            // an apparently good snapshot across a later observed origin change.
            self.trial_events()?;
            if self.basis()!=Some(world) || roles()!=(left,right) {return Err(FrameFault::Origin);}
            self.trial_events()?;
            let pose=|i:u32| {
                let p=raw.get(i as usize)?;
                if p.valid!=1 || p.connected!=1 || p.result!=RUNNING_OK{return None;}
                vr_space::standing_pose(p.matrix)
            };
            let physical_reference=pose(selection.reference).ok_or(FrameFault::NoTracking)?;
            let same_side_controller=pose(selection.same_hand).ok_or(FrameFault::NoTracking)?;
            let head=pose(HMD).ok_or(FrameFault::NoTracking)?;
            Ok(Frame{read_started_qpc_ns:began,read_finished_qpc_ns:ended,requested_prediction_s:0.,source_hardware_qpc_ns:None,
                universe:world.universe(),basis_identity:world.identity_bits(),
               physical_reference,same_side_controller,head,
               virtual_echo:selection.echo.and_then(pose),virtual_present:selection.echo.is_some()})
        }

        #[cfg(feature="steamvr-forearm")]
        pub(super) fn auto_check(self,left:bool)->Result<(u64,[u32;12],bool),&'static str>{
            const WRIST_CLASS:i32=3;
            let serial=if left{"NYADES-PULSE-FOREARM-L"}else{"NYADES-PULSE-FOREARM-R"};
            let expected=format!("nyades_pulse_forearm/{serial}");
            let before=self.basis().ok_or("StandingBasisUnavailable")?;
            let role=if left{LEFT}else{RIGHT};
            let index=unsafe{(self.hint)(role)};
            let other=unsafe{(self.hint)(if left{RIGHT}else{LEFT})};
            if index==other || !(1..DEVICE_COUNT as u32).contains(&index) ||
                unsafe{(self.role)(index)}!=role || unsafe{(self.class)(index)}!=2 ||
                self.string(index,1000).as_deref()!=Some("lighthouse"){
                return Err("SameHandOpticalControllerUnavailable");
            }
            let mut found=None;
            for k in 1..DEVICE_COUNT as u32{
                if self.string(k,1002).as_deref()!=Some(serial){continue;}
                if found.is_some() || k==index || unsafe{(self.class)(k)}!=WRIST_CLASS ||
                   self.string(k,1036).as_deref()!=Some(expected.as_str()){
                    return Err("DuplicateOrForeignForearmIdentity");
                }
                found=Some(k);
            }
            let fw=found.ok_or("OwnForearmSerialNotVisible")?;
            let mut poses=[TrackingPose::default();DEVICE_COUNT];
            unsafe{(self.poses)(STANDING,0.,poses.as_mut_ptr(),DEVICE_COUNT as u32)};
            let ctrl=poses.get(index as usize).ok_or("SameHandOpticalControllerUnavailable")?;
            if ctrl.valid!=1 || ctrl.connected!=1 || ctrl.result!=RUNNING_OK{return Err("SameHandOpticalControllerUnavailable");}
            let echo=poses.get(fw as usize).ok_or("OwnForearmSerialNotVisible")?;
            let good=echo.valid==1 && echo.connected==1 && echo.result==RUNNING_OK;
            if self.basis()!=Some(before) || unsafe{(self.hint)(role)}!=index ||
                self.string(fw,1002).as_deref()!=Some(serial) || self.string(fw,1036).as_deref()!=Some(expected.as_str()){
                return Err("OriginOrRuntimeChanged");
            }
            // Represent exact identity and validity independently. Never infer
            // input timestamps or waveform pairing from this state probe.
            Ok((before.universe(),before.identity_bits(),good))
        }

        fn basis(self) -> Option<vr_space::Basis> {
            let property = self.uint64_property?;
            let transform = self.raw_to_standing?;
            let mut error = -1;
            // SAFETY: pinned v2.18.4 C slots 25 / 14; the HMD index and
            // property key are constants, and error is a writable 32-bit enum.
            let universe = unsafe { property(HMD, CURRENT_UNIVERSE, &mut error) };
            if error != PROPERTY_SUCCESS { return None; }
            let matrix = unsafe { transform() };
            vr_space::Basis::new(universe, matrix.m)
        }

        fn drain(self, hand: Option<u32>, standby: &mut bool) -> Result<(), Fault> {
            for _ in 0..EVENT_BUDGET {
                let mut e = VrEvent::default();
                // SAFETY: exact Windows OpenVR event layout and writable buffer.
                if unsafe { (self.poll)(&mut e, size_of::<VrEvent>() as u32) } == 0 {
                    return Ok(());
                }
                let selected = e.device == HMD || Some(e.device) == hand;
                match e.kind {
                    // Keep the fence even when stale connected poses survive sleep.
                    106 | 107 => {*standby=e.kind==106;return Err(Fault::Changed);}
                    // Quit, DriverRequestedQuit, RestartRequested.
                    700 | 704 | 705 => return Err(Fault::Changed),
                    // Chaperone/world origin changed, seated/standing zero reset.
                    800..=808 => return Err(Fault::Changed),
                    // A fresh incarnation of an existing device index is not
                    // a continuation of the previous calibration.
                    100 | 101 | 112 | 113 if hand.is_some() && selected => {
                        return Err(Fault::Changed);
                    }
                    108 if hand.is_some() && (selected || e.device == u32::MAX) => {
                        return Err(Fault::Changed);
                    }
                    _ => {}
                }
            }
            // If we didn't prove we reached the end of the pending events,
            // do not publish points from a possibly obsolete origin.
            Err(Fault::Stale)
        }
    }

    #[derive(Default)]
    pub(super) struct Tracker {
        hand: Option<u32>,
        standby: bool,
        good: bool,
        epoch: u64,
        raw_origin: Option<(vr_space::Basis, u64)>,
        raw_qpc_highwater: u64,
    }

    impl Tracker {
        pub(super) fn read(
            &mut self,
            table: Tables,
            left: bool,
            at: Instant,
        ) -> Result<Pose, Fault> {
            self.read_with_qpc(table, left, at, || None).map(|s| s.standing)
        }

        pub(super) fn read_with_qpc(
            &mut self,
            table: Tables,
            left: bool,
            at: Instant,
            mut qpc: impl FnMut() -> Option<u64>,
        ) -> Result<Sample, Fault> {
            let previous_basis = self.raw_origin.take();
            let was_good = std::mem::take(&mut self.good);
            table.drain(self.hand,&mut self.standby)?;
            if self.standby {return Err(Fault::Stale);}
            let side = if left { LEFT } else { RIGHT };
            // SAFETY: selector and handedness constants are from OpenVR.
            let expected = unsafe { (table.hint)(side) };
            let other = if left { RIGHT } else { LEFT };
            // SAFETY: OpenVR's two hand roles may never alias one device.
            if expected < DEVICE_COUNT as u32 && unsafe { (table.hint)(other) }==expected {
                return Err(if self.hand.is_some() {Fault::Changed} else {Fault::Hand});
            }
            let before = qpc().filter(|n| *n > self.raw_qpc_highwater)
                .and_then(|n| table.basis().map(|b| (n, b)));
            let mut rows = [TrackingPose::default(); DEVICE_COUNT];
            // SAFETY: exact tracking array layout, 64 writable entries, zero prediction.
            unsafe { (table.poses)(STANDING, 0., rows.as_mut_ptr(), DEVICE_COUNT as u32) };
            // SAFETY: HMD invariant index 0 is in range.
            if unsafe { (table.class)(HMD) != HMD_CLASS || (table.connected)(HMD) != 1 } {
                return Err(Fault::Head);
            }
            let (head, axes) = transform(&rows[HMD as usize]).ok_or(Fault::Head)?;
            let mut selected = None;
            for (i, row) in rows.iter().enumerate().skip(1) {
                if row.connected != 1 {
                    continue;
                }
                let idx = i as u32;
                // SAFETY: only in-range pose entries are queried (no serials or properties).
                if unsafe {
                    (table.class)(idx) == CONTROLLER_CLASS
                        && (table.role)(idx) == side
                        && (table.connected)(idx) == 1
                } && selected.replace(idx).is_some()
                {
                    return Err(if self.hand.is_some() {
                        Fault::Changed
                    } else {
                        Fault::Hand
                    });
                }
            }
            if self.hand.is_some_and(|id| {
                (expected < DEVICE_COUNT as u32 && expected != id)
                    || selected.is_some_and(|value| value != id)
            }) {
                return Err(Fault::Changed);
            }
            let idx = selected.filter(|i| *i == expected).ok_or(Fault::Hand)?;
            let (hand, hand_axes) = transform(&rows[idx as usize]).ok_or(Fault::Hand)?;
            let raw = before.and_then(|(began, base)| {
                let mut raw = [TrackingPose::default(); DEVICE_COUNT];
                // SAFETY: same retained table, array layout and bounded indices
                // as the standing read; enum value 2 requests raw in this call.
                unsafe { (table.poses)(RAW_UNCALIBRATED, 0., raw.as_mut_ptr(), DEVICE_COUNT as u32) };
                let head = &raw[HMD as usize];
                let controller = &raw[idx as usize];
                transform(head)?;
                transform(controller)?;
                let after = table.basis()?;
                // Recheck connectivity/class sometime after the second snapshot.
                if unsafe { (table.class)(HMD) != HMD_CLASS || (table.connected)(HMD) != 1
                    || (table.class)(idx) != CONTROLLER_CLASS || (table.connected)(idx) != 1 } {
                    return None;
                }
                Some((began, base, after, [head.matrix, controller.matrix]))
            });
            // Another role result / recenter received mid-read may invalidate the pose.
            // SAFETY: selectors and the already validated index are bounded.
            if unsafe { (table.hint)(side) != idx || (table.hint)(other) == idx || (table.role)(idx) != side } {
                return Err(if self.hand.is_some() {
                    Fault::Changed
                } else {
                    Fault::Hand
                });
            }
            table.drain(Some(idx),&mut self.standby)?;
            if !was_good {
                self.epoch = NEXT_EPOCH.fetch_add(1, Ordering::Relaxed);
            }
            let witness = raw.and_then(|(began, basis, after, raw)| {
                let ended = qpc()?;
                let origin = if basis == after {
                    match previous_basis {
                        Some((prior,epoch)) if was_good && prior == basis => Some(epoch),
                        _ => NEXT_RAW_EPOCH.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1)).ok(),
                    }?
                } else { return None; };
                let observation = vr_space::Observation {
                    before: basis, after, began_qpc_ns: began, ended_qpc_ns: ended,
                    standing: [rows[HMD as usize].matrix, rows[idx as usize].matrix], raw,
                };
                let witness = observation.witness(left, self.epoch, origin)?;
                self.raw_origin = Some((basis, origin));
                self.raw_qpc_highwater = ended;
                Some(witness)
            });
            self.hand = Some(idx);
            self.good = true;
            Ok(Sample { raw: witness, standing: Pose {
                at,
                head,
                hand,
                right: axes[0],
                up: hand_axes[1],
                forward: axes[2].map(|v| -v),
                epoch: self.epoch,
            } })
        }
    }

    fn transform(p: &TrackingPose) -> Option<([f64; 3], [[f64; 3]; 3])> {
        if p.result != RUNNING_OK
            || p.valid != 1
            || p.connected != 1
            || p.matrix.iter().flatten().any(|n| !n.is_finite())
        {
            return None;
        }
        let col = |i| p.matrix.map(|r| f64::from(r[i]));
        let mut axes = [col(0), col(1), col(2)];
        let dot = |a: [f64; 3], b: [f64; 3]| (0..3).map(|i| a[i] * b[i]).sum::<f64>();
        for axis in &mut axes {
            let n = dot(*axis, *axis).sqrt();
            if !(0.99..=1.01).contains(&n) {
                return None;
            }
            *axis = axis.map(|v| v / n);
        }
        let [a, b, c] = axes;
        let cross = [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ];
        if dot(a, b).abs() > 0.01
            || dot(a, c).abs() > 0.01
            || dot(b, c).abs() > 0.01
            || dot(cross, c) < 0.99
        {
            return None;
        }
        Some((col(3), axes))
    }

    pub(super) trait Server {
        fn alive(&self) -> bool;
    }

    pub(super) trait Source {
        fn sample(&mut self, left: bool, now: Instant) -> Result<Pose, Fault>;
        fn sample_with_space(&mut self, left: bool, now: Instant) -> Result<Sample, Fault> {
            self.sample(left, now).map(Sample::from)
        }
    }

    pub(super) trait Runtime {
        type Server: Server;
        type Source: Source;
        fn find(&mut self) -> Option<Self::Server>;
        fn attach(&mut self, server: &Self::Server, shared: &Shared)
        -> Result<Self::Source, Fault>;
    }

    // The local OpenVR loader has global state, so a prior stop must unwind
    // fully before a new client's explicit start touches the runtime.
    #[cfg_attr(test, allow(dead_code))]
    pub(super) static BUSY: AtomicBool = AtomicBool::new(false);
    struct Lease<'a>(&'a AtomicBool);
    impl Drop for Lease<'_> {
        fn drop(&mut self) {
            self.0.store(false, Ordering::Release);
        }
    }

    pub(super) fn drive(
        shared: &Shared,
        mut runtime: impl Runtime,
        left: bool,
        mut wait: impl FnMut(Duration),
        busy: &AtomicBool,
    ) {
        let _lease = loop {
            if shared.done() {
                return;
            }
            if busy
                .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
                .is_ok()
            {
                break Lease(busy);
            }
            shared.set(Err(Fault::Starting));
            wait(WAIT);
        };
        let server = loop {
            if shared.done() {
                return;
            }
            if let Some(server) = runtime.find() {
                break server;
            }
            shared.set(Err(Fault::Missing));
            wait(WAIT);
        };
        let started = Instant::now();
        shared.set(Err(Fault::Starting));
        let mut source = loop {
            if shared.done() {
                return;
            }
            if !server.alive() {
                shared.set(Err(Fault::Changed));
                return;
            }
            match runtime.attach(&server, shared) {
                Ok(source) => break source,
                // Process exists but has not started serving background clients yet.
                Err(Fault::Starting) if started.elapsed() < START_GRACE => wait(WAIT),
                Err(fault) => {
                    shared.set(Err(if fault == Fault::Starting {
                        Fault::Failed
                    } else {
                        fault
                    }));
                    return;
                }
            }
        };
        while !shared.done() {
            if !server.alive() {
                shared.set(Err(Fault::Changed));
                return;
            }
            let result = source.sample_with_space(left, Instant::now());
            if !server.alive() {
                shared.set(Err(Fault::Changed));
                return;
            }
            #[cfg(all(feature = "arm-calibration", not(test)))]
            if let Ok(sample) = result { crate::diagnostics::forensics::optical(left, sample.standing); }
            shared.set_sample(result);
            if matches!(result, Err(Fault::Changed | Fault::Failed)) {
                return;
            }
            wait(POLL);
        }
    }
}

#[cfg(test)]
use native::*;

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, collections::VecDeque};

    #[test]
    fn simulated_mailbox_never_reuses_old_or_stopped_pose() {
        let at = Instant::now();
        let p = Pose {
            at,
            head: [1., 2., 3.],
            hand: [4., 5., 6.],
            right: [1., 0., 0.],
            up: [0., 1., 0.],
            forward: [0., 0., -1.],
            epoch: 1,
        };
        let (mut client, feed) = Client::simulated();
        assert_eq!(client.latest(at).unwrap_err(), Fault::Starting);
        feed.push(Ok(p));
        assert_eq!(client.latest(at).unwrap().epoch, 1);
        assert_eq!(
            client
                .latest(at + MAX_AGE + Duration::from_millis(1))
                .unwrap_err(),
            Fault::Stale
        );
        assert_eq!(
            client.latest(at - Duration::from_millis(1)).unwrap_err(),
            Fault::Stale
        );
        feed.push(Err(Fault::Hand));
        assert_eq!(client.latest(at).unwrap_err(), Fault::Hand);
        client.stop();
        feed.push(Ok(p));
        assert_eq!(client.latest(at).unwrap_err(), Fault::Off);
        assert_eq!(Client::start(true).latest(at).unwrap_err(), Fault::Off);
    }

    fn at(x: f32, y: f32, z: f32) -> TrackingPose {
        let mut p = TrackingPose::default();
        p.matrix = [[1., 0., 0., x], [0., 1., 0., y], [0., 0., 1., z]];
        p.valid = 1;
        p.connected = 1;
        p.result = 200;
        p
    }

    struct Fixture {
        next: [TrackingPose; 64],
        basis: vr_space::Matrix,
        universe: u64,
        universe_during_raw: Option<u64>,
        basis_during_raw: Option<vr_space::Matrix>,
        event_during_raw: Option<(u32,u32)>,
        disconnect_raw: bool,
        property_error: bool,
        role: [i32; 64],
        class: [i32; 64],
        hint: [u32; 2],
        events: VecDeque<(u32, u32)>,
        reads: usize,
        deferred: Option<(u32, u32)>,
    }

    impl Default for Fixture {
        fn default() -> Self {
            Self {
                next: [TrackingPose::default(); 64],
                basis: [[0.,-1.,0.,0.3],[1.,0.,0.,0.2],[0.,0.,1.,-0.7]],
                universe: 41,
                universe_during_raw: None,
                basis_during_raw: None,
                event_during_raw: None,
                disconnect_raw: false,
                property_error: false,
                role: [0; 64],
                class: [0; 64],
                hint: [u32::MAX; 2],
                events: VecDeque::new(),
                reads: 0,
                deferred: None,
            }
        }
    }

    impl Fixture {
        fn converted(&self, p: TrackingPose) -> TrackingPose {
            let mut relative = p.matrix;
            for (row,basis) in relative.iter_mut().zip(self.basis) { row[3]-=basis[3]; }
            let matrix=std::array::from_fn(|i| std::array::from_fn(|j|
                self.basis.iter().zip(relative).map(|(r,p)|r[i]*p[j]).sum()));
            TrackingPose { matrix, ..p }
        }
        fn converted_hand(&self, left:bool) -> [f32;3] {
            self.converted(self.next[if left{1}else{2}]).matrix.map(|r| r[3])
        }
    }

    unsafe extern "system" fn basis_matrix() -> HmdMatrix34 {
        HmdMatrix34 { m: FIXTURE.with_borrow(|f| f.basis) }
    }
    unsafe extern "system" fn universe_property(device:u32, property:i32, error:*mut i32) -> u64 {
        assert_eq!((device, property),(0,2004));
        FIXTURE.with_borrow(|f| {
            // SAFETY: test thunk receives the production writable enum pointer.
            unsafe { error.write(if f.property_error{4}else{0}) };
            f.universe
        })
    }

    thread_local! { static FIXTURE: RefCell<Fixture> = RefCell::new(Fixture::default()); }

    unsafe extern "system" fn poses(origin: i32, predict: f32, out: *mut TrackingPose, count: u32) {
        assert_eq!((predict, count), (0., 64));
        assert!(origin==1 || origin==2);
        FIXTURE.with_borrow_mut(|f| {
            f.reads += 1;
            let rows=if origin==1 {
                if let Some(e)=f.deferred.take() { f.events.push_back(e); }
                f.next
            } else {
                if let Some(u)=f.universe_during_raw.take() { f.universe=u; }
                if let Some(b)=f.basis_during_raw.take() { f.basis=b; }
                if let Some(e)=f.event_during_raw.take() { f.events.push_back(e); }
                let mut out=f.next.map(|p|f.converted(p));
                if f.disconnect_raw {out[1].valid=0;}
                out
            };
            // SAFETY: thunk is called with a writable array of exactly 64 poses.
            unsafe { out.copy_from_nonoverlapping(rows.as_ptr(), 64) };
        });
    }

    unsafe extern "system" fn role(idx: u32) -> i32 {
        FIXTURE.with_borrow(|f| f.role[idx as usize])
    }

    unsafe extern "system" fn class(idx: u32) -> i32 {
        FIXTURE.with_borrow(|f| f.class[idx as usize])
    }

    unsafe extern "system" fn hint(r: i32) -> u32 {
        FIXTURE.with_borrow(|f| f.hint[(r - 1) as usize])
    }

    unsafe extern "system" fn connected(idx: u32) -> u8 {
        FIXTURE.with_borrow(|f| f.next[idx as usize].connected)
    }

    unsafe extern "system" fn event(out: *mut VrEvent, size: u32) -> u8 {
        assert_eq!(size, 64);
        FIXTURE.with_borrow_mut(|f| {
            let Some((kind, device)) = f.events.pop_front() else {
                return 0;
            };
            // SAFETY: thunk is called with one writable event.
            unsafe {
                out.write(VrEvent {
                    kind,
                    device,
                    ..VrEvent::default()
                })
            };
            1
        })
    }

    fn with_thunks() -> Tables {
        let mut f = Fixture::default();
        f.next[0] = at(0.1, 1.65, 0.);
        f.next[1] = at(-0.2, 1.2, -0.5);
        f.next[2] = at(0.2, 1.3, -0.5);
        f.next[2].matrix = [[0., -1., 0., 0.25], [1., 0., 0., 1.3], [0., 0., 1., -0.5]];
        f.role[1] = 1;
        f.role[2] = 2;
        f.class[0] = 1;
        f.class[1] = 2;
        f.class[2] = 2;
        f.hint = [1, 2];
        FIXTURE.set(f);
        let ffi = FunctionTable {
            _before_poses: [0; 12],
            poses: Some(poses),
            _seated_to_standing: 0,
            raw_to_standing: Some(basis_matrix),
            _before_hint: [0; 3],
            hint: Some(hint),
            role: Some(role),
            class: Some(class),
            connected: Some(connected),
            _before_uint64_property: [0; 3],
            uint64_property: Some(universe_property),
            _before_poll: [0; 4],
            poll: Some(event),
        };
        Tables::from_prefix(&ffi).unwrap()
    }

    include!("vr_source_space_tests.rs");

    #[test]
    fn abi_shape_offsets_are_valve_026_x64() {
        use std::mem::{align_of, offset_of, size_of};
        assert_eq!(
            [size_of::<TrackingPose>(), align_of::<TrackingPose>()],
            [80, 4]
        );
        assert_eq!(offset_of!(TrackingPose, matrix), 0);
        assert_eq!(offset_of!(TrackingPose, velocity), 48);
        assert_eq!(offset_of!(TrackingPose, omega), 60);
        assert_eq!(offset_of!(TrackingPose, result), 72);
        assert_eq!(offset_of!(TrackingPose, valid), 76);
        assert_eq!(offset_of!(TrackingPose, connected), 77);
        assert_eq!([size_of::<VrEvent>(), align_of::<VrEvent>()], [64, 8]);
        assert_eq!(offset_of!(VrEvent, data), 16);
        assert_eq!(offset_of!(FunctionTable, poses), 96);
        assert_eq!([size_of::<HmdMatrix34>(), align_of::<HmdMatrix34>()], [48, 4]);
        assert_eq!(offset_of!(FunctionTable, raw_to_standing), 112);
        assert_eq!(offset_of!(FunctionTable, uint64_property), 200);
        assert_eq!(offset_of!(FunctionTable, hint), 144);
        assert_eq!(offset_of!(FunctionTable, role), 152);
        assert_eq!(offset_of!(FunctionTable, class), 160);
        assert_eq!(offset_of!(FunctionTable, connected), 168);
        assert_eq!(offset_of!(FunctionTable, poll), 240);
    }

    #[test]
    fn both_hands_reject_alias_and_wait_through_standby() {
        for left in [false,true] {
            let at=Instant::now();
            let tables=with_thunks();
            let mut reader=Tracker::default();
            let first=reader.read(tables,left,at).unwrap();
            FIXTURE.with_borrow_mut(|f| f.hint=[if left {1} else {2};2]);
            assert!(reader.read(tables,left,at).is_err(),"shared role index must not specify a hand");
            FIXTURE.with_borrow_mut(|f|{f.hint=[1,2]; f.deferred=Some((106,0));});
            assert!(reader.read(tables,left,at).is_err(),"enter standby mid-read");
            assert!(reader.read(tables,left,at).is_err(),"still asleep");
            FIXTURE.with_borrow_mut(|f|f.events.push_back((107,0)));
            assert!(reader.read(tables,left,at).is_err(),"discard boundary sample");
            let resumed=reader.read(tables,left,at).unwrap();
            assert_ne!(first.epoch,resumed.epoch);
        }
    }

    #[test]
    fn both_explicit_hands_standing_axes_and_duplicate_roles() {
        let tables = with_thunks();
        let mut right = Tracker::default();
        let p = right.read(tables, false, Instant::now()).unwrap();
        assert_eq!(p.hand[0], 0.25);
        assert_eq!(p.right, [1., 0., 0.]);
        assert_eq!(p.up, [-1., 0., 0.]);
        assert_eq!(p.forward, [0., 0., -1.]);
        let mut left = Tracker::default();
        assert!(left.read(tables, true, Instant::now()).unwrap().hand[0] < 0.);
        FIXTURE.with_borrow_mut(|f| f.role[2] = 1);
        assert_eq!(
            left.read(tables, true, Instant::now()).unwrap_err(),
            Fault::Changed
        );
        assert_eq!(
            Tracker::default()
                .read(tables, true, Instant::now())
                .unwrap_err(),
            Fault::Hand
        );
    }

    #[test]
    fn no_publication_on_recenter_rollover_shutdown_or_bad_matrix() {
        let tables = with_thunks();
        let mut tracker = Tracker::default();
        let at = Instant::now();
        let original = tracker.read(tables, true, at).unwrap().epoch;
        FIXTURE.with_borrow_mut(|f| f.next[0].valid = 0);
        assert_eq!(tracker.read(tables, true, at).unwrap_err(), Fault::Head);
        FIXTURE.with_borrow_mut(|f| f.next[0].valid = 1);
        assert_ne!(tracker.read(tables, true, at).unwrap().epoch, original);
        FIXTURE.with_borrow_mut(|f| f.next[1].matrix[0][3] = f32::NAN);
        assert_eq!(tracker.read(tables, true, at).unwrap_err(), Fault::Hand);
        FIXTURE.with_borrow_mut(|f| {
            f.next[1] = f.next[2];
            f.events.push_back((808, 0));
        });
        assert_eq!(tracker.read(tables, true, at).unwrap_err(), Fault::Changed);
        FIXTURE.with_borrow_mut(|f| f.events.push_back((700, 0)));
        assert_eq!(
            Tracker::default().read(tables, true, at).unwrap_err(),
            Fault::Changed
        );
    }
    #[test]
    fn unavailable_server_defers_attach_without_auto_restart_and_drops_owned_source() {
        use std::{cell::Cell, rc::Rc};
        #[derive(Default)]
        struct Flags {
            lookups: Cell<u32>,
            attempts: Cell<u32>,
            acquisitions: Cell<u32>,
            read: Cell<u32>,
            shutdown: Cell<u32>,
            alive: Cell<bool>,
        }
        struct Available(Rc<Flags>);
        impl Server for Available {
            fn alive(&self) -> bool {
                self.0.alive.get()
            }
        }
        struct FakeStream(Rc<Flags>);
        impl Source for FakeStream {
            fn sample(&mut self, left: bool, at: Instant) -> Result<Pose, Fault> {
                assert!(left);
                self.0.read.set(self.0.read.get() + 1);
                Tracker::default().read(with_thunks(), true, at)
            }
        }
        impl Drop for FakeStream {
            fn drop(&mut self) {
                self.0.shutdown.set(self.0.shutdown.get() + 1);
            }
        }
        struct Mock(Rc<Flags>);
        impl Runtime for Mock {
            type Server = Available;
            type Source = FakeStream;
            fn find(&mut self) -> Option<Available> {
                self.0.lookups.set(self.0.lookups.get() + 1);
                self.0.alive.get().then(|| Available(self.0.clone()))
            }
            fn attach(&mut self, s: &Available, shared: &Shared) -> Result<FakeStream, Fault> {
                assert!(s.alive() && !shared.done());
                let n = self.0.attempts.get();
                self.0.attempts.set(n + 1);
                if n == 0 {
                    return Err(Fault::Starting);
                }
                self.0.acquisitions.set(self.0.acquisitions.get() + 1);
                Ok(FakeStream(self.0.clone()))
            }
        }
        let m = Rc::new(Flags::default());
        let shared = Shared::new(Fault::Starting);
        let busy = AtomicBool::new(false);
        let mut waits = 0;
        drive(
            &shared,
            Mock(m.clone()),
            true,
            |d| {
                assert!(busy.load(Ordering::Acquire));
                waits += 1;
                match waits {
                    1 => {
                        assert_eq!(d, Duration::from_millis(250));
                        assert_eq!(m.attempts.get(), 0);
                        assert_eq!(shared.latest.lock().unwrap().unwrap_err(), Fault::Missing);
                    }
                    2 => {
                        assert_eq!(m.attempts.get(), 0);
                        m.alive.set(true); // the *external* user starts a session
                    }
                    3 => {
                        assert_eq!(m.attempts.get(), 1);
                        assert_eq!(shared.latest.lock().unwrap().unwrap_err(), Fault::Starting);
                    }
                    4 => {
                        assert_eq!(m.acquisitions.get(), 1);
                        assert_eq!(m.read.get(), 1);
                        assert!(shared.latest.lock().unwrap().is_ok());
                        m.alive.set(false);
                    }
                    _ => panic!("a lost runtime was incorrectly reopened"),
                }
            },
            &busy,
        );
        assert_eq!(
            (m.lookups.get(), m.attempts.get(), m.shutdown.get()),
            (3, 2, 1)
        );
        assert_eq!(shared.latest.lock().unwrap().unwrap_err(), Fault::Changed);
        assert!(!busy.load(Ordering::Acquire));
    }

    #[test]
    fn observer_checks_role_swap_and_first_snapshot_device_turnover() {
        let table = with_thunks();
        let now = Instant::now();
        for (kind, device) in [(101, 1), (112, 0), (108, 1)] {
            FIXTURE.with_borrow_mut(|f| f.deferred = Some((kind, device)));
            assert_eq!(
                Tracker::default().read(table, true, now).unwrap_err(),
                Fault::Changed
            );
        }
        let mut tracker = Tracker::default();
        assert_eq!(
            tracker.read(table, true, now).unwrap().hand[0],
            f64::from(-0.2_f32)
        );
        FIXTURE.with_borrow_mut(|f| {
            f.role.swap(1, 2);
            f.hint.swap(0, 1);
        });
        assert_eq!(tracker.read(table, true, now).unwrap_err(), Fault::Changed);
    }
    #[test]
    fn runtime_waiter_cancelled_never_reaches_process_or_attach() {
        struct NotReachable;
        impl Runtime for NotReachable {
            type Server = Self;
            type Source = Self;
            fn find(&mut self) -> Option<Self> {
                panic!("opened while another source was active")
            }
            fn attach(&mut self, _: &Self, _: &Shared) -> Result<Self, Fault> {
                panic!("attached")
            }
        }
        impl Server for NotReachable {
            fn alive(&self) -> bool {
                panic!("inspected a nonexistent server")
            }
        }
        impl Source for NotReachable {
            fn sample(&mut self, _: bool, _: Instant) -> Result<Pose, Fault> {
                panic!("read")
            }
        }
        let shared = Shared::new(Fault::Off);
        let busy = AtomicBool::new(true);
        drive(
            &shared,
            NotReachable,
            false,
            |_| {
                shared.stopped.store(true, Ordering::Release);
            },
            &busy,
        );
        assert!(busy.load(Ordering::Acquire));
    }
}

#[cfg(all(windows, target_arch = "x86_64", not(any(test, feature = "study"))))]
mod win {
    use super::native::{FunctionTable, Server as _, Tables, Tracker};
    use super::*;
    use std::{
        ffi::c_void,
        fs,
        mem::{size_of, transmute},
        os::windows::fs::{MetadataExt, OpenOptionsExt},
        path::Path,
    };

    const ROOT: &str = r"C:\Program Files (x86)\Steam\steamapps\common\SteamVR";
    const SERVER: &str =
        r"C:\Program Files (x86)\Steam\steamapps\common\SteamVR\bin\win64\vrserver.exe";
    const API: &str =
        r"C:\Program Files (x86)\Steam\steamapps\common\SteamVR\bin\win64\openvr_api.dll";
    const VRCLIENT: &str =
        r"C:\Program Files (x86)\Steam\steamapps\common\SteamVR\bin\vrclient_x64.dll";
    const SNAP_PROCESS: u32 = 0x0000_0002;
    const QUERY_LIMITED: u32 = 0x0000_1000;
    const SYNCHRONIZE: u32 = 0x0010_0000;
    const TOKEN_QUERY: u32 = 8;
    const TOKEN_USER: u32 = 1;
    const WAIT_TIMEOUT: u32 = 258;
    const DRIVE_FIXED: u32 = 3;
    const REPARSE_POINT: u32 = 0x400;
    const LOAD_SAFE: u32 = 0x0000_0100 | 0x0000_0800; // DLL_LOAD_DIR | SYSTEM32
    const VR_APPLICATION_BACKGROUND: i32 = 3;
    const VR_NO_SERVER_FOR_BACKGROUND: i32 = 121;

    type HandleValue = *mut c_void;
    type ModuleValue = isize;
    type Init = unsafe extern "C" fn(*mut i32, i32, *const u8) -> u32;
    type Interface = unsafe extern "C" fn(*const u8, *mut i32) -> *const FunctionTable;
    type Valid = unsafe extern "C" fn(*const u8) -> u8;
    type RuntimePath = unsafe extern "C" fn(*mut u8, u32, *mut u32) -> u8;
    type Shutdown = unsafe extern "C" fn();
    type GetToken = unsafe extern "C" fn() -> u32;

    #[repr(C)]
    struct ProcessEntry {
        size: u32,
        usage: u32,
        pid: u32,
        heap: usize,
        module: u32,
        threads: u32,
        parent: u32,
        priority: i32,
        flags: u32,
        executable: [u16; 260],
    }

    #[cfg(feature="private-reference-probe")]
    #[repr(C)]
    struct LoadedModule {
        size:u32, module_id:u32, process_id:u32, global_usage:u32,process_usage:u32,
        base:*mut u8, image_size:u32, module:HandleValue, name:[u16;256], path:[u16;260],
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> HandleValue;
        #[cfg(feature="private-reference-probe")]
        fn Module32FirstW(snapshot:HandleValue,entry:*mut LoadedModule)->i32;
        #[cfg(feature="private-reference-probe")]
        fn Module32NextW(snapshot:HandleValue,entry:*mut LoadedModule)->i32;
        fn Process32FirstW(snapshot: HandleValue, entry: *mut ProcessEntry) -> i32;
        fn Process32NextW(snapshot: HandleValue, entry: *mut ProcessEntry) -> i32;
        #[cfg(any(feature="private-optical-acceptance",feature="steamvr-forearm"))]
        fn GetLastError() -> u32;
        fn ProcessIdToSessionId(pid: u32, session: *mut u32) -> i32;
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> HandleValue;
        fn QueryFullProcessImageNameW(
            process: HandleValue,
            flags: u32,
            buffer: *mut u16,
            len: *mut u32,
        ) -> i32;
        fn GetCurrentProcess() -> HandleValue;
        #[cfg(feature="steamvr-forearm")]
        fn GetProcessTimes(process:HandleValue,created:*mut u64,exited:*mut u64,kernel:*mut u64,user:*mut u64)->i32;
        fn WaitForSingleObject(handle: HandleValue, ms: u32) -> u32;
        fn CloseHandle(handle: isize) -> i32;
        fn GetDriveTypeW(root: *const u16) -> u32;
        fn LoadLibraryExW(path: *const u16, file: HandleValue, flags: u32) -> ModuleValue;
        fn GetModuleHandleW(path: *const u16) -> ModuleValue;
        fn GetProcAddress(module: ModuleValue, name: *const u8) -> *const c_void;
        fn FreeLibrary(module: ModuleValue) -> i32;
    }

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn OpenProcessToken(process: HandleValue, access: u32, token: *mut HandleValue) -> i32;
        fn GetTokenInformation(
            token: HandleValue,
            class: u32,
            out: *mut c_void,
            len: u32,
            needed: *mut u32,
        ) -> i32;
        fn EqualSid(a: *const c_void, b: *const c_void) -> i32;
    }

    struct Handle(HandleValue);
    impl Handle {
        fn checked(h: HandleValue) -> Option<Self> {
            (!h.is_null() && h as isize != -1).then(|| Self(h))
        }
    }
    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: this is an owned, non-pseudohandle.
            unsafe { CloseHandle(self.0 as isize) };
        }
    }

    struct Module(ModuleValue);
    impl Drop for Module {
        fn drop(&mut self) {
            // SAFETY: LoadLibraryExW gave our worker one reference.
            unsafe { FreeLibrary(self.0) };
        }
    }

    pub(super) struct Process(Handle,#[cfg(any(feature="private-reference-probe",feature="steamvr-forearm"))] u32);
    #[cfg(feature="steamvr-forearm")]
    impl Process {
        fn created(&self)->Option<u64>{
            let (mut created,mut exited,mut kernel,mut user)=(0,0,0,0);
            (unsafe{GetProcessTimes(self.0.0,&raw mut created,&raw mut exited,&raw mut kernel,&raw mut user)}!=0
                 && created!=0).then_some(created)
        }
    }
    impl native::Server for Process {
        fn alive(&self) -> bool {
            // SAFETY: a retained SYNCHRONIZE handle identifies this incarnation,
            // not a later process that happens to be assigned the same PID.
            unsafe { WaitForSingleObject(self.0.0, 0) == WAIT_TIMEOUT }
        }
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    fn session(pid: u32) -> Option<u32> {
        let mut session = 0;
        // SAFETY: Windows writes one u32 to this buffer if PID is known.
        (unsafe { ProcessIdToSessionId(pid, &mut session) } != 0 && session != 0).then_some(session)
    }

    fn user(process: HandleValue) -> Option<Handle> {
        let mut token = std::ptr::null_mut();
        // SAFETY: process is either current pseudo-handle or held QUERY_LIMITED.
        if unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) } == 0 {
            return None;
        }
        Handle::checked(token)
    }

    fn same_user(theirs: &Handle, ours: &Handle) -> bool {
        // TOKEN_USER is pointer-aligned. Allocate space for SID_AND_ATTRIBUTES
        // plus the maximum Windows SID length (68); read nothing but the SID.
        let mut a = [0usize; 16];
        let mut b = [0usize; 16];
        let mut needed = 0;
        let size = size_of::<[usize; 16]>() as u32;
        // SAFETY: the OS writes both native records into live aligned buffers.
        // On success word 0 is the SID pointer, used before either buffer moves.
        unsafe {
            GetTokenInformation(
                theirs.0,
                TOKEN_USER,
                a.as_mut_ptr().cast(),
                size,
                &mut needed,
            ) != 0
                && GetTokenInformation(ours.0, TOKEN_USER, b.as_mut_ptr().cast(), size, &mut needed)
                    != 0
                && a[0] != 0
                && b[0] != 0
                && EqualSid(a[0] as *const c_void, b[0] as *const c_void) != 0
        }
    }

    fn owned_server(pid: u32, session_id: u32, token: &Handle) -> Option<Process> {
        if session(pid)? != session_id {
            return None;
        }
        // SAFETY: read-only metadata and a wait handle to the nominated PID.
        let handle = Handle::checked(unsafe { OpenProcess(QUERY_LIMITED | SYNCHRONIZE, 0, pid) })?;
        let mut image = [0u16; 512];
        let mut len = image.len() as u32;
        // SAFETY: writable buffer, explicit length, documented DOS image path.
        if unsafe { QueryFullProcessImageNameW(handle.0, 0, image.as_mut_ptr(), &mut len) } == 0
            || !String::from_utf16(image.get(..len as usize)?)
                .ok()?
                .eq_ignore_ascii_case(SERVER)
            || !same_user(&user(handle.0)?, token)
        {
            return None;
        }
        let proc = Process(handle,#[cfg(any(feature="private-reference-probe",feature="steamvr-forearm"))] pid);
        proc.alive().then_some(proc)
    }

    fn running_server() -> Option<Process> {
        let session_id = session(std::process::id())?;
        // SAFETY: GetCurrentProcess is a Windows pseudohandle used only to open
        // a temporary query-only token. It is not retained or closed.
        let token = user(unsafe { GetCurrentProcess() })?;
        // SAFETY: only a read-only process snapshot, no command lines or state change.
        let snapshot = Handle::checked(unsafe { CreateToolhelp32Snapshot(SNAP_PROCESS, 0) })?;
        // SAFETY: a Windows PROCESSENTRY32W is plain integers, all zero valid.
        let mut e: ProcessEntry = unsafe { std::mem::zeroed() };
        e.size = size_of::<ProcessEntry>() as u32;
        // SAFETY: snapshot stays owned and the entry is sized for the interface.
        let mut more = unsafe { Process32FirstW(snapshot.0, &mut e) };
        let mut result = None;
        while more != 0 {
            let name = &e.executable[..e
                .executable
                .iter()
                .position(|v| *v == 0)
                .unwrap_or(e.executable.len())];
            if name.len() == 12
                && name
                    .iter()
                    .zip(b"vrserver.exe")
                    .all(|(w, c)| u8::try_from(*w).is_ok_and(|v| v.eq_ignore_ascii_case(c)))
                && let Some(server) = owned_server(e.pid, session_id, &token)
            {
                if result.is_some() {
                    return None; // Never pick between competing server processes.
                }
                result = Some(server);
            }
            // SAFETY: same retained snapshot and caller-owned entry.
            more = unsafe { Process32NextW(snapshot.0, &mut e) };
        }
        #[cfg(any(feature="private-optical-acceptance",feature="steamvr-forearm"))]
        if unsafe{GetLastError()}!=18 {return None;} // ERROR_NO_MORE_FILES
        result
    }

    fn plain_file(path: &str) -> bool {
        let p = Path::new(path);
        p.ancestors().all(|part| {
            fs::symlink_metadata(part).is_ok_and(|meta| {
                meta.file_attributes() & REPARSE_POINT == 0
                    && if part == p {
                        meta.is_file()
                    } else {
                        meta.is_dir()
                    }
            })
        })
    }

    struct Active {
        // Drop the exact acquired OpenVR token before the loader reference.
        _module: Module,
        shutdown: Shutdown,
        get_token: GetToken,
        token: u32,
    }

    impl Active {
        fn owns(&self) -> bool {
            // SAFETY: function is from retained module; only worker calls it.
            unsafe { (self.get_token)() == self.token }
        }
    }

    impl Drop for Active {
        fn drop(&mut self) {
            if self.owns() {
                // SAFETY: background Init succeeded and still owns this token.
                unsafe { (self.shutdown)() };
            }
        }
    }

    pub(super) struct WorkerSource {
        active: Active,
        tracker: Tracker,
        tables: Tables,
    }

    impl native::Source for WorkerSource {
        #[cfg(feature = "elbow-pose-transport")]
        fn sample_with_space(&mut self, left: bool, now: Instant) -> Result<Sample, Fault> {
            self.read_with_space(left,now)
        }

        fn sample(&mut self, left: bool, now: Instant) -> Result<Pose, Fault> {
            if !self.active.owns() {
                return Err(Fault::Changed);
            }
            let value = self.tracker.read(self.tables, left, now);
            if !self.active.owns() {
                Err(Fault::Changed)
            } else {
                value
            }
        }
    }

    impl WorkerSource {
        #[cfg(feature = "elbow-pose-transport")]
        fn read_with_space(&mut self, left: bool, now: Instant) -> Result<Sample, Fault> {
            if !self.active.owns() { return Err(Fault::Changed); }
            let result=self.tracker.read_with_qpc(self.tables,left,now,space_qpc_ns);
            if self.active.owns() { result } else { Err(Fault::Changed) }
        }
    }

    // Same local QPC clock as driver/transport. This only bounds the native read,
    // not the acquisition time of SteamVR's underlying optical measurements.
    #[cfg(feature = "elbow-pose-transport")]
    fn space_qpc_ns() -> Option<u64> {
        #[link(name="kernel32")]
        unsafe extern "system" {
            fn QueryPerformanceCounter(value:*mut i64) -> i32;
            fn QueryPerformanceFrequency(value:*mut i64) -> i32;
        }
        let mut ticks=0;
        let mut resolution=0;
        // SAFETY: both calls write a single signed 64-bit LARGE_INTEGER.
        let ok=unsafe { QueryPerformanceFrequency(&mut resolution)!=0 && QueryPerformanceCounter(&mut ticks)!=0 };
        if !ok || !(1..=1_000_000_000).contains(&resolution) || ticks<=0 {return None;}
        u64::try_from((ticks as u128) * 1_000_000_000 / (resolution as u128)).ok().filter(|n|*n!=0)
    }

    #[cfg(any(feature="private-optical-acceptance",feature="steamvr-forearm"))]
    fn verify_acceptance_files() -> Option<[std::fs::File;3]> {
        use std::io::Read as _;
        const PINS:[(&str,u64,&str);3]=[
          (SERVER,4_801_688,"509DBEA26305C9803A0D60F569A6CBD19794DC6304284623FCB3C128C59079FF"),
          (API,820_376,"31F3FE4852266A8B01911505FF088259CEA7560AFEF361B6996CECADEFBA176A"),
          (VRCLIENT,5_649_048,"D38E5417712412336E63205569811FD36AF87A57B07E8A2882019C4BEB738B67"),
        ];
        let mut files=Vec::with_capacity(PINS.len());
        for (path,size,hash) in PINS {
            if !plain_file(path){return None;}
            let mut f=fs::OpenOptions::new().read(true).share_mode(1)
                .custom_flags(0x0020_0000).open(path).ok()?;
            let metadata=f.metadata().ok()?;
            if !metadata.is_file() || metadata.file_attributes()&REPARSE_POINT!=0 || metadata.len()!=size {
                return None;
            }
            let mut b=Vec::new();
            (&mut f).take(size+1).read_to_end(&mut b).ok()?;
            if u64::try_from(b.len()).ok()?!=size{return None;}
            let bytes=crate::crypto::sha256(&b).ok()?;
            let digest:String=bytes.iter().map(|b|format!("{b:02X}")).collect();
            if digest!=hash{return None;}
            files.push(f); // No share-write/delete while the loader is used.
        }
        files.try_into().ok()
    }

    #[cfg(any(feature="private-optical-acceptance",feature="steamvr-forearm"))]
    fn vrchat_is_running() -> Option<bool> {
        let own=session(std::process::id())?;
        // SAFETY: query-only Toolhelp snapshot. No configuration or control handles.
        let snapshot=Handle::checked(unsafe{CreateToolhelp32Snapshot(SNAP_PROCESS,0)})?;
        let mut e:ProcessEntry=unsafe{std::mem::zeroed()};
        e.size=size_of::<ProcessEntry>() as u32;
        let mut more=unsafe{Process32FirstW(snapshot.0,&mut e)};
        if more==0{return None;}
        while more!=0 {
            let name=&e.executable[..e.executable.iter().position(|v|*v==0).unwrap_or(e.executable.len())];
            let matches=String::from_utf16(name).ok()?.eq_ignore_ascii_case("VRChat.exe");
            if matches {
                match session(e.pid) {Some(x) if x==own => return Some(true),Some(_)=>{},None=>return None}
            }
            more=unsafe{Process32NextW(snapshot.0,&mut e)};
        }
        (unsafe{GetLastError()}==18).then_some(false)
    }

    #[cfg(feature="private-reference-probe")]
    pub(super) fn verified_forearm_peer(pid:u32,path:&Path)->bool{
        running_server().is_some_and(|p|p.1==pid && probe_module(&p,path))
    }
    #[cfg(feature="private-reference-probe")]
    fn probe_module(server:&Process,path:&Path)->bool{
        fn check(server:&Process,path:&Path)->Option<bool>{
            if !server.alive(){return None;}
            let path=path.to_str()?;
            // Read only the pinned already-running process's native DLL list.
            let snap=Handle::checked(unsafe{CreateToolhelp32Snapshot(8|16,server.1)})?;
            let mut item:LoadedModule=unsafe{std::mem::zeroed()};
            item.size=size_of::<LoadedModule>() as u32;
            let mut more=unsafe{Module32FirstW(snap.0,&raw mut item)};
            if more==0{return None;}
            let mut seen=false;
            while more!=0 {
                let name=String::from_utf16(&item.name[..item.name.iter().position(|v|*v==0)?]).ok()?;
                if name.eq_ignore_ascii_case(crate::optical_acceptance::probe::DLL){
                    let loaded=String::from_utf16(&item.path[..item.path.iter().position(|v|*v==0)?]).ok()?;
                    if seen || !loaded.eq_ignore_ascii_case(path) || item.base.is_null() || item.image_size==0{return None;}
                    seen=true;
                }
                more=unsafe{Module32NextW(snap.0,&raw mut item)};
            }
            if unsafe{GetLastError()}!=18{return None;}
            Some(seen && server.alive())
        }
        check(server,path)==Some(true)
    }

    #[cfg(feature="private-reference-probe")]
    pub(super) fn probe(request:&crate::optical_acceptance::Request,credential:&Path,dll:&Path,sha:&str)
      -> Result<serde_json::Value,&'static str>{
        use crate::optical_acceptance::{Frame,probe::{Client,Credential,DLL,digest,pin}};
        use super::native::Runtime as _;
        use serde_json::json;
        if vrchat_is_running()!=Some(false){return Err("VRChatRunningOrUnproven");}
        let server=running_server().ok_or("RuntimeNotRunningInSupportedSession")?;
        let _files=verify_acceptance_files().ok_or("ValveRuntimePinMismatch")?;
        if dll.file_name().and_then(|n|n.to_str())!=Some(DLL){return Err("WrongReferenceDriverName");}
        let (_pinned,actual)=pin(dll,Some(digest(sha).ok_or("BadReferenceDriverPin")?)).ok_or("ReferenceDriverPinMismatch")?;
        if !probe_module(&server,dll){return Err("PinnedReferenceDriverNotLoaded");}
        let ticket=Credential::load(request,credential).ok_or("PrivateCredentialInvalid")?;
        let shared=Shared::new(Fault::Starting);
        let source=Runtime.attach(&server,&shared).map_err(|_|"BackgroundOpenVRUnavailable")?;
        let runtime=||server.alive() && source.active.owns() && vrchat_is_running()==Some(false);
        let snapshot=||->Result<Frame,&'static str>{
            if !runtime(){return Err("OriginOrRuntimeChanged");}
            let f=source.tables.trial(request,space_qpc_ns).map_err(|e|e.label())?;
            if !runtime(){return Err("OriginOrRuntimeChanged");}
            if !f.virtual_present{return Err("OwnedVirtualTrackerNotVisible");}
            Ok(f)
        };
        // No lease exists during warmup. Discard startup events/read failures;
        // never retry an armed session after a loss or automatic restart.
        let mut start=None;
        let mut why="OwnedVirtualTrackerNotVisible";
        for _ in 0..16 {
            if !runtime(){return Err("OriginOrRuntimeChanged");}
            match snapshot(){
                Ok(f)=>{start=Some(f);break;}
                Err(e)=>why=e,
            }
            std::thread::sleep(Duration::from_millis(32));
        }
        let initial=start.ok_or(why)?;
        let mut run=[0u8;16];
        crate::crypto::random_bytes(&mut run).map_err(|_|"CaptureIdUnavailable")?;
        if run==[0;16]{return Err("CaptureIdUnavailable");}
        let basis:Vec<_>=initial.basis_identity.iter().flat_map(|x|x.to_le_bytes()).collect();
        let basis=crate::crypto::sha256(&basis).map_err(|_|"OriginFingerprintUnavailable")?;
        let binding=ticket.capture_binding(request.side,&run,&basis,initial.universe).ok_or("OriginFingerprintUnavailable")?;
        let peer=||runtime() && probe_module(&server,dll);
        let mut client=Client::open(&ticket,server.1,request.side,&initial,binding,&peer).ok_or("PrivateProbeNotArmed")?;
        let mut raw=Vec::new();
        let mut sends=0u32;
        let mut echoes=0u32;
        let mut after=initial.read_finished_qpc_ns;
        #[cfg(feature="forearm-bootstrap")]
        let start=space_qpc_ns().ok_or("ClockUnavailable")?;
        #[cfg(feature="forearm-bootstrap")]
        let mut checks:Vec<(u64,Option<crate::optical_acceptance::Pose6>,crate::optical_acceptance::Pose6)>=Vec::new();
        // A single deliberate geometry trial, no auto rearm. Source cadence
        // is not a hardware clock and each frame is checked independently.
        for _ in 0..if cfg!(feature="forearm-bootstrap"){600}else{96} {
            #[cfg(feature="forearm-bootstrap")]
            if space_qpc_ns().ok_or("ClockUnavailable")?.checked_sub(start).ok_or("ClockChanged")?>=11_200_000_000 {break;}
            let frame=snapshot()?;
            if frame.universe!=initial.universe || frame.basis_identity!=initial.basis_identity ||
               frame.read_started_qpc_ns<=after{return Err("OriginOrClockChanged");}
            after=frame.read_finished_qpc_ns;
            let (seq,submission)=client.send(2,Some(&frame),&peer).ok_or("ProbeChannelExpiredOrRevoked")?;
            let submission=submission.ok_or("NativeSubmissionNotWitnessed")?;
            sends+=1;
            echoes+=u32::from(frame.virtual_echo.is_some());
            #[cfg(feature="forearm-bootstrap")]
            checks.push((frame.read_started_qpc_ns.saturating_sub(start),frame.virtual_echo,submission.writer_pose_6dof));
            if request.local_motion {raw.push(json!({"sent_sequence":seq.to_string(),
                "standalone_read_not_matched":frame,"applied":submission}));}
            std::thread::sleep(Duration::from_millis(12));
        }
        let stopped=client.send(3,None,&peer).is_some();
        drop(client);
        if !stopped || !runtime(){return Err("ProbeChannelExpiredOrRevoked");}
        let mut withdrawn=false;
        for _ in 0..10 {
            if let Ok(frame)=snapshot() && frame.universe==initial.universe &&
              frame.basis_identity==initial.basis_identity && frame.virtual_echo.is_none() {
                withdrawn=true;break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        if !runtime(){return Err("OriginOrRuntimeChanged");}
        let mut result=json!({"schema":"nyades-private-optical-reference-capture/v3",
          "status":"PhysicalProbeEndedUnpaired","stop_sent":true,"withdrawal_observed":withdrawn,
          "capture_run":crate::optical_acceptance::probe::hex(&run),
          "standing_basis_sha256":crate::optical_acceptance::probe::hex(&basis),
          "capture_binding_sha256":crate::optical_acceptance::probe::hex(&binding),
          "physical_reference_sha256":crate::optical_acceptance::probe::hex(&ticket.reference_identity()),
          "side":if request.side.is_left(){"left"}else{"right"},
          "virtual_serial":request.side.virtual_serial(),"universe":initial.universe.to_string(),
          "phase":"steamvr_only_geometry_probe","source":"real_optical_reference_only","qualified":false,
          "ready_for_game":false,"calibrate_fbt":false,"d3_opened":false,"loaded_openvr":true,"sent":sends,
          "own_echo_observed_unpaired":echoes,"requested_prediction_s":0.0,"source_hardware_qpc_ns":null,
          "applied_means_driver_submitted_not_steamvr_or_game_acknowledged":true,
          "driver_sha256":crate::optical_acceptance::probe::hex(&actual),"local_motion_included":request.local_motion});
        #[cfg(feature="forearm-bootstrap")]
        {
            // Fixed slots chosen before the first send. Never pair dynamic
            // points or cherry-pick convenient dwell times after the run.
            let context=crate::forearm_space::Context{universe:initial.universe,basis_digest:basis,
                side:if request.side.is_left(){1}else{2},driver_digest:actual};
            match super::forearm_bootstrap::windows(&checks,context,withdrawn) {
                Err(reason)=>result["bootstrap_auto_check"]=json!(reason),
                Ok(windows)=>{
                    use crate::forearm_witness::{Witness,Session,LEFT,RIGHT};
                    let session=Session{context,server_creation:server.created().ok_or("RuntimeIdentityUnavailable")?,
                        origin:u64::from_le_bytes(basis[..8].try_into().map_err(|_|"OriginFingerprintUnavailable")?),
                        serial:if request.side.is_left(){LEFT}else{RIGHT}};
                    let witness=Witness{session,run,completed_qpc:space_qpc_ns().ok_or("ClockUnavailable")?,windows};
                    let signed=witness.seal(|b|ticket.sign_mapping(b)).ok_or("ForearmWitnessSigningFailed")?;
                    result["bootstrap_auto_check"]=json!("SameSerialWriterGeometryWitnessOnly");
                    let recorded=crate::forearm_identity::record_witness(&signed).is_some();
                    result["signed_forearm_witness_staged"]=json!(recorded);
                    if request.local_motion{result["signed_forearm_witness"]=json!(crate::optical_acceptance::probe::hex(&signed));}
                }
            }
        }
        if request.local_motion{result["local_motion"]=json!(raw);}
        Ok(result)
    }

    #[cfg(any(feature="private-optical-acceptance",feature="steamvr-forearm"))]
    #[cfg(feature="steamvr-forearm")]
    pub(super) fn current_forearm_runtime()->Option<(u32,u64)>{
        let server=running_server()?;
        let _files=verify_acceptance_files()?;
        Some((server.1,server.created()?))
    }

    #[cfg(feature="steamvr-forearm")]
    pub(super) fn check_forearm(left:bool)->Result<&'static str,&'static str>{
        use super::native::Runtime as _;
        if vrchat_is_running()!=Some(false){return Err("VRChatRunningOrUnproven");}
        let server=running_server().ok_or("RuntimeNotRunningInSupportedSession")?;
        let _files=verify_acceptance_files().ok_or("ValveRuntimePinMismatch")?;
        let shared=Shared::new(Fault::Starting);
        let source=Runtime.attach(&server,&shared).map_err(|_|"BackgroundOpenVRUnavailable")?;
        let mut baseline=None;
        for _ in 0..8{
            if !server.alive() || !source.active.owns() || vrchat_is_running()!=Some(false){return Err("OriginOrRuntimeChanged");}
            let proof=source.tables.auto_check(left)?;
            let baseline=baseline.get_or_insert((proof.0,proof.1));
            if *baseline!=(proof.0,proof.1){return Err("OriginOrRuntimeChanged");}
            if proof.2{return Err("UnexpectedPoseWithoutProbeAuthority");}
            std::thread::sleep(Duration::from_millis(32));
        }
        if !server.alive() || !source.active.owns() || vrchat_is_running()!=Some(false){return Err("OriginOrRuntimeChanged");}
        Ok("OwnForearmVisibleInvalid; waiting for independently paired writer-space receipts")
    }

    #[cfg(any(feature="private-optical-acceptance",feature="steamvr-forearm"))]
    pub(super) fn inspection() -> &'static str {
        if vrchat_is_running()!=Some(false){return "VRChatRunningOrUnproven";}
        let Some(_server)=running_server() else{return "RuntimeNotRunningInSupportedSession";};
        if verify_acceptance_files().is_none(){return "ValveRuntimePinMismatch";}
        "SameSessionRuntimeReadyNotLoaded"
    }

    #[cfg(feature="private-optical-acceptance")]
    pub(super) fn observe(request: &crate::optical_acceptance::Request)
      -> Result<Vec<Result<crate::optical_acceptance::Frame,crate::optical_acceptance::FrameFault>>, &'static str> {
        use crate::optical_acceptance::FrameFault;
        use super::native::Runtime as _;
        if vrchat_is_running()!=Some(false){return Err("VRChatRunningOrUnproven");}
        let server=running_server().ok_or("RuntimeNotRunningInSupportedSession")?;
        // The Windows runtime, its server process and loader resources stay pinned.
        let _files=verify_acceptance_files().ok_or("ValveRuntimePinMismatch")?;
        let shared=Shared::new(Fault::Starting);
        let source=Runtime.attach(&server,&shared).map_err(|e|match e {
            Fault::Starting=>"RuntimeNotReady",Fault::Changed=>"OriginOrRuntimeChanged",_=>"BackgroundOpenVRUnavailable",
        })?;
        let mut samples=Vec::new();
        let mut definition=None;
        let mut highwater=0;
        for _ in 0..12 {
            if !server.alive() || !source.active.owns() || vrchat_is_running()!=Some(false) {
                return Err("OriginOrRuntimeChanged");
            }
            let frame=source.tables.trial(request,space_qpc_ns);
            if !source.active.owns() || !server.alive() || vrchat_is_running()!=Some(false) {
                return Err("OriginOrRuntimeChanged");
            }
            if matches!(frame,Err(FrameFault::Origin)){
                return Err("OriginOrRuntimeChanged");
            }
            if let Ok(ref f)=frame {
                let key=(f.universe,f.basis_identity);
                if definition.is_some_and(|v|v!=key) || f.read_started_qpc_ns<=highwater {
                    return Err("OriginOrClockChanged");
                }
                definition=Some(key);
                highwater=f.read_finished_qpc_ns;
            }
            samples.push(frame);
            std::thread::sleep(Duration::from_millis(32));
        }
        if vrchat_is_running()!=Some(false) || !source.active.owns() || !server.alive() {
            return Err("OriginOrRuntimeChanged");
        }
        Ok(samples)
    }

    pub(super) struct Runtime;
    impl native::Runtime for Runtime {
        type Server = Process;
        type Source = WorkerSource;

        fn find(&mut self) -> Option<Process> {
            running_server()
        }

        fn attach(&mut self, server: &Process, shared: &Shared) -> Result<WorkerSource, Fault> {
            if shared.done() || !server.alive() {
                return Err(Fault::Changed);
            }
            let drive = wide(r"C:\");
            // SAFETY: a NUL-terminated constant. No search of arbitrary directories.
            if unsafe { GetDriveTypeW(drive.as_ptr()) } != DRIVE_FIXED
                || !plain_file(API)
                || !plain_file(VRCLIENT)
                || !plain_file(SERVER)
            {
                return Err(Fault::Failed);
            }
            let path = wide(API);
            // Refuse to interfere with another module's process-global OpenVR state.
            // SAFETY: a NUL-terminated absolute path with no temporary strings.
            if unsafe { GetModuleHandleW(path.as_ptr()) } != 0 {
                return Err(Fault::Failed);
            }
            let _api_file = fs::OpenOptions::new()
                .read(true)
                .share_mode(1)
                .open(API)
                .map_err(|_| Fault::Failed)?;
            let _client_file = fs::OpenOptions::new()
                .read(true)
                .share_mode(1)
                .open(VRCLIENT)
                .map_err(|_| Fault::Failed)?;
            if shared.done() || !server.alive() {
                return Err(Fault::Changed);
            }
            // SAFETY: fixed, local, non-reparse Steam path. Dependencies are
            // restricted to the DLL's own directory and Windows System32.
            let module = unsafe { LoadLibraryExW(path.as_ptr(), std::ptr::null_mut(), LOAD_SAFE) };
            if module == 0 {
                return Err(Fault::Failed);
            }
            let module = Module(module);
            macro_rules! function {
                ($name:literal, $kind:ty) => {{
                    // SAFETY: validated absolute Valve module, exact named ABI
                    // export, pointer checked before conversion to its C type.
                    let p = unsafe { GetProcAddress(module.0, $name.as_ptr()) };
                    if p.is_null() {
                        return Err(Fault::Failed);
                    }
                    unsafe { transmute::<*const c_void, $kind>(p) }
                }};
            }
            let init = function!(b"VR_InitInternal2\0", Init);
            let get_interface = function!(b"VR_GetGenericInterface\0", Interface);
            let valid = function!(b"VR_IsInterfaceVersionValid\0", Valid);
            let runtime_path = function!(b"VR_GetRuntimePath\0", RuntimePath);
            let shutdown = function!(b"VR_ShutdownInternal\0", Shutdown);
            let get_token = function!(b"VR_GetInitToken\0", GetToken);
            let mut path = [0u8; 512];
            let mut n = 0;
            // Do not let OpenVR's runtime-path registry redirect us to a different
            // DLL tree; a legitimate nonstandard installation fails closed.
            // SAFETY: native function writes at most the explicit byte count.
            if unsafe { runtime_path(path.as_mut_ptr(), path.len() as u32, &mut n) } != 1
                || !path
                    .get(..n as usize)
                    .and_then(|b| b.strip_suffix(&[0]))
                    .and_then(|b| std::str::from_utf8(b).ok())
                    .is_some_and(|p| {
                        p.replace('/', "\\")
                            .trim_end_matches('\\')
                            .eq_ignore_ascii_case(ROOT)
                    })
            {
                return Err(Fault::Failed);
            }
            if shared.done() || !server.alive() {
                return Err(Fault::Changed);
            }
            // SAFETY: documented background role cannot start SteamVR. Nothing
            // runs via shell, start/update, manifest, input write or driver APIs.
            let mut error = -1;
            let token = unsafe { init(&mut error, VR_APPLICATION_BACKGROUND, std::ptr::null()) };
            if error == VR_NO_SERVER_FOR_BACKGROUND {
                return Err(Fault::Starting);
            }
            if error != 0 || token == 0 {
                return Err(Fault::Failed);
            }
            let active = Active {
                _module: module,
                shutdown,
                get_token,
                token,
            };
            if shared.done() || !server.alive() || !active.owns() {
                return Err(Fault::Changed);
            }
            // SAFETY: both names are fixed NUL-terminated Valve API names,
            // checked only after a successful owned initialization.
            if unsafe { valid(b"IVRSystem_026\0".as_ptr()) } != 1 {
                return Err(Fault::Failed);
            }
            error = -1;
            let raw = unsafe { get_interface(b"FnTable:IVRSystem_026\0".as_ptr(), &mut error) };
            if error != 0 || raw.is_null() || !raw.is_aligned() {
                return Err(Fault::Failed);
            }
            // SAFETY: exact checked FnTable version, not IVRSystem C++ pointer.
            let tables = Tables::from_prefix(unsafe { &*raw })?;
            Ok(WorkerSource {
                active,
                tables,
                tracker: Tracker::default(),
            })
        }
    }
}

#[cfg(test)]
#[allow(dead_code)] // Only consumed by the independent C ABI harness.
pub(crate) struct SimAbi {
    tables: Tables,
    tracker: Tracker,
}
#[cfg(test)]
#[allow(dead_code)]
impl SimAbi {
    /// The nonnull pointer must describe the full IVRSystem_026 prefix with
    /// valid C-ABI thunks, whose code remains available for this fixture.
    pub(crate) unsafe fn new(prefix: *const std::ffi::c_void) -> Result<Self, Fault> {
        // SAFETY: this adapter forwards the same fixture contract.
        unsafe { Self::new_versioned(prefix, c"IVRSystem_026") }
    }

    pub(crate) unsafe fn new_versioned(
        prefix: *const std::ffi::c_void,
        version: &std::ffi::CStr,
    ) -> Result<Self, Fault> {
        if version != c"IVRSystem_026" {
            return Err(Fault::Failed);
        }
        let raw = prefix.cast::<FunctionTable>();
        if raw.is_null() || !raw.is_aligned() {
            return Err(Fault::Failed);
        }
        // SAFETY: fixture's table validity and lifetime are the caller's contract.
        let tables = Tables::from_prefix(unsafe { &*raw })?;
        Ok(Self {
            tables,
            tracker: Tracker::default(),
        })
    }

    pub(crate) fn latest(&mut self, left: bool, at: Instant) -> Result<Pose, Fault> {
        self.tracker.read(self.tables, left, at)
    }

    // Test seam only; production callers cannot select fixture poses or clocks.
    pub(crate) fn latest_with_space(
        &mut self, left: bool, at: Instant, qpc: impl FnMut() -> Option<u64>,
    ) -> Result<(Pose, Option<RawSpace>), Fault> {
        let s = self.tracker.read_with_qpc(self.tables, left, at, qpc)?;
        Ok((s.standing, s.raw))
    }
}

#[cfg(all(windows,target_arch="x86_64",feature="steamvr-forearm",not(any(test,feature="study"))))]
pub(crate) fn current_forearm_runtime()->Option<(u32,u64)>{win::current_forearm_runtime()}
#[cfg(all(windows,target_arch="x86_64",feature="forearm-bootstrap",not(any(test,feature="study"))))]
pub(crate) fn exact_forearm_peer(pid:u32,path:&std::path::Path)->bool{win::verified_forearm_peer(pid,path)}

#[cfg(all(windows,target_arch="x86_64",feature="steamvr-forearm",not(any(test,feature="study"))))]
pub(crate) fn forearm_auto_check(left:bool)->Result<&'static str,&'static str>{win::check_forearm(left)}

#[cfg(all(windows,target_arch="x86_64",feature="private-optical-acceptance",not(any(test,feature="study"))))]
pub(crate) fn acceptance_preflight() -> &'static str { win::inspection() }

#[cfg(all(windows,target_arch="x86_64",feature="private-optical-acceptance",not(any(test,feature="study"))))]
pub(crate) fn acceptance_observe(request:&crate::optical_acceptance::Request)
 -> Result<Vec<Result<crate::optical_acceptance::Frame,crate::optical_acceptance::FrameFault>>,&'static str>{
    win::observe(request)
}

#[cfg(all(windows,target_arch="x86_64",feature="private-reference-probe",not(any(test,feature="study"))))]
pub(crate) fn acceptance_probe(request:&crate::optical_acceptance::Request,credential:&std::path::Path,dll:&std::path::Path,sha:&str)
 -> Result<serde_json::Value,&'static str>{win::probe(request,credential,dll,sha)}

#[cfg(all(test,feature="private-optical-acceptance"))]
impl SimAbi {
    pub(crate) fn trial_reference(&self, request:&crate::optical_acceptance::Request,
        qpc:impl Fn()->Option<u64>)->Result<crate::optical_acceptance::Frame,crate::optical_acceptance::FrameFault>{
        self.tables.trial(request,qpc)
    }
}
