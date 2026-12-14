//! Foreground-only Auto Elbow. Pose is a locally drawn model, never a tracker.
//! The rendering fixture has the same mailbox and lease but cannot attach VR or D3.
use super::*;
use crate::{
    diagnostics::{Operation as Op, Outcome as Out, Subsystem, record},
    elbow::{
        self, Ingest, Preview,
        temporal::{self, Frame, Tracker},
    },
    vr_source::{Client, Fault, Pose},
    watch::arm_api::{ArmPhase, ArmRequest, MAX_AGE},
};
use Font::{Regular as R, Semibold as B};

#[cfg(feature = "vr-dashboard")]
#[derive(Default)]
pub(super) struct Example {
    active: bool,
    angle: usize,
    left:bool,
    since:Option<Instant>,
    elapsed:Duration,
    cache: Option<((u32,u32,u32), Vec<u8>)>,
}
#[cfg(feature = "vr-dashboard")]
const EXAMPLE: Rect = Rect::new(722., 594., 200., 40.);
#[cfg(feature = "vr-dashboard")]
const ANGLES: [Rect; 3] = [
    Rect::new(341., 594., 110., 40.),
    Rect::new(462., 594., 110., 40.),
    Rect::new(583., 594., 110., 40.),
];

#[cfg(feature = "vr-dashboard")]
impl Auto {
    pub(super) fn example_entry(&mut self, cv:&mut Canvas, p:Paint, i:InputState, focused:bool) {
        let r = EXAMPLE_ENTRY;
        let hit = self.hit(r, i, focused, 12, 0);
        if draw_btn(cv,p,r,"3D example",true,false,i) && hit {
            self.press=None;
            self.open=true;
            self.start_example(i.now,p.still);
        }
    }
    fn start_example(&mut self, now:Instant, still:bool) {
        self.example=Example{active:true,left:self.left.unwrap_or(false),since:(!still).then_some(now),..Example::default()};
        self.press=None;
    }
    pub(super) fn exit_example(&mut self) -> bool {
        if !self.example.active{return false;}
        self.example=Example::default();
        self.press=None;
        true
    }
    pub(super) fn example_playing(&self)->bool {
        self.open && self.example.active && self.example.since.is_some()
    }
    fn show_example(&mut self, cv:&mut Canvas, p:Paint, i:InputState, keys:[bool;4],buttons:[bool;8]) -> bool {
        if self.blocks() || !cfg!(dashboard_native) {
            self.example=Example::default();
            return false;
        }
        let hit=self.hit(EXAMPLE,i,keys[0],8,0);
        let label=if self.example.active {"Close example"} else {"3D example"};
        if draw_btn(cv,p,EXAMPLE,label,true,false,i) && hit && !self.exit_example() {
            self.start_example(i.now,p.still);
        }
        if !self.example.active {return false;}
        // This is a separate screen. No live action, hand or variant control
        // is drawn, registered for tab navigation, or mutated by this example.
        cv.text(B,24.,42.,123.,p.fg,"3D example");
        cv.text(R,14.,43.,160.,p.muted,"No watch, SteamVR or wrist calibration needed.");
        cv.text(B,14.,43.,182.,p.accent,"Demo only. No pose is sent to the game.");
        cv.text(B,14.,366.,144.,p.fg,"Demo hand");
        for (index,r) in [LEFT,RIGHT].into_iter().enumerate() {
            let hit=self.hit(r,i,buttons[index],13+index as u8,0);
            let name=if index==0 {"Left"} else {"Right"};
            if draw_btn(cv,p,r,name,self.example.left==(index==0),false,i) && hit {
                self.example.left=index==0;
            }
        }
        let play=self.hit(START,i,buttons[2],15,0);
        let label=if self.example.since.is_some() {"Pause"} else {"Play"};
        if draw_btn(cv,p,START,label,false,false,i) && play {
            if let Some(start)=self.example.since.take() {
                self.example.elapsed+=i.now.saturating_duration_since(start);
            } else {
                self.example.since=Some(i.now);
            }
        }
        for (index,(r,label)) in ANGLES.into_iter().zip(["3/4","Front","Top"]).enumerate(){
            let hit=self.hit(r,i,keys[1+index],9+index as u8,0);
            if draw_btn(cv,p,r,label,index==self.example.angle,false,i) && hit {
                self.example.angle=index;
                self.press=None;
            }
        }
        let back=self.hit(BACK,i,buttons[3],16,0);
        if draw_btn(cv,p,BACK,"Back",false,false,i) && back {
            self.exit_example();self.open=false;return true;
        }
        let elapsed=self.example.elapsed+self.example.since.map(|s|i.now.saturating_duration_since(s)).unwrap_or_default();
        let tick=((elapsed.as_millis()/80)%60) as u32;
        let key=(u32::from(!self.example.left),self.example.angle as u32,tick);
        if self.example.cache.as_ref().is_none_or(|(k,_)|*k!=key){
            self.example.cache=crate::vr_dashboard::teaching_image(key.0,key.1,key.2).map(|image|(key,image));
            if self.example.cache.is_none(){self.example.since=None;}
        }
        cv.surface(Rect::new(40.,206.,882.,358.),p.panel,p.line);
        cv.text(B,20.,60.,225.,p.fg,"One controller path, two possible elbows");
        cv.text(R,14.,60.,256.,p.muted,"Both cyan points move together. Compare the elbows: they stay 18.6 cm apart.");
        if let Some((_,image))=&self.example.cache {
            cv.blit_bgra(Rect::new(56.,286.,850.,223.),1700,446,image);
        } else {
            cv.text(B,18.,62.,349.,p.warn,"Example unavailable. Close it to return to the controls.");
        }
        cv.text(R,14.,60.,523.,p.fg,"A and B are two possible poses, not tracking modes. Mirroring this example does not change your live hand.");
        cv.text(B,15.,224.,604.,p.muted,"Camera");
        true
    }
}
#[cfg(feature = "vr-dashboard")]
pub(super) const EXAMPLE_ENTRY:Rect=Rect::new(659.,303.,227.,60.);

pub(super) const OPEN: Rect = Rect::new(486., 606., 192., 38.);
const LEFT: Rect = Rect::new(494., 132., 94., 42.);
const RIGHT: Rect = Rect::new(602., 132., 94., 42.);
const START: Rect = Rect::new(722., 132., 200., 42.);
const RETRY: Rect = Rect::new(88., 476., 224., 52.);

/// The rendered command is distinct from the latest eligibility. A command
/// captured on pointer-down cannot switch meaning under a held pointer or key.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum PreviewControl {
    #[default]
    Disabled,
    Start { session: u64, link: u64, left: bool, retry: bool, generation: u64 },
    Stop(u64),
    Closing,
}
impl PreviewControl {
    fn rect(self) -> Option<Rect> {
        match self {
            Self::Start { retry: true, .. } => Some(RETRY),
            Self::Start { .. } | Self::Stop(_) => Some(START),
            _ => None,
        }
    }
}
const BACK: Rect = Rect::new(39., 594., 154., 40.);
#[cfg(feature = "vr-dashboard")]
const DASH: Rect = Rect::new(437., 181., 179., 24.);
const MODES: [Rect; 3] = [
    Rect::new(42., 181., 123., 24.),
    Rect::new(171., 181., 123., 24.),
    Rect::new(300., 181., 123., 24.),
];
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Variant {
    Baseline,
    Torso,
    #[default]
    Hybrid,
}
impl Variant {
    const ALL: [Self; 3] = [Self::Baseline, Self::Torso, Self::Hybrid];
    fn label(self) -> &'static str {
        match self {
            Self::Baseline => "Controller",
            Self::Torso => "+ Waist",
            Self::Hybrid => "+ D3",
        }
    }
    fn select(self, f: Frame) -> Option<Preview> {
        match self {
            Self::Baseline => f.baseline,
            Self::Torso => f.torso,
            Self::Hybrid => f.hybrid,
        }
    }
}

#[derive(Default, Copy, Clone, PartialEq, Eq)]
enum Stage {
    #[default]
    Idle,
    Optical(Fault),
    Pending,
    Waiting,
    Ik,
    Range,
    Gap,
    Outside,
    Closing,
    Done,
    Paused,
    Unverified,
}
#[derive(Default)]
pub(crate) struct Auto {
    pub(crate) open: bool,
    #[cfg(all(windows,feature="steamvr-forearm"))]
    forearm: crate::forearm_output::Worker,
    #[cfg(all(windows,feature="steamvr-forearm"))]
    forearm_estimate: crate::forearm_tracking::Approximation,
    #[cfg(all(windows,feature="steamvr-forearm"))]
    forearm_status: Option<&'static str>,
    #[cfg(all(windows,feature="steamvr-forearm"))]
    forearm_requested: Option<Instant>,
    #[cfg(all(windows,feature="steamvr-forearm"))]
    forearm_highwater: u64,
    #[cfg(all(windows,feature="steamvr-forearm"))]
    forearm_scope: Option<(u64,u64)>,
    #[cfg(all(windows,feature="steamvr-forearm",not(test)))]
    forearm_check: Option<std::sync::mpsc::Receiver<&'static str>>,
    #[cfg(all(windows,feature="steamvr-forearm",not(test)))]
    forearm_check_label: Option<&'static str>,
    #[cfg(feature = "vr-dashboard")]
    example: Example,
    left: Option<bool>,
    press: Option<(u8, u64)>,
    shown: PreviewControl,
    press_control: Option<PreviewControl>,
    stage: Stage,
    message: Option<&'static str>,
    owner: u64,
    link: u64,
    optical: u64,
    // Preserve the authorized epoch while rejecting samples captured
    // before an observed loss, even inside their ordinary freshness TTL.
    lost_at: Option<Instant>,
    arm_optical: bool,
    pending: Option<PreviewGrant>,
    generation: u64,
    client: Option<Client>,
    #[cfg(test)]
    pub(crate) sim: Option<crate::vr_source::SimFeed>,
    reader: Option<ArmRequest>,
    received: Option<Instant>,
    gaps: u64,
    model: Tracker,
    variant: Variant,
    views: Option<Frame>,
    pub(crate) frame: Option<Preview>,
    #[cfg(test)]
    pub(crate) sim_waist: Option<temporal::Waist>,
}

fn event(op: Op, out: Out) {
    record(Subsystem::AutoElbow, op, out);
}
fn read_time(t: Instant) -> Instant {
    #[cfg(not(test))]
    {
        std::cmp::max(t, Instant::now())
    }
    #[cfg(test)]
    {
        t
    }
}

impl Auto {
    pub(crate) fn dirty(&self) -> bool {
        self.reader.is_some() || self.client.is_some() || self.pending.is_some() || self.arm_optical
    }
    #[cfg(test)]
    pub(crate) fn pending_grant(&self) -> Option<PreviewGrant> {
        self.pending
    }
    pub(super) fn blocks(&self) -> bool {
        self.dirty() || self.stage == Stage::Unverified
    }
    fn update(&mut self, stage: Stage) {
        use Stage::*;
        if self.stage == stage {
            return;
        }
        self.stage = stage;
        let (op, out) = match stage {
            Idle => return,
            Optical(Fault::Starting) => (Op::SteamVR, Out::Pending),
            Optical(Fault::Missing) => (Op::SteamVR, Out::Unavailable),
            Optical(Fault::Head) => (Op::HeadPose, Out::Unavailable),
            Optical(Fault::Hand) => (Op::ControllerPose, Out::Unavailable),
            Optical(_) => (Op::SteamVR, Out::Failed),
            Pending => (Op::SteamVR, Out::Ok),
            Waiting => (Op::WatchStream, Out::Pending),
            Ik => (Op::IkPreview, Out::Ok),
            Range => (Op::ElbowRange, Out::Ok),
            Outside => (Op::IkPreview, Out::Unavailable),
            Gap => (Op::WatchStream, Out::Invalid),
            Closing => (Op::Stop, Out::Started),
            Done => (Op::Stop, Out::Acknowledged),
            Paused => (Op::Preview, Out::Cancelled),
            Unverified => (Op::Stop, Out::Unverified),
        };
        event(op, out);
    }
    fn waist_unavailable(&self) -> bool {
        self.variant == Variant::Torso
            && self.frame.is_none()
            && matches!(self.stage, Stage::Idle | Stage::Paused | Stage::Done
                | Stage::Optical(_) | Stage::Ik | Stage::Range | Stage::Outside)
    }
    pub(crate) fn status(&self) -> &'static str {
        if self.waist_unavailable() {
            return "Waist input unavailable";
        }
        match self.stage {
            Stage::Idle => "Local preview",
            Stage::Optical(Fault::Missing) => "Waiting for SteamVR",
            Stage::Optical(Fault::Head) => "Waiting for the headset",
            Stage::Optical(Fault::Hand) => "Waiting for the controller",
            Stage::Optical(_) => "Reading SteamVR",
            Stage::Pending | Stage::Waiting => "Waiting for D3",
            Stage::Ik => "Estimated elbow",
            Stage::Range => "Possible range with D3",
            Stage::Outside => "Outside the arm model",
            Stage::Gap => "Waiting for fresh pairs",
            Stage::Closing => "Stopping both sensors",
            Stage::Paused => "Preview paused",
            Stage::Done => "Both sensors stopped",
            Stage::Unverified => "Stop not verified",
        }
    }

    fn target(&self, snap: &AppSnapshot) -> Result<(u64, u64), &'static str> {
        if self.blocks() {
            return Err("Check sensor status first.");
        }
        // A waist view cannot authorize a substitute controller-only capture.
        // A view change alone must never reassign or open a tracker.
        match self.variant {
            Variant::Torso => return Err("No verified waist input. Choose Controller."),
            Variant::Baseline => return Ok((0, 0)),
            Variant::Hybrid => {}
        }
        let w = snap.watch.link.contact_target()?;
        if w.layout_session == 0 || w.motion_link == 0 || !w.motion.can_start() {
            return Err("Both motion sensors must be available on this D3.");
        }
        Ok((w.layout_session, w.motion_link))
    }
    fn begin(&mut self, owner: u64, link: u64) {
        if self.left.is_none() || self.blocks() || !self.open {
            return;
        }
        use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let Ok(next) = NEXT.fetch_update(Relaxed, Relaxed, |n| n.checked_add(1)) else { return };
        self.generation = next;
        self.owner = owner;
        self.link = link;
        self.optical = 0;
        self.lost_at = None;
        self.gaps = 0;
        self.received = None;
        self.message = None;
        self.model.reset();
        self.views = None;
        self.frame = None;
        // The click does not attach anything. Win32 checks the current HWND
        // again *after* drawing before granting this one-shot request.
        self.arm_optical = true;
        self.update(Stage::Optical(Fault::Starting));
    }
    fn attach_optical(&mut self) {
        if !self.open || !std::mem::take(&mut self.arm_optical) {
            return;
        }
        let Some(left) = self.left else { return };
        event(Op::Start, Out::Started);
        #[cfg(not(test))]
        {
            self.client = Some(Client::start(left));
        }
        #[cfg(test)]
        {
            let _ = left;
            let (c, f) = Client::simulated();
            self.client = Some(c);
            self.sim = Some(f);
        }
    }
    // Clear every representation at the same boundary. Keeping the client
    // alive for a recoverable optical outage does not keep its pose alive.
    fn clear_pose(&mut self) {
        #[cfg(feature = "vr-dashboard")]
        crate::vr_dashboard::offer(None);
        #[cfg(all(windows,target_arch="x86_64",feature="elbow-diagnostic-transport"))]
        crate::elbow_diagnostic::offer(None);
        self.frame = None;
        self.views = None;
        self.model.reset();
        #[cfg(test)]
        {
            self.sim_waist = None;
        }
        self.received = None;
    }
    fn withdraw(&mut self) {
        #[cfg(all(windows,feature="steamvr-forearm"))]
        {self.forearm_invalidate(None);self.forearm_requested=None;}
        self.clear_pose();
        self.arm_optical = false;
        self.pending = None;
        self.press_control = None;
        if let Some(mut c) = self.client.take() {
            c.stop();
        }
        self.press = None;
    }
    fn stop(&mut self, why: &'static str) {
        #[cfg(all(feature = "arm-calibration", not(test)))]
        crate::diagnostics::forensics::preview_stop(why, self.left);
        self.press = None;
        if !self.dirty() || self.stage == Stage::Closing {
            return;
        }
        self.withdraw();
        self.message = Some(why);
        if let Some(r) = &self.reader {
            r.stop();
            self.update(Stage::Closing);
        } else {
            self.update(Stage::Paused);
        }
    }
    pub(super) fn cancel(&mut self) {
        #[cfg(feature="vr-dashboard")]
        if let Some(s)=self.example.since.take() {
            self.example.elapsed+=Instant::now().saturating_duration_since(s);
        }
        self.press_control = None;
        self.press = None;
        self.stop("Preview left the foreground. Start again to resume.");
    }
    fn finish(&mut self, stage: Stage) {
        self.withdraw();
        self.reader = None;
        self.update(stage);
    }
    fn terminal(&mut self, now: Instant) -> bool {
        let Some(r) = &self.reader else { return false };
        let v = r.view(now);
        match v.phase {
            ArmPhase::Stopped
                if v.session == self.owner
                    && v.stop_ack == [true; 2]
                    && (v.clean_stop || v.stop_detail.closed) =>
            {
                // clean_stop also tracks whether the *stream* was healthy.
                // A faulty stream can still have two verified replies + tail.
                if !v.clean_stop {
                    self.message =
                        Some("The sensor stream ended early. The preview has been cleared.");
                }
                self.finish(Stage::Done);
            }
            ArmPhase::Stopped
                if v.session == self.owner
                    && v.stop_detail.closed
                    && v.stop_detail
                        .sensors
                        .iter()
                        .zip(v.stop_ack)
                        .all(|(lane, ack)| !lane.required || ack) =>
            {
                self.message = Some("The incomplete sensor start was cancelled.");
                self.finish(Stage::Paused);
            }
            ArmPhase::Unavailable
                if v.start_ack == [false; 2]
                    && !v.stop_detail.sensors.iter().any(|s| s.required) =>
            {
                self.message = Some("The watch could not start both sensors.");
                self.finish(Stage::Paused);
            }
            ArmPhase::Unverified | ArmPhase::Unavailable | ArmPhase::Stopped => {
                self.message =
                    Some("Check the watch and reconnect before starting another stream.");
                self.finish(Stage::Unverified);
            }
            ArmPhase::Stopping | ArmPhase::Tail => {
                if self.stage != Stage::Closing {
                    self.stop("The watch is closing its sensor stream.");
                }
            }
            _ => return false,
        }
        true
    }
    pub(super) fn sync(&mut self, snap: &AppSnapshot) {
        let w = snap.watch.link.connected();
        if self.dirty()
            && self.owner != 0
            && !w.is_some_and(|w| {
                w.layout_session == self.owner && w.motion_link == self.link
                    && (self.pending.is_none() || w.motion.can_start())
            })
        {
            let streaming = self.reader.is_some();
            self.stop("The D3 connection changed. Start again to resume.");
            if (streaming && !self.terminal(Instant::now())) || self.stage == Stage::Closing {
                self.finish(Stage::Unverified);
            }
        }
        if self.stage == Stage::Closing {
            self.terminal(Instant::now());
        }
        if self.stage == Stage::Unverified
            && w.is_some_and(|w| {
                w.layout_session != 0
                    && w.layout_session != self.owner
                    && w.motion_link > self.link
                    && w.contact_device == crate::watch::contact_gate::ContactDevice::CurrentD3
            })
        {
            self.message = Some("New watch connection. The old stream was not verified.");
            self.finish(Stage::Paused);
        }
    }
    fn optical(&self, now: Instant) -> Result<Pose, Fault> {
        let c = self.client.as_ref().ok_or(Fault::Off)?;
        let p = c.latest(read_time(now))?;
        if !elbow::usable(read_time(now), p) {
            return Err(Fault::Stale);
        }
        if self.optical != 0 && self.optical != p.epoch {
            return Err(Fault::Changed);
        }
        Ok(p)
    }
    fn select_variant(&mut self, v: Variant) {
        if v != Variant::Hybrid && self.owner != 0 && self.dirty() {
            if self.reader.is_some() {
                // A Start may already be on the wire. Cancel the worker lease,
                // clear every view, and retain ownership until both Stops settle.
                self.stop("Changed view. Waiting for the watch to stop.");
            } else {
                // No radio checkout yet. Keep only the authorized optical client.
                // Returning to + D3 cannot resurrect this attempt.
                self.pending = None;
                self.owner = 0;
                self.link = 0;
                self.clear_pose();
                self.update(Stage::Optical(Fault::Starting));
            }
        }
        self.variant = v;
        self.frame = self.views.and_then(|f| v.select(f));
    }
    fn leaving_watch(&self) -> bool {
        self.variant != Variant::Hybrid || matches!(self.press, Some((4 | 5 | 18, _)))
            || matches!(self.press_control, Some(PreviewControl::Stop(_)))
    }
    fn input_lost(&mut self, f: Fault) {
        let op = match f {
            Fault::Head => Op::HeadPose,
            Fault::Hand => Op::ControllerPose,
            _ => Op::SteamVR,
        };
        let how = match f {
            Fault::Stale => Out::Timeout,
            Fault::Changed | Fault::Missing | Fault::Off => Out::Disconnected,
            _ => Out::Unavailable,
        };
        event(op, how);
        self.stop(f.label());
    }
    fn poll(&mut self, now: Instant, snap: &AppSnapshot, can_dispatch_arm: bool) -> UiAction {
        if self.client.is_none() || self.stage == Stage::Closing {
            return UiAction::None;
        }
        let pose = match self.optical(now) {
            Ok(p) if self.lost_at.is_some_and(|lost| p.at <= lost) => {
                self.clear_pose();
                self.update(Stage::Optical(Fault::Starting));
                return UiAction::None;
            }
            Ok(p) => p,
            Err(f @ (Fault::Missing | Fault::Starting | Fault::Head | Fault::Hand))
                if self.reader.is_none() && self.pending.is_none() =>
            {
                if self.optical != 0 {
                    self.lost_at = Some(read_time(now));
                }
                self.clear_pose();
                self.update(Stage::Optical(f));
                return UiAction::None;
            }
            Err(f) => {
                self.input_lost(f);
                return UiAction::None;
            }
        };
        if self.owner == 0 {
            self.optical = pose.epoch;
            self.render_pose(read_time(now), pose);
            return UiAction::None;
        }
        if self.reader.is_none() {
            // A dashboard click occupies this frame's one action slot.
            // Postpone a new lease, never an input check or cancellation.
            if self.pending.is_some() || !can_dispatch_arm || self.leaving_watch() {
                return UiAction::None;
            }
            if !snap.watch.link.contact_target().is_ok_and(|w| {
                w.layout_session == self.owner && w.motion_link == self.link && w.motion.can_start()
            }) {
                self.stop("D3 is no longer available. Start again when connected.");
                return UiAction::None;
            }
            let ticket = PreviewGrant {
                session: self.owner,
                link: self.link,
                generation: self.generation,
                optical: pose.epoch,
                left: self.left == Some(true),
            };
            self.pending = Some(ticket);
            self.optical = pose.epoch;
            self.update(Stage::Pending);
            return UiAction::PreviewArm(ticket);
        }
        self.stream(read_time(now), pose);
        UiAction::None
    }
    fn stream(&mut self, now: Instant, pose: Pose) {
        self.frame = None;
        self.views = None;
        if self.terminal(now) {
            return;
        }
        let Some(r) = &self.reader else {
            return;
        };
        r.mark_foreground(now);
        // Never render the previous evidence with a pre-drain snapshot if
        // the worker closed this stream during the read.
        let rows = r.drain(now);
        let v = r.view(read_time(now));
        if v.session != self.owner || v.stream == 0 {
            self.stop("The D3 stream changed. Start again to resume.");
            return;
        }
        if v.phase != ArmPhase::Streaming {
            if self.received.is_some() {
                self.stop("The D3 stream stopped.");
            } else {
                self.update(Stage::Waiting);
            }
            return;
        }
        if v.start_ack != [true; 2] {
            self.stop("The watch did not confirm both sensors.");
            return;
        }
        if let Some(p) = rows.last() {
            self.received = Some(p.received);
        }
        if self
            .received
            .is_some_and(|at| now.saturating_duration_since(at) > MAX_AGE)
        {
            event(Op::WatchStream, Out::Timeout);
            self.stop("D3 readings went stale. Start again to resume.");
            return;
        }
        if !v.fresh || self.received.is_none() {
            #[cfg(all(windows,feature="steamvr-forearm"))]
            self.forearm_invalidate(Some("D3 signal lost. Stop and start tracking to resume."));
            self.update(Stage::Gap);
            return;
        }
        let status = if v.gaps != self.gaps {
            self.gaps = v.gaps;
            self.model.mark_gap();
            Ingest::Reset
        } else {
            self.model.ingest(
                now,
                pose,
                self.left == Some(true),
                (v.session, v.stream),
                &rows,
            )
        };
        match status {
            Ingest::Invalid => {
                self.stop("Sensor or tracking origin changed. Start again.");
                return;
            }
            Ingest::Reset => {
                #[cfg(all(windows,feature="steamvr-forearm"))]
                self.forearm_invalidate(Some("D3 signal interrupted. Stop and start tracking to resume."));
                self.update(Stage::Gap);
                return;
            }
            Ingest::Good => {}
        }
        if rows.is_empty() && self.stage == Stage::Gap {
            return;
        }
        self.render_pose(now, pose);
    }
    fn render_pose(&mut self, now: Instant, pose: Pose) {
        // A GenericTracker or a guessed SteamVR role is not waist input.
        // Until an independently verified waist role supplies a stamped
        // sample, the ordinary app explicitly leaves this cue absent.
        #[cfg(not(test))]
        let waist = None;
        #[cfg(test)]
        let waist = self.sim_waist;
        let f = self
            .model
            .advance(now, pose, self.left == Some(true), waist);
        #[cfg(all(feature = "arm-calibration", not(test)))]
        crate::diagnostics::forensics::estimate(f, self.variant as u8, now);
        self.frame = self.variant.select(f);
        self.views = Some(f);
        #[cfg(all(windows,feature="steamvr-forearm"))]
        self.forearm_update(now,&f);
        self.update(match f.hybrid {
            Some(v) if v.hypotheses.is_some() => Stage::Range,
            Some(_) => Stage::Ik,
            None => Stage::Outside,
        });
    }
    #[cfg(all(windows,feature="steamvr-forearm"))]
    fn forearm_invalidate(&mut self, message:Option<&'static str>) {
        if self.forearm_highwater!=0 || message.is_none() {
            self.forearm.stop();
            self.forearm_highwater=0;self.forearm_scope=None;
            self.forearm_estimate=Default::default();
            self.forearm_status=message;
        }
    }
    #[cfg(all(windows,feature="steamvr-forearm"))]
    fn forearm_update(&mut self, now:Instant, f:&Frame) {
        if self.forearm_requested.is_none() && self.forearm_highwater==0 {return;}
        let found=(||{
            if self.variant!=Variant::Hybrid || self.reader.is_none() {return None;}
            let (optical,space)=self.client.as_ref()?.latest_with_space(now).ok()?;
            let binding=space.binding();
            let context=crate::forearm_output::context()?;
            let bits:Vec<_>=space.basis_bits().iter().flat_map(|x|x.to_le_bytes()).collect();
            if binding.universe!=context.universe || (if binding.left{1}else{2})!=context.side ||
                crate::crypto::sha256(&bits).ok()?!=context.basis_digest {return None;}
            if f.diagnostic.pose.is_none_or(|p| p.at!=optical.at || p.epoch!=optical.epoch) ||
                self.forearm_scope.is_some_and(|scope| scope!=(optical.epoch,binding.origin_epoch)){return None;}
            let (start,end)=space.read_window_qpc_ns();
            if self.forearm_highwater!=0 && start==self.forearm_highwater &&
               crate::forearm_tracking::experimental::cue_fresh(f,now) {return Some(None);}
            if self.forearm_highwater!=0 && start<self.forearm_highwater {return None;}
            Some(Some(crate::forearm_output::estimated_sample(&mut self.forearm_estimate,f,now,optical,context,
                binding.origin_epoch,(start,end))?))
        })();
        if let Some(found)=found {
            let Some(frame)=found else {return;};
            if let Some(requested)=self.forearm_requested.take(){
                if now.saturating_duration_since(requested)<std::time::Duration::from_secs(8) && self.forearm.arm(frame){
                    self.forearm_highwater=frame.start;self.forearm_scope=Some((frame.epoch,frame.origin));
                } else {self.forearm_status=Some("Could not arm Estimated Forearm. Run Auto Check before starting.");}
            }else if frame.start>self.forearm_highwater{
                self.forearm_highwater=frame.start;self.forearm.submit(Some(frame));
            }
        }else if self.forearm_highwater!=0{
            self.forearm_invalidate(Some("Estimate withdrawn. Stop and start tracking to resume."));
        }else if self.forearm_requested.is_some_and(|t|now.saturating_duration_since(t)>=std::time::Duration::from_secs(8)){
            self.forearm_requested=None;
            self.forearm_status=Some("No usable estimate yet. Stop and restart tracking to try again.");
        }
    }
    /// Read-only diagnostic view of the estimator.
    #[allow(dead_code)]
    pub(crate) fn diagnostic(&self) -> Option<temporal::Diagnostic> {
        self.views.map(|f| f.diagnostic)
    }
}
impl UiState {
    /// One dispatch gate for the platform loop and the isolated renderer.
    /// Return false if a stale foreground frame must not be presented.
    pub(crate) fn authorize_auto(&mut self, focused: bool) -> bool {
        let a = &mut self.motion.auto;
        if !a.open || !a.dirty() {
            #[cfg(all(windows,target_arch="x86_64",feature="elbow-diagnostic-transport"))]
            crate::elbow_diagnostic::offer(None);
            return true;
        }
        if self.page != Page::Motion || !focused {
            let stale = a.frame.is_some();
            a.cancel();
            return !stale;
        }
        a.attach_optical();
        #[cfg(all(windows,target_arch="x86_64",feature="elbow-diagnostic-transport"))]
        {
            #[cfg(feature="vr-dashboard")]
            let demo=a.example.active;
            #[cfg(not(feature="vr-dashboard"))]
            let demo=false;
            crate::elbow_diagnostic::offer(if self.overlay==Overlay::None && !demo {a.diagnostic()} else {None});
        }
        true
    }
    pub(crate) fn connect_auto(
        &mut self,
        ticket: PreviewGrant,
        now: Instant,
        start: impl FnOnce(u64) -> Result<ArmRequest, &'static str>,
    ) {
        let a = &mut self.motion.auto;
        // A delayed or duplicate reply must not consume a later checkout,
        // even on the same watch session, role, optical epoch and hand.
        if a.pending != Some(ticket) {
            return;
        }
        if self.page != Page::Motion || self.overlay != Overlay::None
            || !a.open || a.leaving_watch() || a.stage != Stage::Pending
            || a.owner == 0 || a.owner != ticket.session || a.link != ticket.link
            || a.generation != ticket.generation || a.optical != ticket.optical
            || a.left != Some(ticket.left) || a.reader.is_some()
        {
            a.stop("The preview changed. No new watch request was made.");
            return;
        }
        if let Err(f) = a.optical(now) {
            a.input_lost(f);
            return;
        }
        a.pending = None;
        match start(ticket.session) {
            Ok(r) => {
                a.reader = Some(r);
                a.update(Stage::Waiting);
            }
            Err(_) => {
                a.stop("The watch is busy. Start again when connected.");
            }
        }
    }
}

impl Auto {
    fn preview_control(&self, snap: &AppSnapshot) -> PreviewControl {
        if self.stage == Stage::Closing {
            return PreviewControl::Closing;
        }
        if self.dirty() {
            return PreviewControl::Stop(self.generation);
        }
        let (Some(left), Ok((session, link))) = (self.left, self.target(snap)) else {
            return PreviewControl::Disabled;
        };
        PreviewControl::Start {
            session, link, left, generation: self.generation,
            retry: matches!(self.stage, Stage::Paused | Stage::Done),
        }
    }
    fn preview_intent(&mut self, snap: &AppSnapshot, i: InputState, key: bool, retry_key: bool) {
        let shown = self.shown;
        let over = shown.rect().is_some_and(|r| r.contains(i.mx, i.my));
        let current = self.preview_control(snap);
        #[cfg(all(feature = "arm-calibration", not(test)))]
        if i.clicked && START.contains(i.mx, i.my) && current == PreviewControl::Disabled {
            use crate::diagnostics::forensics::{StartGate, preview_gate};
            let state = if self.left.is_none() { StartGate::NoSide }
                else if self.blocks() { StartGate::Busy }
                else if self.variant == Variant::Torso { StartGate::NoWaist }
                else if snap.watch.link.contact_target().is_err() { StartGate::NoWatch }
                else { StartGate::SensorsUnavailable };
            preview_gate(state, self.left, self.variant as u8);
        }
        if shown != current {
            self.press_control = None;
            return;
        }
        if i.pressed {
            self.press_control = over.then_some(shown);
        }
        let keyboard = if shown.rect() == Some(RETRY) { retry_key } else { key };
        let fire = i.clicked && over && (keyboard || self.press_control == Some(shown));
        if !i.down || i.clicked {
            self.press_control = None;
        }
        if fire {
            match shown {
                PreviewControl::Start { session, link, .. } => {
                    self.begin(session, link);
                    #[cfg(all(windows,feature="steamvr-forearm"))]
                    if self.variant==Variant::Hybrid && crate::forearm_output::enrolled(){
                        self.forearm_requested=Some(Instant::now());self.forearm_status=None;
                    }
                }
                PreviewControl::Stop(_) => self.stop("Stopped by user. Recent motion stays on this PC for bug reports."),
                PreviewControl::Disabled | PreviewControl::Closing => {}
            }
        }
    }
    fn paint_control(&mut self, cv: &mut Canvas, p: Paint, i: InputState, snap: &AppSnapshot) {
        let control = self.preview_control(snap);
        if control != self.shown {
            self.press_control = None;
        }
        self.shown = control;
        match control {
            PreviewControl::Closing => liquid::muted_button(cv, p, START, "Stopping"),
            PreviewControl::Disabled => liquid::muted_button(cv, p, START, "Start preview"),
            PreviewControl::Stop(_) => { draw_btn(cv, p, START, "Stop preview", false, true, i); }
            PreviewControl::Start { retry: false, .. } => {
                let label="Start preview";
                #[cfg(all(windows,feature="steamvr-forearm"))]
                let label=if self.variant==Variant::Hybrid && crate::forearm_output::enrolled() {"Start Estimated Forearm"}else{label};
                draw_btn(cv, p, START, label, true, false, i);
            }
            PreviewControl::Start { retry: true, .. } => {
                // Never put a restart underneath the old Stop target. Focus
                // drops with the old rectangle; Tab reaches the new action.
                let label="Restart preview";
                #[cfg(all(windows,feature="steamvr-forearm"))]
                let label=if self.variant==Variant::Hybrid && crate::forearm_output::enrolled() {"Restart Estimated Forearm"}else{label};
                draw_btn(cv, p, RETRY, label, true, false, i);
            }
        }
    }
    fn hit(&mut self, r: Rect, i: InputState, key: bool, id: u8, stamp: u64) -> bool {
        if !r.contains(i.mx, i.my) {
            return false;
        }
        if i.pressed {
            self.press = Some((id, stamp));
        }
        i.clicked && (key || self.press == Some((id, stamp)))
    }
    pub(super) fn entry(
        &mut self,
        cv: &mut Canvas,
        p: Paint,
        i: InputState,
        key: bool,
        busy: bool,
    ) {
        if busy || self.dirty() {
            self.press = None;
            liquid::muted_button(cv, p, OPEN, "Auto Elbow");
            return;
        }
        let hit = self.hit(OPEN, i, key, 0, 0);
        if !i.down || i.clicked {
            self.press = None;
        }
        if draw_btn(cv, p, OPEN, "Auto Elbow", true, false, i) && hit {
            self.open = true;
        }
    }
    fn draw(
        &mut self,
        cv: &mut Canvas,
        p: Paint,
        i: InputState,
        snap: &AppSnapshot,
        keys: [bool; 8],
        #[cfg(feature = "vr-dashboard")] dash_key: bool,
        #[cfg(feature = "vr-dashboard")] demo_keys: [bool;4],
    ) -> UiAction {
        #[cfg(feature = "vr-dashboard")]
        if self.show_example(cv,p,i,demo_keys,keys) {
            if !i.down || i.clicked {self.press=None;}
            self.shown = PreviewControl::Disabled;
            self.press_control = None;
            crate::vr_dashboard::offer(None);
        #[cfg(all(windows,target_arch="x86_64",feature="elbow-diagnostic-transport"))]
        crate::elbow_diagnostic::offer(None);
            return UiAction::None;
        }
        cv.text(B, 24., 42., 123., p.fg, "Auto Elbow");
        cv.text(
            R,
            14.,
            43.,
            160.,
            p.muted,
            "Preview only. No pose is sent to the game.",
        );
        #[cfg(feature="steamvr-forearm")]
        {
            let label=if let Some(message)=self.forearm_status {message}
                     else if self.forearm.receipts()==u64::MAX {"Forearm connection lost. Stop and start again."}
                     else if self.forearm.receipts()>1 {"Estimated midpoint sent to SteamVR (controller + D3)."}
                     else if self.forearm.receipts()==1 {"SteamVR is ready. Waiting for an estimated midpoint."}
                     else if self.forearm_requested.is_some() {"Waiting for fresh movement from the watch and controller."}
                     else if !crate::forearm_output::enrolled() {"Estimated Forearm is off. This copy is not paired with the driver."}
                     else {"Estimated Forearm: between elbow and wrist. Run Auto Check before starting."};
            cv.text(R, 12., 43., 179., p.muted, label);
        }
        #[cfg(all(windows,feature="steamvr-forearm",not(test)))]
        {
            if let Some(result)=self.forearm_check.as_ref().and_then(|rx|rx.try_recv().ok()) {
                self.forearm_check=None;
                self.forearm_check_label=Some(result);
            }
            let check=Rect::new(704.,146.,153.,28.);
            if self.left.is_some() && self.forearm_check.is_none() && !self.dirty()
                && draw_btn(cv,p,check,"Auto Check",true,false,i) && self.hit(check,i,false,24,0) {
                let left=self.left==Some(true);
                let (tx,rx)=std::sync::mpsc::sync_channel(1);
                if std::thread::Builder::new().name("pulse-forearm-check".into()).spawn(move||{
                    let report=crate::forearm_identity::auto_check(left);
                    let _=tx.send(report);
                }).is_ok(){
                    self.forearm_check_label=Some("Checking existing SteamVR session.");
                    self.forearm_check=Some(rx);
                }
            }
            if let Some(label)=self.forearm_check_label{cv.text(R,12.,43.,195.,p.muted,label);}
        }
        let active = self.dirty();
        for (r, side, label, idx) in [
            (LEFT, true, "Left", 0usize),
            (RIGHT, false, "Right", 1usize),
        ] {
            if active {
                if self.left == Some(side) {
                    cv.rounded(r, 15., p.raised, 255);
                    cv.text(B, 15., r.x + 24., r.y + 10., p.fg, label);
                } else {
                    liquid::muted_button(cv, p, r, label);
                }
            } else if draw_btn(cv, p, r, label, self.left == Some(side), false, i)
                && self.hit(r, i, keys[idx], 1 + idx as u8, 0)
            {
                self.left = Some(side);
            } else if i.pressed {
                self.hit(r, i, false, 1 + idx as u8, 0);
            }
        }
        for (i_mode, v) in Variant::ALL.iter().copied().enumerate() {
            let hit = self.hit(MODES[i_mode], i, keys[i_mode + 4], 4 + i_mode as u8, 0);
            if draw_btn(cv, p, MODES[i_mode], v.label(), self.variant == v, false, i) && hit {
                #[cfg(feature = "vr-dashboard")]
                { self.example=Example::default(); }
                self.select_variant(v);
            }
        }
        #[cfg(not(feature = "vr-dashboard"))]
        let dashboard_action: Option<UiAction> = None;
        #[cfg(feature = "vr-dashboard")]
        let dashboard_action = {
            use crate::vr_dashboard::{Status, status};
            let phase = status();
            let on = matches!(phase, Status::Starting | Status::Enabled);
            let hit = self.hit(DASH, i, dash_key, 7, 0);
            let mut action = None;
            if matches!(phase, Status::Unavailable | Status::Closing) {
                liquid::muted_button(cv, p, DASH, "SteamVR dashboard");
            } else if draw_btn(cv, p, DASH, "SteamVR dashboard", on, false, i) && hit {
                action = Some(UiAction::Dashboard(!on));
            }
            cv.text_clip(
                R,
                13.,
                Rect::new(627., 181., 293., 24.),
                p.muted,
                phase.label(),
                false,
            );
            action
        };
        self.preview_intent(snap, i, keys[2], keys[7]);
        let back = self.hit(BACK, i, keys[3], 18, 0);
        if draw_btn(cv, p, BACK, "Back", false, false, i) && back {
            self.stop("Preview closed.");
            self.open = false;
            return UiAction::None;
        }
        if !i.down || i.clicked {
            self.press = None;
        }
        let action = self.poll(i.now, snap, dashboard_action.is_none());
        #[cfg(feature = "vr-dashboard")]
        crate::vr_dashboard::offer(self.diagnostic());
        self.display(cv, p, snap);
        self.paint_control(cv, p, i, snap);
        dashboard_action.unwrap_or(action)
    }
    fn display(&self, cv: &mut Canvas, p: Paint, snap: &AppSnapshot) {
        let module = Rect::new(40., 206., 882., 358.);
        cv.surface(module, p.panel, p.line);
        let tone = match self.stage {
            _ if self.waist_unavailable() => p.warn,
            Stage::Range | Stage::Ik => p.ok,
            Stage::Unverified => p.err,
            Stage::Gap | Stage::Paused | Stage::Closing | Stage::Outside => p.warn,
            _ => p.accent,
        };
        cv.dot(67., 244., 5., tone);
        cv.text(B, 21., 85., 228., p.fg, self.status());
        cv.line(63., 273., 900., 273., 1., p.line);
        if let Some(frame) = self.frame {
            let yellow = theme::legible(theme::blend(0xffaf3f, p.fg, 0.12), &[p.panel]);
            let ink = theme::legible(theme::blend(0x20c6e7, p.fg, 0.14), &[p.panel]);
            let v = frame.right;
            // Two projections at one common scale. Filled markers denote
            // model joints; *both* cyan branches are permitted by the D3.
            for (x, axis, title) in [(207., v, "FRONT"), (492., [v[2], 0., -v[0]], "SIDE")] {
                cv.text(B, 12., x - 122., 290., p.muted, title);
                let center =
                    std::array::from_fn::<_, 3, _>(|j| (frame.shoulder[j] + frame.hand[j]) * 0.5);
                let project = |a: elbow::V| {
                    let d = std::array::from_fn(|j| a[j] - center[j]);
                    (
                        x + elbow::dot(d, axis) as f32 * 300.,
                        423. - d[1] as f32 * 300.,
                    )
                };
                cv.line(x - 120., 423., x + 120., 423., 1., p.line);
                cv.line(x, 316., x, 530., 1., p.line);
                let s = project(frame.shoulder);
                let e = project(frame.estimate);
                let w = project(frame.hand);
                cv.line(s.0, s.1, e.0, e.1, 4., p.fg);
                cv.line(e.0, e.1, w.0, w.1, 4., p.fg);
                if let Some(band) = frame.hypotheses {
                    let ends = band.branches(0.);
                    let mut last = [project(ends.0), project(ends.1)];
                    for j in 1..=64 {
                        let (a, b) = band.branches(f64::from(j) / 64.);
                        for (prev, point) in last.iter_mut().zip([a, b]) {
                            let (x, y) = project(point);
                            cv.line(prev.0, prev.1, x, y, 4., ink);
                            *prev = (x, y);
                        }
                    }
                }
                cv.dot(s.0, s.1, 7., p.fg);
                cv.dot(s.0, s.1, 4., p.panel);
                cv.dot(w.0, w.1, 7., p.fg);
                cv.dot(e.0, e.1, 9., p.panel);
                cv.dot(e.0, e.1, 6., yellow);
            }
            cv.line(635., 290., 635., 540., 1., p.line);
            for (y, color, name, desc) in [
                (304., yellow, "Arm model", "Estimated, not measured"),
                (
                    376.,
                    ink,
                    match self.variant {
                        Variant::Baseline => "Optical input",
                        Variant::Torso => "Waist cue",
                        Variant::Hybrid => "D3 possibilities",
                    },
                    match self.variant {
                        Variant::Baseline => "Headset + controller",
                        Variant::Torso => "Soft shoulder adjustment",
                        Variant::Hybrid if self.owner == 0 => "D3 not started",
                        Variant::Hybrid if frame.hypotheses.is_some() => "Both arcs are possible",
                        Variant::Hybrid => "No narrow range yet",
                    },
                ),
            ] {
                if name == "Arm model" || frame.hypotheses.is_some() {
                    cv.dot(663., y + 11., 5., color);
                }
                cv.text(B, 16., 679., y, p.fg, name);
                cv.text(R, 14., 679., y + 26., p.muted, desc);
            }
            let note = match self.variant {
                Variant::Baseline => "Controller, not wrist".into(),
                Variant::Torso => "Waist is a soft cue".into(),
                Variant::Hybrid if self.owner == 0 => "Stop, select + D3, then start".into(),
                Variant::Hybrid => {
                    if let Some(width) = self.views.and_then(|f| f.advisory_width()) {
                        format!("Spread at most   {:.0} cm", (width * 100.).ceil())
                    } else {
                        format!("Distinct views   {}", frame.accepted)
                    }
                }
            };
            cv.text(B, 14., 659., 465., p.fg, &note);
            let line = match self.variant {
                Variant::Baseline | Variant::Torso => "Inferred elbow".into(),
                Variant::Hybrid => frame
                    .tilt
                    .map(|a| format!("Tilt change   {:.0} deg", a))
                    .unwrap_or_else(|| "Tilt not isolated".into()),
            };
            cv.text(R, 14., 659., 493., p.muted, &line);
            cv.text(
                R,
                14.,
                213.,
                601.,
                p.muted,
                if cfg!(feature = "vr-dashboard") {
                    "Controller origin, not your wrist. Not sent to the game."
                } else {
                    "Switching views only changes the display. Nothing is sent to SteamVR."
                },
            );
        } else {
            let (title, line1, line2) = match self.stage {
                _ if self.waist_unavailable() => (
                    "Choose Controller to preview without a waist tracker",
                    "This version of Pulse does not read a waist tracker. Your Vive roles are unchanged.",
                    if self.dirty() {
                        "Your preview is already running. Select Controller above to return to it."
                    } else {
                        "Select Controller above, then choose a hand and start the preview."
                    },
                ),
                #[cfg(feature="vr-dashboard")]
                Stage::Idle if matches!(crate::vr_dashboard::status(),
                    crate::vr_dashboard::Status::Enabled | crate::vr_dashboard::Status::Starting) => (
                    "Find Nyades in the SteamVR dashboard",
                    "Start SteamVR yourself when ready. Open its dashboard and choose Nyades.",
                    "For an offline comparison, choose 3D example below. It does not use a watch.",
                ),
                Stage::Idle if self.target(snap).is_err() => (
                    if cfg!(feature = "vr-dashboard") {
                        "3D example works without a watch"
                    } else {
                        "Connect your Watch D3"
                    },
                    "For + D3 only, connect the watch in Connection, then return to Auto Elbow.",
                    if cfg!(feature = "vr-dashboard") {
                        "Use Controller without a watch, or open 3D example below without SteamVR."
                    } else {
                        "No wrist calibration or extra tracker is needed."
                    },
                ),
                Stage::Idle if self.left.is_none() => (
                    if self.variant == Variant::Hybrid {"Which hand wears the D3?"} else {"Choose the controller hand"},
                    "Choose Left or Right, then start the preview with the controller in that hand.",
                    "Your Vive trackers stay on your waist and feet.",
                ),
                Stage::Idle => (
                    "Ready for a local preview",
                    "Controller uses the headset and controller. The + D3 view also needs the watch.",
                    "No calibration routine. The preview does not start SteamVR.",
                ),
                Stage::Optical(Fault::Missing) => (
                    "No SteamVR session found",
                    "D3 motion is off. Pulse will not launch SteamVR.",
                    "When SteamVR and the selected controller are ready, the preview can connect.",
                ),
                Stage::Optical(Fault::Hand) => (
                    "No tracked controller on this side",
                    "The selected controller must be visible to SteamVR.",
                    "A waist or foot tracker will never substitute for your hand.",
                ),
                Stage::Optical(Fault::Head) => (
                    "Headset not tracked",
                    "Waiting for a valid headset pose in SteamVR.",
                    "Watch motion stays off until both poses are ready.",
                ),
                Stage::Optical(_) => (
                    "Waiting for tracked poses",
                    "Checking the headset and the selected controller.",
                    "The watch sensors stay off until both poses are ready.",
                ),
                Stage::Pending | Stage::Waiting => (
                    "Checking both sensors",
                    "The preview needs accelerometer and gyroscope samples from this D3.",
                    "No previous motion will appear here.",
                ),
                Stage::Outside => (
                    "No reliable estimate for this pose",
                    "The pose is outside this model or has no stable direction.",
                    "The preview returns when the pose fits. No old pose is held.",
                ),
                Stage::Gap => (
                    "An input batch was interrupted",
                    "Previous D3 evidence has been cleared. Waiting for fresh paired data.",
                    "You do not need to restart or perform any gesture.",
                ),
                Stage::Closing => (
                    "Preview cleared",
                    self.message.unwrap_or("Closing the watch stream."),
                    "Waiting for both replies and a quiet connection.",
                ),
                Stage::Unverified => (
                    "Check your watch",
                    "Reconnect your D3 before starting a new motion stream.",
                    "Pulse could not verify the previous Stop.",
                ),
                Stage::Done => (
                    "D3 motion is off",
                    self.message.unwrap_or("Both sensors acknowledged Stop."),
                    "The previous estimate has been cleared.",
                ),
                Stage::Paused => (
                    "No live preview",
                    self.message.unwrap_or("Start again to resume."),
                    "Previous data will not be reused.",
                ),
                _ => (
                    "Waiting for a current pose",
                    "No estimate is available yet.",
                    "",
                ),
            };
            for (y, sz, font, color, text) in [
                (339., 23., B, p.fg, title),
                (390., 16., R, p.fg, line1),
                (430., 15., R, p.muted, line2),
            ] {
                cv.text_clip(font, sz, Rect::new(88., y, 786., 41.), color, text, false);
            }
            cv.text(
                R,
                14.,
                214.,
                602.,
                p.muted,
                if cfg!(feature="vr-diagnostic-capture") {"Local QA log active. The preview does not send game poses."} else if cfg!(feature="vr-dashboard") {"No game output. Recent motion stays on this PC for bug reports."} else {"Switching apps stops the preview. Recent motion stays on this PC for bug reports."},
            );
        }
    }
}
impl UiState {
    pub(super) fn page_auto_elbow(
        &mut self,
        cv: &mut Canvas,
        p: Paint,
        snap: &AppSnapshot,
        inp: InputState,
    ) -> UiAction {
        let keys =
            [LEFT, RIGHT, START, BACK, MODES[0], MODES[1], MODES[2], RETRY].map(|r| self.focus.focused(r));
        #[cfg(feature = "rust-glass-ui")]
        let split = std::mem::replace(&mut cv.split, false);
        let opacity = std::mem::replace(&mut cv.glass[4], 1.);
        cv.rounded(Rect::new(16., 101., 928., 558.), 24., p.bg, 255);
        #[cfg(feature = "vr-dashboard")]
        let a = self
            .motion
            .auto
            .draw(cv,p,inp,snap,keys,self.focus.focused(DASH),
                [EXAMPLE,ANGLES[0],ANGLES[1],ANGLES[2]].map(|r| self.focus.focused(r)));
        #[cfg(not(feature = "vr-dashboard"))]
        let a = self.motion.auto.draw(cv, p, inp, snap, keys);
        cv.glass[4] = opacity;
        #[cfg(feature = "rust-glass-ui")]
        {
            cv.split = split;
        }
        a
    }
}
