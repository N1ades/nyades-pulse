//! Strictly typed Huawei Watch D3 RFCOMM worker.
//! Uses discriminated unions (`LinkState`, `WearState`, `TransferState`, `WatchCmd`),
//! Verify D3 setup before publishing a connected state. Never persist wire payloads.

mod account;
mod diagnostics;
use diagnostics::{Op, Out, Sub, record};
mod studio_sync;
mod pulse_worker;
use crate::history::{Batch, Metric, Source};
use account::{AccountEdit,format_account_hint,persist_account_id};
use crate::config::{self, WatchFlags};
use crate::crypto::{self, aes_cbc_decrypt, aes_gcm_decrypt, aes_gcm_encrypt, hkdf_sha256, hmac_sha256, sha256};
use crate::proto::{
    self, FitnessTotals, HICHAIN_GROUP_ID, LinkInfo,
    LiveWeather, NotifStyle, Packet, PacketParser, ProductInfo, RESULT_OK, Tlv, WatchFaceLayout,
};
use crate::studio::{self, ScreenDesign};
use crate::win::{self, RfcommStream};
use std::collections::{HashSet, VecDeque};
use std::fmt::Write as _;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

mod api;
mod live;
mod periodic;
mod wrist;
mod wrist_link;
mod acc;
mod acc_link;
#[cfg(feature="arm-source")]
pub(crate) mod arm_api;
#[cfg(feature="arm-source")]
mod arm_link;
#[cfg(test)]
mod wrist_integration;
pub use api::*;
pub(crate) use live::LiveHrGate;

impl WatchSnapshot {
    /// Saving corrects the missing-ID prompt, but never starts a connection by itself.
    pub(crate) fn account_edited(&mut self,saved:bool) {
        self.account_linked=saved;
        self.account_hint=if saved{"Saved"}else{"Not set"}.to_owned();
        if saved && matches!(&self.link,LinkState::Disconnected(reason)
            if reason.contains("Huawei ID required.")||reason.contains("Huawei ID mismatch.")) {
            self.link=LinkState::Disconnected("Huawei ID saved. Choose Connect watch to retry.".into());
        }
    }
}

impl Default for WatchSnapshot {
    fn default() -> Self {
        #[cfg(not(test))] let acct = load_account_id();
        #[cfg(test)] let acct = String::new();
        let (account_linked, account_hint) = format_account_hint(&acct);
        Self { link: LinkState::default(), account_linked, account_hint }
    }
}

#[derive(Clone, Debug)]
pub enum WatchEvent {
    State(WatchSnapshot),
    LiveBeat { bpm: Option<u16>, intervals: Vec<u16>, ticket: u64, readings: Batch },
    WithoutRequest { epoch: u64, readings: Batch },
    Periodic { serial: u64, readings: Batch },
    Readings(Batch),
    LiveWeather { city: String, temp_c: i8, icon: u8 },
    Notice(String),
}

pub struct WatchControl {
    motion: std::sync::Mutex<Option<acc_api::Request>>,
    tx: mpsc::Sender<WatchCmd>,
    stop: Arc<AtomicBool>,
    cancel_transfer: Arc<AtomicBool>,
    cancel_connect: Arc<AtomicBool>,
    pair_pending: Arc<AtomicBool>,
    pulse: pulse_worker::Admission,
}

impl WatchControl {
    pub fn try_touch(&self, event:crate::contact::ContactDelivery, session:u64)->Result<(), &'static str> {
        self.tx.send(WatchCmd::VrchatTouch(event,session)).map_err(|_|"Watch service unavailable. Restart Pulse.")
    }

    // A single gate covers the standalone viewer and the paired reader.
    // The worker still rechecks link ownership and current sensor support.
    fn queue_sensor(&self,req:acc_api::Request,cmd:WatchCmd){
        let Ok(mut gate)=self.motion.lock() else {req.finish();return};
        if self.stop.load(Ordering::Acquire) || req.cancelled()
            || gate.as_ref().is_some_and(|r|!r.done()) {
            if gate.as_ref().is_none_or(|r|r.serial!=req.serial) { req.finish(); }
            return;
        }
        *gate=Some(req.clone());
        if self.tx.send(cmd).is_err(){req.finish();}
    }

    pub fn send(&self, cmd: WatchCmd) {
        if let WatchCmd::StartMotion(ref req)=cmd {
            return self.queue_sensor(req.clone(),cmd);
        }
        #[cfg(feature="arm-source")]
        if let WatchCmd::StartArm(ref s)=cmd {
            return self.queue_sensor(s.lease.clone(),cmd);
        }
        // Cancellation is out of band: the sole RFCOMM owner may currently
        // be waiting for a pulse deadline. Never queue Stop behind a transfer.
        self.pulse.cancel(None);
        if matches!(cmd, WatchCmd::Disconnect) {
            // The queue is serviced by the very worker that may be waiting on
            // Windows or a D3 reply. Signal cancellation before enqueueing.
            #[cfg(feature="arm-source")]
            if let Ok(gate)=self.motion.lock() && let Some(req)=gate.as_ref(){ req.cancel(); }
            self.cancel_connect.store(true, Ordering::Release);
        }
        if matches!(cmd, WatchCmd::CancelTransfer) {
            // Wake any in-flight 0x28 upload immediately (worker thread may be blocked inside upload loop).
            self.cancel_transfer.store(true, Ordering::Relaxed);
        }
        let pairing = matches!(cmd, WatchCmd::PairWatch | WatchCmd::RepairBluetooth);
        if pairing && self.pair_pending.swap(true,Ordering::AcqRel) { return; }
        if self.tx.send(cmd).is_err() && pairing {self.pair_pending.store(false,Ordering::Release);}
    }

    pub fn motion_pending(&self) -> bool {
        self.motion.lock().is_ok_and(|gate|gate.as_ref().is_some_and(|r|!r.done()))
    }

    pub fn stop(&self) {
        if let Ok(gate)=self.motion.lock() && let Some(req)=gate.as_ref(){ req.cancel(); }
        self.pulse.cancel(None);
        self.cancel_transfer.store(true, Ordering::Relaxed);
        self.stop.store(true, Ordering::Relaxed);
    }
}

pub fn spawn(
    live_hr: Arc<LiveHrGate>,
    initial_flags: WatchFlags,
    initial_city: String,
    emit: Arc<dyn Fn(WatchEvent) + Send + Sync>,
) -> WatchControl {
    let (tx, rx) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let cancel_transfer = Arc::new(AtomicBool::new(false));
    let cancel_connect = Arc::new(AtomicBool::new(false));
    let pair_cancel = cancel_connect.clone();
    let pair_pending=Arc::new(AtomicBool::new(false));
    let pending=pair_pending.clone();
    let s2 = stop.clone();
    let c2 = cancel_transfer.clone();
    let _ = thread::Builder::new()
        .name("watch-d3".into())
        .spawn(move || worker_loop(&rx, &s2, &c2, &pair_cancel, &pending, &live_hr, initial_flags, initial_city, &emit));
    WatchControl { tx, stop, cancel_transfer, cancel_connect, pair_pending, pulse:Default::default(), motion:Default::default() }
}

// ---------------------------------------------------------------------------
// Local session and account storage
// ---------------------------------------------------------------------------

#[derive(Default,Clone)]
struct SessionStore {
    device_id: String,
    last_addr: String,
    last_name: String,
    tokens: Vec<(String, String)>,
    blocked: bool,
    revision: Option<[u8;32]>,
}

impl SessionStore {
    fn get_token(&self, mac: &str) -> Option<Vec<u8>> {
        self.tokens
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(mac))
            .and_then(|(_, v)| crypto::hex_decode(v))
    }

    fn set_token(&mut self, mac: &str, name: &str, tok: &[u8]) {
        let hex = crypto::hex_encode(tok).to_ascii_lowercase();
        if let Some(e) = self.tokens.iter_mut().find(|(k, _)| k.eq_ignore_ascii_case(mac)) {
            e.1 = hex;
        } else {
            self.tokens.push((mac.to_owned(), hex));
        }
        mac.clone_into(&mut self.last_addr);
        name.clone_into(&mut self.last_name);
    }
}

fn session_path() -> Result<PathBuf, String> {
    Ok(config::data_dir()?.join("watch_d3_session.json"))
}

mod storage;

fn load_session() -> SessionStore {
    session_path().and_then(|path|storage::load(&path))
        .unwrap_or_else(|_|SessionStore{blocked:true,..Default::default()})
}

fn save_session(s:&mut SessionStore)->Result<(),String> {
    storage::save(s,&session_path()?)
}

fn load_account_id() -> String {
    config::data_dir()
        .ok()
        .and_then(|d| fs::read_to_string(d.join("huawei_account.txt")).ok())
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_default()
}

fn format_mac(mac: u64) -> String {
    format!(
        "{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}",
        (mac >> 40) & 0xFF, (mac >> 32) & 0xFF, (mac >> 24) & 0xFF,
        (mac >> 16) & 0xFF, (mac >> 8) & 0xFF, mac & 0xFF
    )
}

fn parse_mac(s: &str) -> Option<u64> {
    let clean: String = s.chars().filter(char::is_ascii_hexdigit).collect();
    (clean.len() == 12).then(|| u64::from_str_radix(&clean, 16).ok()).flatten()
}

fn unix_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn unix_millis() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

// ---------------------------------------------------------------------------
// Active RFCOMM Protocol Session
// ---------------------------------------------------------------------------

struct Ctx<'a> {
    wrist: wrist::WristGate,
    paused_ticket: Option<u64>,
    live_hr: &'a LiveHrGate,
    snap: WatchSnapshot,
    flags: WatchFlags,
    weather_city: String,
    stop: &'a AtomicBool,
    cancel_transfer: &'a AtomicBool,
    cancel_connect: &'a AtomicBool,
    attempt: Option<win::ConnectGate<'a>>,
    emit: &'a Arc<dyn Fn(WatchEvent) + Send + Sync>,
}

impl Ctx<'_> {
    fn check_attempt(&self) -> Result<(), String> {
        self.attempt.map_or(Ok(()), |gate| gate.check())
    }
    fn push(&self) {
        if self.check_attempt().is_err() { return; }
        (self.emit)(WatchEvent::State(self.snap.clone()));
    }
    fn notice(&self, msg: impl Into<String>) {
        let s = msg.into();
        (self.emit)(WatchEvent::Notice(s));
    }
}

#[derive(Clone, Copy)]
enum UploadMeta<'a> {
    None,
    Music(&'a str, &'a str),
    P2p {
        src_pkg: &'a str,
        dst_pkg: &'a str,
        src_fp: &'a str,
        dst_fp: &'a str,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum HrStreamMode {
    #[default]
    Off,
    /// Official Huawei Health `openSilentHeartRateReport` (`19/01 {01: 1, 02: 2}`) -> passive `19/03` BPM every ~5s, no watch banner.
    SilentBpm,
    /// Opt-in RRI/HRV stream (`19/01 {01: 3}`) -> raw RR intervals on `19/05` ("Measuring..." watch UI).
    ActiveRri,
}

struct Session {
    motion: acc::Motion,
    #[cfg(feature="arm-source")]
    arm: acc::arm::Engine,
    motion_capable: bool,
    #[cfg(test)]
    motion_wire: Option<acc_link::tests::Wire>,
    #[cfg(test)]
    wrist_wire: Option<wrist_integration::Wire>,
    rfcomm: RfcommStream,
    parser: PacketParser,
    negotiating: bool,
    verified_info: ProductInfo,
    authenticated_d3_endpoint: bool,
    inbox: VecDeque<Packet>,
    link: LinkInfo,
    key: Option<Vec<u8>>,
    dev_id: Vec<u8>,
    mac_str: String,
    name: String,
    notifications_ready:bool,
    notif_seq: u32,
    p2p_seq: u16,
    call_timer: crate::call::timer::CallTimer,
    call_ambiguous: bool,
    p2p_icon_inbox: VecDeque<Vec<u8>>,
    registered_pkgs: HashSet<String>,
    synced_icon_pkgs: HashSet<String>,
    hr_stream: live::Stream,
    wrist_session: u64,
    wrist_ticket: Option<wrist::Ticket>,
    passive_epoch: Option<u64>,
    periodic: periodic::Schedule,
    periodic_supported: bool,
    hr_ticket: Option<u64>,
    reset_link: bool,
    last_hr_open: Option<Instant>,
    last_hr_beat: Option<Instant>,
    last_bpm_03: Option<(u16, Instant)>,
    last_hr_attempt: Option<Instant>,
    hr_backoff: Duration,
    last_media: Instant,
    last_media_sig: String,
    notif_watcher: win::WindowsNotifWatcher,
    last_notif_poll: Instant,
    last_health: Instant,
    last_auto_weather: Option<Instant>,
}

impl Session {
    fn new(rfcomm: RfcommStream, dev_id: &str, mac: u64, name: String) -> Self {
        Self {
            rfcomm,
            #[cfg(test)]
            motion_wire: None,
            motion: acc::Motion::default(),
            #[cfg(feature="arm-source")]
            arm: Default::default(),
            motion_capable: false,
            #[cfg(test)]
            wrist_wire: None,
            parser: PacketParser::default(),
            negotiating:true,
            verified_info:ProductInfo::default(),
            authenticated_d3_endpoint:false,
            inbox: VecDeque::new(),
            link: LinkInfo { slice_size: 244, mtu: 20, auth_version: 1, support_type: 4, encrypt_method: 0 },
            key: None,
            dev_id: dev_id.as_bytes().to_vec(),
            mac_str: format_mac(mac),
            name,
            notifications_ready:false,
            notif_seq: 100,
            p2p_seq: 1,
            call_timer:Default::default(),
            call_ambiguous:false,
            p2p_icon_inbox: VecDeque::new(),
            registered_pkgs: HashSet::new(),
            synced_icon_pkgs: HashSet::new(),
            hr_stream: live::Stream::default(),
            wrist_session: wrist_link::new_session(),
            wrist_ticket: None,
            passive_epoch: None,
            periodic: periodic::Schedule::default(),
            periodic_supported: false,
            hr_ticket: None,
            reset_link: false,
            last_hr_open: None,
            last_hr_beat: None,
            last_bpm_03: None,
            last_hr_attempt: None,
            hr_backoff: Duration::from_secs(3),
            last_media: Instant::now().checked_sub(Duration::from_secs(10)).unwrap_or_else(Instant::now),
            last_media_sig: String::new(),
            notif_watcher: win::WindowsNotifWatcher::default(),
            last_notif_poll: Instant::now().checked_sub(Duration::from_secs(5)).unwrap_or_else(Instant::now),
            last_health: Instant::now(),
            last_auto_weather: None,
        }
    }

    fn slice_size(&self) -> usize {
        self.link.slice_size.clamp(64, 1022)
    }

    fn send_raw(&self, sid: u8, cid: u8, raw: &[u8], enc: bool, sliced: bool) -> Result<(), String> {
        if self.motion.transport_lost {return Err("Motion channel closed.".into());}
        if !d3::may_send(sid,cid,enc) {return Err("This operation is not supported by Pulse.".into());}
        if sid==48 && (!sliced || !self.motion_allowed() || !self.permit_sensor(raw)) {
            return Err("Not the current motion command.".into());
        }
        #[cfg(test)]
        if let Some(io)=&self.motion_wire {return io.write(sid,cid,raw,enc,sliced);}
        #[cfg(test)]
        if let Some(io) = &self.wrist_wire {return io.write(sid, cid, raw, enc);}
        let body = if enc {
            let k = self.key.as_deref().ok_or("Session not encrypted")?;
            proto::encrypt_body(raw, k, self.link.uses_gcm())?
        } else {
            raw.to_vec()
        };
        let frames = if sliced {
            proto::serialize_sliced(sid, cid, &body, self.slice_size())
        } else {
            vec![proto::serialize_unsliced(sid, cid, &body)]
        };
        #[cfg(feature="arm-source")]
        if sid==48 && self.arm.active(){ return self.write_arm_frames(&frames); }
        for f in frames {
            self.rfcomm.write_all(&f)?;
        }
        Ok(())
    }

    fn send(&self, sid: u8, cid: u8, tlv: &Tlv, enc: bool, sliced: bool) -> Result<(), String> {
        self.send_raw(sid, cid, &tlv.serialize(), enc, sliced)
    }

    fn wire_packets(&mut self) -> Result<Vec<Packet>, String> {
        #[cfg(test)]
        if let Some(io)=&mut self.motion_wire {return io.read();}
        let mut buf = [0u8; 4096];
        let n = self.rfcomm.read_chunk(&mut buf)?;
        Ok(if n==0{ Vec::new() }else{ self.parser.feed(buf.get(..n).unwrap_or_default()) })
    }

    fn pump(&mut self) -> Result<Vec<Packet>, String> {
        if self.motion.transport_lost {return Err("Motion channel closed.".into());}
        #[cfg(test)]
        if let Some(io) = &mut self.wrist_wire {return io.read();}
        let pkts=match self.wire_packets() {
            Ok(packets)=>packets,
            Err(e)=>{
                #[cfg(feature="arm-source")]
                self.arm_on_read_error();
                return Err(e);
            }
        };
        Ok(self.dispatch_received_at(pkts,Instant::now()))
    }

    fn dispatch_received_at(&mut self, pkts: Vec<Packet>, now: Instant) -> Vec<Packet> {
        let mut other=Vec::with_capacity(pkts.len());
        for packet in pkts {
            if packet.sid==48 && matches!(packet.cid,1|2) {
                self.motion_packet(packet,now);
            } else {
                other.push(proto::decrypt_packet(packet,self.key.as_deref(),self.link.uses_gcm()));
            }
        }
        #[cfg(feature="arm-source")]
        self.arm.end_read(now,self.parser.at_message_boundary(),self.parser.take_discard());
        other
    }

    #[allow(clippy::too_many_arguments)]
    fn request(&mut self, sid: u8, cid: u8, tlv: &Tlv, enc: bool, sliced: bool, timeout: Duration, ctx: &mut Ctx<'_>) -> Result<Packet, String> {
        let event = diagnostics::read(sid, cid);
        if let Some(event) = event { diagnostics::write(event, Out::Started); }
        let sent = ctx.check_attempt().and_then(|_| self.send(sid, cid, tlv, enc, sliced));
        if let Err(e) = sent {
            if let Some(event) = event { diagnostics::write(event, diagnostics::failure(&e)); }
            return Err(e);
        }
        let reply = self.wait_for(sid, cid, Some(tlv), timeout, ctx);
        if let Some(event) = event { diagnostics::exchange(event, &reply, true); }
        if self.wrist_ticket.is_some() && (sid, cid) != (0x19, 1) {
            self.settle_wrist(ctx);
        }
        reply
    }

    fn request_ok(&mut self, sid: u8, cid: u8, tlv: &Tlv, sliced: bool, timeout: Duration, ctx: &mut Ctx<'_>) -> Result<Packet, String> {
        let event = diagnostics::checked(sid, cid);
        if let Some(event) = event { diagnostics::write(event, Out::Started); }
        let reply = self.request(sid, cid, tlv, true, sliced, timeout, ctx);
        if let Some(event) = event { diagnostics::exchange(event, &reply, false); }
        let pkt = reply?;
        d3::check_d3_code(&pkt)?;
        Ok(pkt)
    }

    fn wait_for(&mut self, sid: u8, cid: u8, request: Option<&Tlv>, timeout: Duration, ctx: &mut Ctx<'_>) -> Result<Packet, String> {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            ctx.check_attempt()?;
            if ctx.stop.load(Ordering::Relaxed) {
                return Err("Stopped".into());
            }
            if self.negotiating {
                // In particular, never dispatch unsolicited events or service an unrelated
                // request while verifying a device. Check the original envelope before
                // decrypting so the clock acknowledgement can be matched to its request.
                if let Some(packet)=self.wire_packets()?.into_iter().find(|p|(p.sid,p.cid)==(sid,cid)) {
                    ctx.check_attempt()?;
                    return d3::verified_reply(packet,self.key.as_deref(),self.link.uses_gcm(),request);
                }
                continue;
            }
            if let Some(pos) = self.inbox.iter().position(|p| p.sid == sid && p.cid == cid)
                && let Some(pkt) = self.inbox.remove(pos)
            {
                return Ok(pkt);
            }
            let mut pkts = self.pump()?.into_iter();
            // The same pump services HR, notifications and file transfers.
            // Cancellation/Stop remains available while awaiting other replies.
            self.drive_motion(ctx, false);
            while let Some(pkt) = pkts.next() {
                if pkt.sid == sid && pkt.cid == cid {
                    // A read can end with both the Start result and a report.
                    // Establish ownership before routing subsequent packets.
                    if (sid, cid) == (0x19, 0x01) && self.periodic.phase == PeriodicHr::Starting {
                        self.periodic_start_reply(Some(&pkt), ctx);
                    }
                    for rest in pkts {
                        self.on_unsolicited(rest, ctx);
                    }
                    return Ok(pkt);
                }
                self.on_unsolicited(pkt, ctx);
            }
        }
        Err(format!("Timeout waiting for watch reply {sid:02X}/{cid:02X}"))
    }

    #[allow(clippy::too_many_lines)]
    fn on_unsolicited(&mut self, pkt: Packet, ctx: &mut Ctx<'_>) {
        match (pkt.sid, pkt.cid) {
            // 01/10 PhoneInfo query
            (0x01, 0x10) => {
                if let Some(tlv) = &pkt.tlv
                    && !(tlv.items.len() == 1 && tlv.get_u64(0x7F) == Some(u64::from(RESULT_OK)))
                {
                    let mut ans = Tlv::new();
                    for &(t, _) in &tlv.items {
                        ans = match t {
                            0x00 | 0x0F => ans,
                            0x02 | 0x04 | 0x15 => ans.empty(t),
                            0x08 => ans.str(t, "14"),
                            0x11 => ans.u32(t, 1_600_103_320),
                            _ => ans.u8(t, 0),
                        };
                    }
                    let _ = self.send(0x01, 0x10, &ans, true, false);
                }
            }
            // 1A/06 Account reset prompt -> NEVER confirm!
            (0x1A, 0x06) => ctx.notice("Safety: ignored watch account-reset prompt (1A/06)."),
            (0x19, 0x03) if self.periodic.in_flight() => self.receive_periodic(&pkt, ctx),
            // Archive a direct unsolicited reading only with immutable proof
            // that this authenticated link began Off and never requested HR.
            (0x19, 0x03) if self.authenticated_d3_endpoint && !self.negotiating && !self.reset_link
                && ctx.live_hr.accepts_unrequested(self.passive_epoch) => {
                if let Some(epoch) = self.passive_epoch
                    && !pkt.is_encrypted() && d3::check_d3_code(&pkt).is_ok()
                    && let Some(data) = pkt.tlv.as_ref() {
                    let (readings, _) = Batch::reported(&self.mac_str, data, Source::WithoutRequest, None);
                    if !readings.is_empty() { (ctx.emit)(WatchEvent::WithoutRequest { epoch, readings }); }
                }
            }
            // A packet from an earlier request is not a new reading after pause.
            (0x19, 0x03 | 0x05) if self.hr_ticket.is_none_or(|t| !ctx.live_hr.accepts(t)) => {
                // An unsolicited report alone does not mean Pulse opened a
                // stream on this link. Do not trap the user in a reconnect loop.
                self.publish_live_state(ctx);
            }
            // 19/03 Live Watch-Filtered BPM push (every ~5s; Watch D3 streams continuously without ACK)
            (0x19, 0x03) => {
                if let Some(ticket) = self.hr_ticket
                    && !pkt.is_encrypted() && d3::check_d3_code(&pkt).is_ok()
                    && let Some(data) = pkt.tlv.as_ref() {
                    let (readings, bpm) = Batch::reported(&self.mac_str, data, Source::Direct, None);
                    if let Some(bpm) = bpm {
                        let now = Instant::now();
                        self.last_hr_beat = Some(now);
                        self.last_bpm_03 = Some((bpm, now));
                    }
                    if !readings.is_empty() {
                        (ctx.emit)(WatchEvent::LiveBeat { bpm, intervals: Vec::new(), ticket, readings });
                    }
                }
            }
            // 19/05 Live Background Heart Rate + RR intervals (every ~4s)
            (0x19, 0x05) => {
                if !pkt.is_encrypted() && d3::check_d3_code(&pkt).is_ok()
                    && let Some(tlv) = &pkt.tlv {
                    self.on_hr_rri(tlv, ctx);
                }
            }
            // Feedback alone doesn't identify our call or verify a Stop.
            // While a pattern owns the channel the pulse driver also consumes
            // these packets as cancellation, never as an ACK.
            (0x02, 0x01) => self.call_ambiguous=true,
            (0x02, _) => {}
            // 0B/01 Watch triggered Find My PC
            (0x0B, 0x01) => {
                if ctx.flags.has(WatchFlags::FIND_PC)
                    && pkt.tlv.as_ref().and_then(|t| t.get_u64(0x01)).is_some_and(|v| v != 0)
                {
                    win::play_find_pc_chime();
                    ctx.notice("Watch D3 triggered Find My PC!");
                    let _ = self.send(0x0B, 0x02, &Tlv::new().u8(0x01, 2), true, false);
                }
            }
            // 25/01 & 25/03 PC Media Remote from watch
            (0x25, 0x01 | 0x03) => {
                if ctx.flags.has(WatchFlags::MEDIA_BRIDGE) {
                    let _ = self.send(0x25, pkt.cid, &Tlv::new().u32(0x7F, RESULT_OK), true, false);
                    if pkt.cid == 0x03
                        && let Some(btn) = pkt.tlv.as_ref().and_then(|t| t.get_u64(0x01))
                    {
                        ctx.notice(format!("Watch Media: {}", win::fire_media_button(btn as u8)));
                    }
                    self.push_media(ctx, true);
                }
            }
            // 27/05 WatchfaceConfirm -> ACK only (NEVER push to inbox; stale 27/05 would starve upload loop!)
            (0x27, 0x05) => {
                if let Some(tlv) = &pkt.tlv {
                    let ack = Tlv::new().str(0x01, &tlv.get_str(0x01)).str(0x02, &tlv.get_str(0x02)).u32(0x7F, RESULT_OK);
                    let _ = self.send(0x27, 0x05, &ack, true, false);
                }
            }
            // 34/01 Huawei P2P (BatteryEventMgr + NotificationAppIcon)
            (0x34, 0x01) => {
                self.latch_wrist(&pkt, ctx);
                if let Some(tlv) = &pkt.tlv {
                    let cmd_id = tlv.get_u64(0x01).unwrap_or(0);
                    if cmd_id == 2 {
                        let ack = Tlv::new()
                            .u8(0x01, 3)
                            .u16(0x02, tlv.get_u64(0x02).unwrap_or(0) as u16)
                            .str(0x03, &tlv.get_str(0x04))
                            .str(0x04, &tlv.get_str(0x03))
                            .u32(0x08, 0xCF);
                        let _ = self.send(0x34, 0x01, &ack, true, false);
                    }
                    let src = tlv.get_str(0x03);
                    let dst = tlv.get_str(0x04);
                    if let Some(data) = tlv.get(0x07)
                        && src == "com.huawei.BatteryEventMgr"
                        && self.authenticated_d3_endpoint && !self.negotiating && !self.reset_link
                        && ctx.wrist.current(self.wrist_session) && !pkt.is_encrypted() && d3::check_d3_code(&pkt).is_ok()
                        && let Some(w) = ctx.snap.link.connected_mut()
                    {
                        (ctx.emit)(WatchEvent::Readings(Batch::power(&self.mac_str, data)));
                        if let Some(pv) = proto::json_i64(data, "powerValue")
                            && (0..=100).contains(&pv)
                        {
                            w.battery = Some(pv as u8);
                        }
                        if let Some(chg) = proto::json_str(data, "chargingStatus") {
                            if chg == "ON" { w.wear = WearState::Charging; }
                            else if chg == "OFF" { w.wear = wrist_link::position(ctx.wrist.position()); }
                        }
                        ctx.push();
                    } else if src.contains("NotificationAppIcon") || dst.contains("NotificationAppIcon") {
                        if cmd_id == 2
                            && let Some(data) = tlv.get(0x07)
                        {
                            self.p2p_icon_inbox.push_back(data.to_vec());
                        }
                    }
                }
            }
            // 0F/03 & 0F/04 Watch Weather device query -> ACK OK
            (0x0F, 0x03 | 0x04) => {
                let _ = self.send(0x0F, pkt.cid, &Tlv::new().u32(0x7F, RESULT_OK), true, false);
            }
            // 0x28 FileUpload or 25/09 SongMeta -> queue for upload loop
            (0x28, _) | (0x25, 0x09) => self.inbox.push_back(pkt),
            _ => {}
        }
    }

    fn on_hr_rri(&mut self, tlv: &Tlv, ctx: &mut Ctx<'_>) {
        let Some(ticket) = self.hr_ticket else { return };
        let (mut readings, mut valid) = Batch::intervals(&self.mac_str, &proto::parse_hr_beats(tlv));
        if valid.is_empty() {
            if !readings.is_empty() {
                (ctx.emit)(WatchEvent::LiveBeat { bpm: None, intervals: valid, ticket, readings });
            }
            return;
        }
        self.last_hr_beat = Some(Instant::now());
        valid.sort_unstable();
        let raw_bpm = (60_000.0 / f32::from(valid.get(valid.len() / 2).copied().unwrap_or(800))).round() as u16;
        // Guard against single missed-PPG half-rate spikes when watch-filtered 19/03 is fresh.
        let bpm = match self.last_bpm_03 {
            Some((b03, ts)) if ts.elapsed() <= Duration::from_secs(12) && b03.abs_diff(raw_bpm) > 15 => b03,
            _ => raw_bpm,
        };
        // One derived estimate per batch. Do not copy a cached 19/03
        // fallback into the timeline as a second fresh measurement.
        if bpm == raw_bpm {
            readings.push(Metric::Bpm, i64::from(raw_bpm), Source::Calculated);
        }
        (ctx.emit)(WatchEvent::LiveBeat { bpm: Some(bpm), intervals: valid, ticket, readings });
    }

    // -----------------------------------------------------------------------
    // HiChain Authentication + Mandatory Post-Connect Setup
    // -----------------------------------------------------------------------

    fn hichain_tlv(&self, op: u8, req_id: u64, msg_no: u8, payload: &str, dev_lvl: bool) -> Tlv {
        let msg = if op == 2 { msg_no | 0x10 } else { msg_no };
        let dev = String::from_utf8_lossy(&self.dev_id);
        let mut s = format!(
            "{{\"authForm\":0,\"payload\":{{\"version\":{{\"minVersion\":\"1.0.0\",\"currentVersion\":\"2.0.16\"}},{payload}}},\"groupAndModuleVersion\":\"2.0.1\",\"message\":{msg}"
        );
        if op == 1 {
            let _ = write!(
                s,
                ",\"requestId\":\"{req_id}\",\"groupId\":\"{HICHAIN_GROUP_ID}\",\"groupName\":\"health_group_name\",\"groupOp\":2,\"groupType\":256,\"peerDeviceId\":\"{dev}\",\"connDeviceId\":\"{dev}\",\"appId\":\"com.huawei.health\",\"ownerName\":\"\""
            );
        }
        if dev_lvl {
            s.push_str(",\"isDeviceLevel\":false");
        }
        s.push('}');
        Tlv::new().add(0x01, s.into_bytes()).u8(0x02, op).add(0x03, req_id.to_be_bytes().to_vec())
    }

    fn hichain_step(&mut self, tlv: &Tlv, timeout: Duration, ctx: &mut Ctx<'_>) -> Result<(i8, Vec<u8>), String> {
        let pkt = self.request(0x01, 0x28, tlv, false, true, timeout, ctx)?;
        if !pkt.ok() {
            return Err(format!("HiChain error 0x{:X}", pkt.result_code().unwrap_or(0)));
        }
        let pt = pkt.tlv.as_ref().ok_or("HiChain malformed")?;
        if pt.get(0x04).and_then(|v| v.first().copied()).unwrap_or(1) != 0 {
            return Ok((-1, Vec::new()));
        }
        let raw = pt.get(0x01).ok_or("HiChain missing JSON")?.to_vec();
        if proto::json_str(&raw, "groupErrorMsg").is_some() || proto::json_i64(&raw, "groupErrorMsg").is_some() {
            return Err("Saved Pulse session rejected.".into());
        }
        if let Some(ec) = proto::json_i64(&raw, "errorCode")
            && ec != 0
        {
            return Err(format!("HiChain rejected ({ec})"));
        }
        let step = if proto::json_str(&raw, "isoSalt").is_some() {
            1
        } else if proto::json_str(&raw, "returnCodeMac").is_some() {
            2
        } else if proto::json_str(&raw, "encAuthToken").is_some() {
            3
        } else {
            0
        };
        Ok((step, raw))
    }

    fn run_hichain(&mut self, op: u8, key: &[u8], ctx: &mut Ctx<'_>) -> Result<Vec<u8>, String> {
        let req_id = unix_millis();
        let (mut seed, mut r_self) = ([0u8; 32], [0u8; 16]);
        crypto::random_bytes(&mut seed)?;
        crypto::random_bytes(&mut r_self)?;
        let self_hex = crypto::hex_encode(&self.dev_id);

        let mut p1 = format!(
            "\"isoSalt\":\"{}\",\"peerAuthId\":\"{self_hex}\",\"operationCode\":{op},\"seed\":\"{}\",\"peerUserType\":0",
            crypto::hex_encode(&r_self), crypto::hex_encode(&seed)
        );
        if op == 2 {
            let _ = write!(p1, ",\"pkgName\":\"com.huawei.devicegroupmanage\",\"serviceType\":\"{HICHAIN_GROUP_ID}\",\"keyLength\":32");
        }
        let t1 = self.hichain_tlv(op, req_id, 1, &p1, op == 2);
        let (s1, raw1) = self.hichain_step(&t1, Duration::from_secs(if op == 1 { 90 } else { 12 }), ctx)?;
        if s1 != 1 {
            return Err(format!("HiChain op={op} bad step {s1}"));
        }
        let r_peer = proto::json_str(&raw1, "isoSalt").and_then(|s| crypto::hex_decode(&s)).ok_or("No isoSalt")?;
        let id_peer = proto::json_str(&raw1, "peerAuthId").and_then(|s| crypto::hex_decode(&s)).ok_or("No peerAuthId")?;
        let tok_peer = proto::json_str(&raw1, "token").and_then(|s| crypto::hex_decode(&s)).ok_or("No peer token")?;

        let psk = hmac_sha256(key, &seed)?;
        let exp = hmac_sha256(&psk, &[&r_peer[..], &r_self[..], &self.dev_id[..], &id_peer[..]].concat())?;
        if exp.as_slice() != tok_peer.as_slice() {
            return Err("HiChain watch token mismatch".into());
        }
        let self_tok = hmac_sha256(&psk, &[&r_self[..], &r_peer[..], &id_peer[..], &self.dev_id[..]].concat())?;
        let p2 = format!("\"peerAuthId\":\"{self_hex}\",\"token\":\"{}\"", crypto::hex_encode(&self_tok));
        let t2 = self.hichain_tlv(op, req_id, 2, &p2, op == 2);
        let (s2, raw2) = self.hichain_step(&t2, Duration::from_secs(12), ctx)?;
        if s2 != 2 {
            return Err(format!("HiChain op={op} bad step2 {s2}"));
        }
        let rmac = proto::json_str(&raw2, "returnCodeMac").and_then(|s| crypto::hex_decode(&s)).ok_or("No returnCodeMac")?;
        if hmac_sha256(&psk, &[0, 0, 0, 0])?.as_slice() != rmac.as_slice() {
            return Err("HiChain returnCodeMac mismatch".into());
        }

        let salt = [&r_self[..], &r_peer[..]].concat();
        let iso_key = hkdf_sha256(&psk, &salt, b"hichain_iso_session_key", 32)?;

        let mut auth_tok = None;
        if op == 1 {
            let (mut n3, mut chal) = ([0u8; 12], [0u8; 16]);
            crypto::random_bytes(&mut n3)?;
            crypto::random_bytes(&mut chal)?;
            let enc = aes_gcm_encrypt(&iso_key, &n3, &chal, b"hichain_iso_exchange")?;
            let p3 = format!("\"nonce\":\"{}\",\"encData\":\"{}\"", crypto::hex_encode(&n3), crypto::hex_encode(&enc));
            let t3 = self.hichain_tlv(op, req_id, 3, &p3, false);
            let (s3, raw3) = self.hichain_step(&t3, Duration::from_secs(12), ctx)?;
            if s3 != 3 {
                return Err(format!("HiChain op=1 bad step3 {s3}"));
            }
            let et = proto::json_str(&raw3, "encAuthToken").and_then(|s| crypto::hex_decode(&s)).ok_or("No encAuthToken")?;
            let tn = proto::json_str(&raw3, "nonce").and_then(|s| crypto::hex_decode(&s)).ok_or("No tok nonce")?;
            auth_tok = Some(aes_gcm_decrypt(&iso_key, &tn, &et, &chal)?);
        }

        let mut n4 = [0u8; 12];
        crypto::random_bytes(&mut n4)?;
        let er = aes_gcm_encrypt(&iso_key, &n4, &[0, 0, 0, 0], b"hichain_iso_result")?;
        let p4 = format!("\"nonce\":\"{}\",\"encResult\":\"{}\",\"operationCode\":{op}", crypto::hex_encode(&n4), crypto::hex_encode(&er));
        let t4 = self.hichain_tlv(op, req_id, if op == 1 { 4 } else { 3 }, &p4, false);
        let (s4, _) = self.hichain_step(&t4, Duration::from_secs(12), ctx)?;
        if s4 != -1 {
            return Err(format!("HiChain op={op} did not finish ({s4})"));
        }
        if let Some(tok) = auth_tok {
            Ok(tok)
        } else {
            hkdf_sha256(&iso_key, &salt, b"hichain_return_key", 32)
        }
    }

    fn run_fresh_hichain_pair(&mut self, ctx: &mut Ctx<'_>) -> Result<(Vec<u8>, Vec<u8>), String> {
        ctx.check_attempt()?;
        if ctx.attempt.is_some_and(|gate| gate.deadline.saturating_duration_since(Instant::now()) < Duration::from_secs(60)) {
            return Err("Connection took too long before watch confirmation. Choose Pair watch to retry.".into());
        }
        ctx.snap.link = watch_prompt_after_send(self.send(0x01, 0x2C, &Tlv::new().empty(1), false, false))?;
        ctx.push();
        let pin_pkt = self.wait_for(0x01, 0x2C, None, Duration::from_secs(60), ctx)
            .map_err(|e| if e == "Timeout waiting for watch reply 01/2C" { WATCH_TIMEOUT.to_owned() } else { e })?;
        ctx.check_attempt()?;
        ctx.snap.link = LinkState::Connecting("Checking Watch D3 confirmation.".into());
        ctx.push();
        let pt = pin_pkt.tlv.as_ref().ok_or("PIN reply malformed")?;
        let (ep, iv) = (pt.get(1).ok_or("No PIN")?, pt.get(2).ok_or("No PIN IV")?);
        let pk = proto::digest_secret(self.link.auth_version);
        let pin = if self.link.encrypt_method == 1 { aes_gcm_decrypt(pk, iv, ep, &[])? } else { aes_cbc_decrypt(pk, iv, ep)? };
        let op1_key = sha256(crypto::hex_encode(&pin).as_bytes())?;
        let tok = self.run_hichain(1, &op1_key, ctx)?;
        let key = self.run_hichain(2, &tok, ctx)?;
        Ok((tok, key))
    }

    fn handshake(
        &mut self,
        store: &mut SessionStore,
        explicit: bool,
        token_override: Option<&[u8]>,
        ctx: &mut Ctx<'_>,
    ) -> Result<(), String> {
        let lp = self.request(1,1,&Tlv::new().empty(1).empty(2).empty(3).empty(4),false,false,Duration::from_secs(8),ctx)?;
        d3::check_d3_code(&lp)?;
        let params=lp.tlv.as_ref().ok_or("LinkParams malformed")?;
        if !params.items.iter().any(|(tag,v)|matches!(tag,2|3|5|7|12)&&!v.is_empty()) {
            return Err("Missing D3 link parameters.".into());
        }
        self.link=LinkInfo::parse(params);
        if self.link.support_type != 4 {return Err("Unsupported D3 authentication mode.".into());}
        let mut sn=Tlv::new().u8(1,4).u8(2,1).add(5,self.dev_id.clone()).u8(3,1).u8(4,0)
            .empty(6).str(7,"SM-S918B");
        if self.link.encrypt_method==1 { sn=sn.u8(0x0D,1); }
        let route = d3::select_route(||self.request(1,0x33,&sn,false,false,Duration::from_secs(8),ctx))?;
        ctx.check_attempt()?;
        let mut account=None;
        let saved_tok = token_override.map(ToOwned::to_owned).or_else(|| store.get_token(&self.mac_str));
        let (tok,session_key)=match d3::authorize(route,saved_tok,explicit)? {
            d3::Auth::Pair=>{
                // The watch can replace its key as soon as the PIN flow succeeds.
                // Don't start that operation when the local account is missing.
                let id=load_account_id();
                d3::validated_account(&id)?;
                account=Some(id);
                self.run_fresh_hichain_pair(ctx)?
            },
            d3::Auth::Resume(tok)=>{
                // A failed reconnect never turns into a new pairing on the same socket.
                let key=self.run_hichain(2,&tok,ctx)?;
                (tok,key)
            }
        };
        ctx.check_attempt()?;
        self.key=Some(session_key);
        ctx.snap.link=LinkState::Connecting("Verifying Watch D3 and the saved Huawei ID.".into());
        ctx.push();
        let clock=proto::build_time_sync(unix_secs() as u32,win::local_tz_offset_secs());
        (self.verified_info, self.periodic_supported, self.motion_capable)=d3::post_auth(
            |s,c,t| self.request(s,c,t,true,false,Duration::from_secs(6),ctx),
            ||account.unwrap_or_else(load_account_id),&clock,
        )?;
        ctx.check_attempt()?;
        // Never replace a working entry until the complete authenticated exchange succeeded.
        // When using the Android phone's shared session over Phone Bridge, keep PC's local
        // direct-Bluetooth session untouched so both modes remain cleanly independent.
        if token_override.is_none() && store.get_token(&self.mac_str).as_deref()!=Some(tok.as_slice()) {
            let mut candidate=store.clone();
            candidate.set_token(&self.mac_str,&self.name,&tok);
            ctx.check_attempt()?;
            save_session(&mut candidate).map_err(|_|"Could not save Pulse session.".to_owned())?;
            *store=candidate;
        }
        self.negotiating=false;
        Ok(())
    }

    // -----------------------------------------------------------------------
    // Verified Watch Operations
    // -----------------------------------------------------------------------

    fn enable_notifications(&mut self, ctx: &mut Ctx<'_>) -> Result<(), String> {
        if self.notifications_ready {return Ok(());}
        let nstate = Tlv::new().sub(0x81, &Tlv::new().u8(2, 1).u8(3, 1));
        let _ = self.request_ok(0x02, 0x04, &nstate, false, Duration::from_secs(4), ctx)?;
        // Preserve the owner's watch settings, including silence off the wrist.
        let sw = proto::build_app_switches(proto::BUILTIN_NOTIF_PACKAGES);
        let _ = self.request_ok(0x02, 0x0B, &sw, true, Duration::from_secs(5), ctx)?;
        for &p in proto::BUILTIN_NOTIF_PACKAGES {
            self.registered_pkgs.insert(p.to_owned());
        }
        self.notifications_ready=true;
        Ok(())
    }

    fn refresh_all(&mut self, ctx: &mut Ctx<'_>) {
        let prev_win_notif = ctx
            .snap
            .link
            .connected()
            .map(|c| c.last_win_notif.clone())
            .unwrap_or_default();
        let prev_finding=ctx.snap.link.connected().is_some_and(|w|w.finding);
        static FACE_SESSION:std::sync::atomic::AtomicU64=std::sync::atomic::AtomicU64::new(1);
        let mut w = ConnectedWatch {
            motion: self.motion_snapshot(),
            finding:prev_finding,
            layout_session:FACE_SESSION.fetch_add(1,Ordering::Relaxed),
            name: self.name.clone(),
            mac_str: self.mac_str.clone(),
            contact_device:api::contact_gate::ContactDevice::authenticated(self.authenticated_d3_endpoint,&self.verified_info),
            cipher: if self.link.uses_gcm() { "AES-GCM" } else { "AES-CBC" },
            screen: (408, 480),
            last_win_notif: prev_win_notif,
            bg_hr_active: self.hr_stream.mode() != HrStreamMode::Off,
            live_hr_release: self.hr_stream.release,
            periodic_supported: self.periodic_supported,
            periodic_hr: self.periodic.phase,
            periodic_secs: self.periodic.seconds(),
            live_hr_needs_reconnect: self.hr_stream.release == LiveHrRelease::Unverified && ctx.live_hr.ticket().is_none(),
            ..ConnectedWatch::default()
        };
        if let Ok(p) = self.request(0x01, 0x08, &Tlv::new().empty(1), true, false, Duration::from_secs(4), ctx)
            && !p.is_encrypted() && d3::check_d3_code(&p).is_ok()
            && let Some(b) = p.tlv.as_ref().and_then(|t| t.get_u64(1)).filter(|n| *n <= 100)
        {
            w.battery = Some(b as u8);
            let mut readings = Batch::new(&self.mac_str);
            readings.push(Metric::Battery, b as i64, Source::Battery);
            (ctx.emit)(WatchEvent::Readings(readings));
        }
        w.info = self.verified_info.clone();
        if !w.info.name.is_empty() && !w.info.name.starts_with("com.") {w.name.clone_from(&w.info.name);}
        if ctx.flags.has(WatchFlags::WIN_NOTIFS){let _=self.enable_notifications(ctx);}

        self.snapshot_wrist(&mut w, ctx);
        ctx.snap.link = LinkState::Connected(Box::new(w));
        self.refresh_health(ctx);
        self.refresh_alarms(ctx);
        self.refresh_faces(ctx);
        self.refresh_music(ctx);
        self.refresh_apps(ctx);
        ctx.push();
    }

    fn sync_time(&mut self, ctx: &mut Ctx<'_>) -> Result<(), String> {
        let req = proto::build_time_sync(unix_secs() as u32, win::local_tz_offset_secs());
        let _ = self.request_ok(0x01, 0x05, &req, false, Duration::from_secs(5), ctx)?;
        Ok(())
    }

    fn refresh_health(&mut self, ctx: &mut Ctx<'_>) {
        if let Ok(p) = self.request(0x07, 0x03, &Tlv::new().empty(1), true, false, Duration::from_secs(4), ctx)
            && !p.is_encrypted() && d3::check_d3_code(&p).is_ok()
            && let (Some(t), Some(w)) = (&p.tlv, ctx.snap.link.connected_mut())
        {
            w.totals_valid = t.get(0x81).and_then(Tlv::parse).is_some_and(|rows| {
                rows.items.iter().any(|(id,data)| *id==0x83 && Tlv::parse(data).is_some_and(|row| row.get_u64(5).is_some() && row.get_u64(6).is_some()))
            });
            let (readings, [steps, calories, distance]) = Batch::totals(&self.mac_str, t);
            if w.totals_valid {
                w.totals = FitnessTotals {
                    steps: steps.unwrap_or_default(), calories: calories.unwrap_or_default(),
                    distance_m: distance.unwrap_or_default(),
                };
            }
            (ctx.emit)(WatchEvent::Readings(readings));
        }
        let now = unix_secs() as u32;
        let cnt_req = Tlv::new().empty(0x81).u32(3, now.saturating_sub(86_400)).u32(4, now);
        if let Ok(p) = self.request(0x07, 0x0A, &cnt_req, true, false, Duration::from_secs(4), ctx)
            && let Some(cnt) = p.tlv.as_ref().and_then(|t| t.get(0x81)).and_then(Tlv::parse).and_then(|c| c.get_u64(2))
            && cnt > 0 && cnt <= u64::from(u16::MAX) + 1
        {
            for idx in cnt.saturating_sub(3)..cnt {
                let sreq = Tlv::new().sub(0x81, &Tlv::new().u16(2, idx as u16));
                if let Ok(sp) = self.request(0x07, 0x0B, &sreq, true, false, Duration::from_secs(4), ctx)
                    && !sp.is_encrypted() && d3::check_d3_code(&sp).is_ok()
                    && let (Some(st), Some(w)) = (&sp.tlv, ctx.snap.link.connected_mut())
                {
                    let (readings, (spo2, rhr)) = Batch::archive(&self.mac_str, idx as u16, st);
                    (ctx.emit)(WatchEvent::Readings(readings));
                    if spo2.is_some() { w.spo2 = spo2; }
                    if rhr.is_some() { w.rest_hr = rhr; }
                }
            }
        }
        self.last_health = Instant::now();
    }

    fn refresh_alarms(&mut self, ctx: &mut Ctx<'_>) {
        if let Ok(p) = self.request(0x08, 0x03, &Tlv::new().empty(1), true, false, Duration::from_secs(4), ctx)
            && let (Some(t), Some(w)) = (&p.tlv, ctx.snap.link.connected_mut())
        {
            w.alarms = proto::parse_alarms(t);
        }
    }

    fn refresh_faces(&mut self, ctx: &mut Ctx<'_>) {
        if let Ok(p) = self.request(0x27, 0x02, &Tlv::new().u8(1, 1).u8(2, 1), true, false, Duration::from_secs(6), ctx)
            && let Some(t) = &p.tlv
        {
            let mut faces = proto::parse_faces(t);
            if !faces.is_empty() {
                let mut inner = Tlv::new();
                for f in &faces {
                    inner = inner.sub(0x82, &Tlv::new().str(3, &f.name).str(4, &f.version).empty(6));
                }
                if let Ok(np) = self.request(0x27, 0x06, &Tlv::new().sub(0x81, &inner), true, true, Duration::from_secs(6), ctx)
                    && let Some(nt) = &np.tlv
                {
                    proto::merge_face_names(&mut faces, nt);
                }
            }
            if let Some(w) = ctx.snap.link.connected_mut() {
                w.faces = faces;
            }
        }
        self.refresh_gallery_state(ctx);
    }

    fn refresh_gallery_state(&mut self, ctx: &mut Ctx<'_>) {
        if let Some(w)=ctx.snap.link.connected_mut(){w.layout_rows.clear();}
        let mut rreq = Tlv::new();
        for t in [1u8, 2, 3, 4, 8, 9, 0x0A, 0x0B, 0x11, 0x12, 0x13] { rreq = rreq.empty(t); }
        if let Ok(p) = self.request(0x27, 0x08, &rreq, true, false, Duration::from_secs(5), ctx)
            && let (Some(t), Some(w)) = (&p.tlv, ctx.snap.link.connected_mut())
        {
            let (max_n, photos) = proto::parse_gallery_photos(t);
            w.gallery_max = max_n;
            w.gallery_photos = photos;
            w.gallery_layout = proto::parse_gallery_layout(t);
            studio_sync::observe(w,false,t);
        }
        let mut vreq = Tlv::new();
        for t in 1u8..=0x15 { vreq = vreq.empty(t); }
        if let Ok(p) = self.request(0x27, 0x0F, &vreq, true, false, Duration::from_secs(5), ctx)
            && let (Some(t), Some(w)) = (&p.tlv, ctx.snap.link.connected_mut())
        {
            let (max_n, videos) = proto::parse_gallery_videos(t);
            w.video_max = max_n;
            w.presets_visible = videos.iter().any(|v| !v.is_custom() && !v.hidden);
            w.gallery_videos = videos;
            w.video_layout = proto::parse_video_layout(t);
            studio_sync::observe(w,true,t);
        }
    }

    fn refresh_music(&mut self, ctx: &mut Ctx<'_>) {
        let mut frame_count = 1u16;
        if let Ok(p) = self.request(0x25, 0x04, &Tlv::new().empty(1).empty(2).empty(3).empty(4).empty(5), true, false, Duration::from_secs(4), ctx)
            && let Some(t) = &p.tlv
        {
            frame_count = (t.get_u64(1).unwrap_or(1) as u16).clamp(1, 250);
            if let Some(w) = ctx.snap.link.connected_mut() {
                let raw = t.get_u64(2).unwrap_or(0) as u32;
                w.music_free_mb = if raw > 16_384 { raw / 1024 } else { raw };
            }
        }
        let mut all_songs = Vec::new();
        let mut end_frame = 65_535u16;
        for frame in 0..frame_count {
            let Ok(p) = self.request(0x25, 0x05, &Tlv::new().u16(1, frame).u16(4, end_frame), true, false, Duration::from_secs(4), ctx) else {
                break;
            };
            let Some(t) = &p.tlv else { break };
            let page = proto::parse_music(t);
            if page.is_empty() {
                break;
            }
            if page.len() == 2 && let Some(second) = page.get(1) {
                end_frame = second.id;
            }
            for s in page {
                if !all_songs.iter().any(|e: &proto::WatchSong| e.id == s.id) {
                    all_songs.push(s);
                }
            }
        }
        if let Some(w) = ctx.snap.link.connected_mut() {
            w.songs = all_songs;
        }
    }

    fn refresh_apps(&mut self, ctx: &mut Ctx<'_>) {
        if let Ok(p) = self.request(0x2A, 0x06, &Tlv::new().empty(1), true, false, Duration::from_secs(4), ctx)
            && let (Some(t), Some(w)) = (&p.tlv, ctx.snap.link.connected_mut())
        {
            let (lbl, sw, sh) = proto::parse_app_params(t);
            w.app_os_info = lbl;
            if sw >= 120 && sh >= 120 { w.screen = (sw, sh); }
        }
        if let Ok(p) = self.request(0x2A, 0x03, &Tlv::new().empty(1), true, false, Duration::from_secs(4), ctx)
            && let (Some(t), Some(w)) = (&p.tlv, ctx.snap.link.connected_mut())
        {
            w.apps = proto::parse_apps(t);
        }
    }

    fn close_hr_stream(&mut self, ctx: &mut Ctx<'_>) {
        let bpm = self.hr_stream.mode() == HrStreamMode::SilentBpm;
        let Some(cmd) = self.hr_stream.begin_stop() else { return };
        self.wrist_ticket = None;
        self.hr_ticket = None;
        self.last_hr_beat = None;
        self.last_bpm_03 = None;
        self.publish_live_state(ctx);
        let owner = if self.periodic.phase == PeriodicHr::Stopping { Sub::Interval } else { Sub::LiveHr };
        record(owner, Op::Stop, Out::Started);
        let reply = self.request(0x19, 0x01, &cmd, true, false, Duration::from_secs(3), ctx);
        self.hr_stream.stop_result(reply.as_ref().ok());
        diagnostics::exchange((owner, Op::Stop), &reply, false);
        if bpm && self.hr_stream.release == LiveHrRelease::Acknowledged {
            self.periodic_supported = true;
        }
        self.last_hr_open = None;
        self.last_hr_attempt = Some(Instant::now());
        self.hr_backoff = Duration::from_secs(3);
        self.publish_live_state(ctx);
    }

    fn close_link(mut self) {
        if let Some(cmd) = self.hr_stream.begin_stop() {
            // On link close we only attempt a write, not a confirmed release.
            let write = self.send(0x19, 0x01, &cmd, true, false);
            let owner = if self.periodic.in_flight() { Sub::Interval } else { Sub::LiveHr };
            record(owner, Op::Stop, diagnostics::result(&write, Out::Sent));
        }
        self.rfcomm.close_now();
    }

    fn publish_live_state(&self, ctx: &mut Ctx<'_>) {
        let active = self.hr_stream.mode() != HrStreamMode::Off;
        let release = self.hr_stream.release;
        let reconnect = release == LiveHrRelease::Unverified
            && (ctx.live_hr.ticket().is_none() || self.periodic.phase == PeriodicHr::Paused
                || ctx.wrist.manual_live_resume());
        let off_wrist = ctx.wrist.position() == Some(wrist::Position::Off);
        let live_paused = ctx.wrist.manual_live_resume();
        if let Some(w) = ctx.snap.link.connected_mut()
            && (w.bg_hr_active != active || w.live_hr_needs_reconnect != reconnect
                || w.off_wrist != off_wrist || w.live_wrist_paused != live_paused
                || w.live_hr_release != release || w.periodic_hr != self.periodic.phase
                || w.periodic_supported != self.periodic_supported || w.periodic_secs != self.periodic.seconds())
        {
            w.bg_hr_active = active;
            w.off_wrist = off_wrist;
            w.live_wrist_paused = live_paused;
            w.wrist_epoch = ctx.wrist.interruption();
            w.live_hr_release = release;
            w.periodic_hr = self.periodic.phase;
            w.periodic_secs = self.periodic.seconds();
            w.periodic_supported = self.periodic_supported;
            w.live_hr_needs_reconnect = reconnect;
            ctx.push();
        }
    }

    fn maintain_bg_hr(&mut self, ctx: &mut Ctx<'_>) {
        if !self.authenticated_d3_endpoint || self.negotiating || self.reset_link { return; }
        if self.service_periodic(ctx, false) { return; }
        self.settle_wrist(ctx);
        let ticket = self.live_request(ctx);
        if self.hr_ticket != ticket {
            self.hr_ticket = ticket;
            self.last_bpm_03 = None;
            self.last_hr_beat = None;
            self.publish_live_state(ctx);
        }
        let cooling = self.last_hr_attempt.is_some_and(|t| t.elapsed() < self.hr_backoff);
        let silent = self.last_hr_open.is_some_and(|t| t.elapsed() >= Duration::from_secs(45))
            && self.last_hr_beat.is_none_or(|t| t.elapsed() >= Duration::from_secs(45));
        let want = match live::intent(ticket, ctx.flags, self.hr_stream.mode(), cooling, silent) {
            live::Intent::Paused | live::Intent::Switch => return self.close_hr_stream(ctx),
            live::Intent::Wait => return,
            // A reply without a result can still precede valid reports.
            // Keep the existing silence window. Do not treat reports as ownership.
            live::Intent::Open(_) if self.last_hr_open.is_some() && !silent => return,
            live::Intent::Open(want) => want,
        };
        let gate = ctx.live_hr;
        let Some(permit) = ctx.wrist.permit(self.wrist_session, wrist::Purpose::Live) else {return};
        let Some(result) = gate.open(ticket, want, |sid, cid, body| {
            self.wrist_ticket = Some(permit);
            self.passive_epoch = None;
            self.last_hr_attempt = Some(Instant::now());
            record(Sub::LiveHr, Op::Start, Out::Started);
            self.request_ok(sid, cid, body, false, Duration::from_secs(4), ctx)
        }) else { return };
        self.hr_stream.start_result(want, result.as_ref().ok());
        diagnostics::exchange((Sub::LiveHr, Op::Start), &result, false);
        if self.hr_stream.mode() == HrStreamMode::Off { self.wrist_ticket = None; }
        if result.is_ok() {
            self.last_hr_open = Some(Instant::now());
        }
        self.hr_backoff = Duration::from_secs(15);
        // Off may arrive while the start is in flight. Its ACK belongs only
        // to this Session. Release it here before starting any other operation.
        if gate.ticket().is_none() || self.wrist_revoked(ctx) {
            self.hr_ticket = None;
            self.last_bpm_03 = None;
            self.last_hr_beat = None;
            self.close_hr_stream(ctx);
        }
        self.publish_live_state(ctx);
    }

    fn push_media(&mut self, ctx: &mut Ctx<'_>, force: bool) {
        // The Windows metadata query may synchronously join a WinRT task.
        // Leave the control ACKs active but do not enter it during capture.
        #[cfg(feature="arm-source")]
        if self.arm.active(){ return; }
        if !ctx.flags.has(WatchFlags::MEDIA_BRIDGE) || (!force && self.last_media.elapsed() < Duration::from_secs(3)) {
            return;
        }
        self.last_media = Instant::now();
        let (artist, title, playing) = win::query_now_playing().unwrap_or_default();
        let sig = format!("{artist}|{title}|{playing}");
        let label = if title.is_empty() {
            "Idle".into()
        } else {
            let st = if playing { "Playing" } else { "Paused" };
            if artist.is_empty() { format!("{st} · {title}") } else { format!("{st} · {artist} — {title}") }
        };
        if let Some(w) = ctx.snap.link.connected_mut()
            && w.now_playing != label
        {
            w.now_playing = label;
            ctx.push();
        }
        if (force || sig != self.last_media_sig) && !title.is_empty() {
            self.last_media_sig = sig;
            let _ = self.send(0x25, 0x02, &proto::build_music_info(&artist, &title, playing), true, false);
        }
    }

    fn send_notification(
        &mut self,
        style: NotifStyle,
        title: &str,
        text: &str,
        ctx: &mut Ctx<'_>,
    ) -> Result<String, String> {
        self.notif_seq = self.notif_seq.wrapping_add(1).max(100);
        let t = if title.trim().is_empty() { "Nyades Pulse" } else { title.trim() };
        let tlv = proto::build_notification(
            self.notif_seq,
            style,
            None,
            t,
            text.trim(),
            unix_secs(),
            unix_millis(),
        );
        if let Err(error)=self.request_ok(0x02, 0x01, &tlv, true, Duration::from_secs(5), ctx) {
            self.call_ambiguous=true; return Err(error);
        }
        Ok(format!("Watch D3 replied to the {} notification. Check your watch.", style.label()))
    }

    /// Plays a short, bounded per-zone tactile haptic pattern on Watch D3 using the
    /// proven `02/01` incoming->offhook->idle->delete sequence so every contact zone
    /// feels distinct without leaving a lingering call prompt on the watch screen.
    fn play_touch_haptic(
        &mut self,
        pat: crate::call::Pattern,
        ctx: &mut Ctx<'_>,
    ) -> Result<(), String> {
        let reps = pat.repeats.clamp(1, 2);
        let on_ms = u64::from(pat.on_ms.clamp(120, 800));
        let gap_ms = u64::from(pat.gap_ms.min(350));
        for rep in 0..reps {
            self.notif_seq = self.notif_seq.wrapping_add(1).max(100);
            let id = self.notif_seq;
            let ring = proto::build_call_state(id, 0x01, unix_secs(), unix_millis());
            if let Err(e) = self.request_ok(0x02, 0x01, &ring, true, Duration::from_secs(3), ctx) {
                self.call_ambiguous = true;
                return Err(e);
            }
            thread::sleep(Duration::from_millis(on_ms));
            let offhook = proto::build_call_state(id, 0x0C, unix_secs(), unix_millis());
            let _ = self.request_ok(0x02, 0x01, &offhook, true, Duration::from_secs(2), ctx);
            let idle = proto::build_call_state(id, 0x0D, unix_secs(), unix_millis());
            let _ = self.request_ok(0x02, 0x01, &idle, true, Duration::from_secs(2), ctx);
            let del = proto::build_delete_notification(id);
            let _ = self.request_ok(0x02, 0x06, &del, true, Duration::from_secs(2), ctx);
            if rep + 1 < reps && gap_ms > 0 {
                thread::sleep(Duration::from_millis(gap_ms));
            }
        }
        Ok(())
    }

    fn send_win_toast(&mut self, toast: &win::WinToast, ctx: &mut Ctx<'_>) -> Result<(), String> {
        self.notif_seq = self.notif_seq.wrapping_add(1).max(100);
        let t = if toast.title.trim().is_empty() { toast.app.as_str() } else { toast.title.trim() };
        let spec = proto::NotifSpec {
            id: self.notif_seq,
            ntype: toast.ntype,
            pkg: &toast.pkg,
            cat: toast.cat,
            app_name: &toast.app,
            title: t,
            text: toast.body.trim(),
        };
        let tlv = proto::build_notification_spec(&spec, unix_secs(), unix_millis());
        if let Err(error)=self.request_ok(0x02, 0x01, &tlv, true, Duration::from_secs(5), ctx){
            self.call_ambiguous=true; return Err(error);
        }
        Ok(())
    }

    fn next_p2p_seq(&mut self) -> u16 {
        self.p2p_seq = if self.p2p_seq >= 32_765 { 1 } else { self.p2p_seq + 1 };
        self.p2p_seq
    }

    fn wait_p2p_icon_reply(&mut self, timeout: Duration, ctx: &mut Ctx<'_>) -> Option<Vec<u8>> {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if ctx.stop.load(Ordering::Relaxed) {
                return None;
            }
            #[cfg(feature="arm-source")]
            if self.arm.active(){ self.drive_motion(ctx,false); }
            if let Some(msg) = self.p2p_icon_inbox.pop_front() {
                return Some(msg);
            }
            match self.pump() {
                Ok(pkts) => {
                    for p in pkts {
                        self.on_unsolicited(p, ctx);
                    }
                }
                Err(_) => return None,
            }
        }
        None
    }

    fn ensure_app_registered(&mut self, pkg: &str, ctx: &mut Ctx<'_>) {
        if self.registered_pkgs.contains(pkg) {
            return;
        }
        let sw = proto::build_app_switches(&[pkg]);
        if self.request_ok(0x02, 0x0B, &sw, false, Duration::from_secs(4), ctx).is_ok() {
            self.registered_pkgs.insert(pkg.to_owned());
        }
    }

    fn send_p2p_icon_json(&mut self, json: &[u8]) -> Result<(), String> {
        let seq = self.next_p2p_seq();
        let pkt = proto::build_p2p_icon_packet(seq, json);
        self.send(0x34, 0x01, &pkt, true, true)
    }

    fn ensure_app_icon(&mut self, toast: &win::WinToast, ctx: &mut Ctx<'_>) {
        // Keep ordinary notification bodies and their ACKs flowing, but
        // defer optional icon extraction and P2P upload until a later toast.
        #[cfg(feature="arm-source")]
        if self.arm.active(){ return; }
        if !toast.allow_native_icon || self.synced_icon_pkgs.contains(&toast.pkg) {
            return;
        }
        let Some(probe_bgra) = win::extract_app_icon_bgra(&toast.primary_id, &toast.icon_uri, 96, 96) else {
            self.synced_icon_pkgs.insert(toast.pkg.clone());
            return;
        };
        let hash = proto::p2p_icon_hash(&toast.pkg, &probe_bgra);
        self.p2p_icon_inbox.clear();
        let query = proto::build_p2p_icon_query_json(&toast.pkg, &toast.app, &hash);
        if self.send_p2p_icon_json(&query).is_err() {
            return;
        }
        for _ in 0..3u8 {
            let Some(reply) = self.wait_p2p_icon_reply(Duration::from_millis(2800), ctx) else {
                break;
            };
            let msg_type = proto::json_i64(&reply, "msgType").unwrap_or(0);
            let ret_code = proto::json_i64(&reply, "retCode").unwrap_or(0);
            if msg_type == 6001 {
                if matches!(ret_code, 10004 | 10005) {
                    break;
                }
                if matches!(ret_code, 10001..=10003) {
                    let iw = proto::json_i64(&reply, "iconWidth").unwrap_or(96).clamp(24, 192) as u32;
                    let ih = proto::json_i64(&reply, "iconHeight").unwrap_or(96).clamp(24, 192) as u32;
                    let bgra = win::extract_app_icon_bgra(&toast.primary_id, &toast.icon_uri, iw, ih)
                        .unwrap_or_else(|| win::resize_bgra_alpha(&probe_bgra, 96, 96, iw, ih));
                    let bin = proto::encode_photo_bin(iw as u16, ih as u16, &bgra, 0);
                    let fname = proto::p2p_icon_filename(&hash, &toast.pkg, ret_code);
                    let meta = UploadMeta::P2p {
                        src_pkg: proto::P2P_ICON_SRC_PKG,
                        dst_pkg: proto::P2P_ICON_DST_PKG,
                        src_fp: proto::P2P_ICON_SRC_FP,
                        dst_fp: proto::P2P_ICON_DST_FP,
                    };
                    match self.upload_file(&bin, &fname, 7, meta, "Icon", ctx) {
                        Ok(()) => {
                            let done_code = proto::p2p_icon_done_code(ret_code);
                            let done_json = proto::build_p2p_icon_result_json(&toast.pkg, &hash, done_code);
                            if self.send_p2p_icon_json(&done_json).is_err() {
                                break;
                            }
                        }
                        Err(_) => {
                            let err_json = proto::build_p2p_icon_result_json(&toast.pkg, &hash, 10009);
                            let _ = self.send_p2p_icon_json(&err_json);
                            break;
                        }
                    }
                    continue;
                }
                break;
            }
            if msg_type == 6002 {
                break;
            }
        }
        self.synced_icon_pkgs.insert(toast.pkg.clone());
    }

    fn poll_win_notifs(&mut self, ctx: &mut Ctx<'_>) {
        if !ctx.flags.has(WatchFlags::WIN_NOTIFS) {
            self.notif_watcher.reset_watermark();
            return;
        }
        if self.last_notif_poll.elapsed() < Duration::from_millis(1200) {
            return;
        }
        self.last_notif_poll = Instant::now();
        if ctx.flags.has(WatchFlags::NOTIF_DND_FULLSCREEN) && win::is_fullscreen_app_active() {
            let _ = self.notif_watcher.poll(); // advance watermark so queued toasts don't flood after exiting game
            return;
        }
        let toasts = self.notif_watcher.poll();
        for toast in toasts {
            if ctx.flags.has(WatchFlags::NOTIF_MESSENGERS_ONLY)
                && !matches!(toast.cat, "msg" | "email")
            {
                continue;
            }
            self.ensure_app_registered(&toast.pkg, ctx);
            self.ensure_app_icon(&toast, ctx);
            let short_title: String = toast.title.chars().take(40).collect();
            match self.send_win_toast(&toast, ctx) {
                Ok(()) => {
                    let summary = format!("{} · {}", toast.app, short_title);
                    if let Some(w) = ctx.snap.link.connected_mut() {
                        w.last_win_notif = summary;
                    }
                    ctx.push();
                }
                Err(_) => break,
            }
        }
    }

    fn push_weather_live(&mut self, wx: &LiveWeather, ctx: &mut Ctx<'_>) -> Result<String, String> {
        // Watch D3 commits weather reliably on the second full 0F/09..0F/08 cycle.
        let now = unix_secs() as u32;
        for cycle in 0u32..2 {
            let ts = now.saturating_add(cycle);
            let _ = self.request_ok(0x0F, 0x09, &Tlv::new().u8(1, 3), false, Duration::from_secs(4), ctx)?;
            self.drain_brief(1000, ctx);
            let _ = self.request_ok(0x0F, 0x05, &Tlv::new().u8(1, 0), false, Duration::from_secs(4), ctx)?;
            let _ = self.request(0x0F, 0x02, &Tlv::new().empty(1), true, false, Duration::from_secs(4), ctx);
            let _ = self.request(0x0F, 0x06, &Tlv::new().empty(1), true, false, Duration::from_secs(4), ctx);
            let _ = self.request(0x0F, 0x0A, &Tlv::new().empty(1), true, false, Duration::from_secs(4), ctx);
            let _ = self.request_ok(0x0F, 0x01, &proto::build_weather_current_live(wx, ts), false, Duration::from_secs(5), ctx)?;
            let _ = self.request_ok(0x0F, 0x08, &proto::build_weather_forecast_live(wx, ts), true, Duration::from_secs(6), ctx)?;
            if cycle == 0 {
                self.drain_brief(700, ctx);
            }
        }
        let summary = format!("{} · {}°C ({}°/{}° · {}% RH)", wx.city, wx.temp_c, wx.low_c, wx.high_c, wx.humidity);
        if let Some(w) = ctx.snap.link.connected_mut() {
            w.last_weather.clone_from(&summary);
        }
        ctx.push();
        Ok(format!("Weather pushed ({summary}) — confirmed by Watch D3."))
    }

    fn push_weather(&mut self, city: &str, temp_c: i8, icon: u8, ctx: &mut Ctx<'_>) -> Result<String, String> {
        let wx = LiveWeather {
            city: city.to_owned(),
            temp_c,
            low_c: temp_c.saturating_sub(3),
            high_c: temp_c.saturating_add(3),
            humidity: 55,
            wind_kmh: 12,
            icon,
            hourly: Vec::new(),
            daily: Vec::new(),
        };
        self.push_weather_live(&wx, ctx)
    }

    fn fetch_and_push_live_weather(&mut self, city: &str, ctx: &mut Ctx<'_>) -> Result<String, String> {
        let wx = win::fetch_live_weather(city, unix_secs() as u32)?;
        (ctx.emit)(WatchEvent::LiveWeather { city: wx.city.clone(), temp_c: wx.temp_c, icon: wx.icon });
        self.push_weather_live(&wx, ctx)
    }

    fn upload_file(
        &mut self,
        data: &[u8],
        fname: &str,
        ftype: u8,
        meta: UploadMeta<'_>,
        label: &str,
        ctx: &mut Ctx<'_>,
    ) -> Result<(), String> {
        ctx.cancel_transfer.store(false, Ordering::Relaxed);
        let resume_hr = self.hr_stream.mode() == HrStreamMode::ActiveRri;
        if resume_hr {
            self.close_hr_stream(ctx);
        }
        let show_ui = !matches!(meta, UploadMeta::P2p { .. });
        let res = self.upload_file_inner(data, fname, ftype, meta, label, ctx);
        if show_ui {
            if let Some(w) = ctx.snap.link.connected_mut() {
                w.transfer = TransferState::Idle;
            }
            ctx.push();
        }
        if resume_hr && !self.reset_link {
            self.last_hr_open = None;
            self.last_hr_attempt = Some(Instant::now());
            self.hr_backoff = Duration::from_secs(7);
        }
        res
    }

    fn build_upload_info(fname: &str, size: usize, ftype: u8, meta: UploadMeta<'_>) -> Tlv {
        let mut info = Tlv::new().str(1, fname).u32(2, size as u32).u8(3, ftype);
        if ftype == 1 {
            let (wn, wv) = fname.split_once('_').unwrap_or((fname, "1.0.0"));
            info = info.str(5, wn).str(6, wv);
        }
        if let UploadMeta::P2p { src_pkg, dst_pkg, src_fp, dst_fp } = meta {
            info = info
                .str(0x08, src_pkg)
                .str(0x09, dst_pkg)
                .empty(0x0A)
                .str(0x0B, src_fp)
                .str(0x0C, dst_fp);
        }
        info
    }

    fn wait_music_post_meta(&mut self, title: &str, artist: &str, ctx: &mut Ctx<'_>) {
        // Watch D3 sends 25/09 song-metadata query AFTER 28/07 completes to register the track!
        let wait_end = Instant::now() + Duration::from_millis(3500);
        while Instant::now() < wait_end {
            if let Some(pos) = self.inbox.iter().position(|p| p.sid == 0x25 && p.cid == 0x09)
                && let Some(mp) = self.inbox.remove(pos)
                && let Some(mt) = &mp.tlv
            {
                let idx = mt.get_u64(1).unwrap_or(0) as u16;
                let ans = Tlv::new()
                    .u16(1, idx)
                    .str(3, &title.chars().take(72).collect::<String>())
                    .str(4, &artist.chars().take(54).collect::<String>());
                let _ = self.send(0x25, 0x09, &ans, true, false);
                self.drain_brief(450, ctx);
                break;
            }
            if let Ok(ps) = self.pump() {
                for p in ps {
                    self.on_unsolicited(p, ctx);
                }
            } else {
                break;
            }
        }
    }

    #[allow(clippy::too_many_lines)]
    fn upload_file_inner(
        &mut self,
        data: &[u8],
        fname: &str,
        ftype: u8,
        meta: UploadMeta<'_>,
        label: &str,
        ctx: &mut Ctx<'_>,
    ) -> Result<(), String> {
        let show_ui = !matches!(meta, UploadMeta::P2p { .. });
        let hash = sha256(data)?;
        let info = Self::build_upload_info(fname, data.len(), ftype, meta);
        if show_ui {
            if let Some(w) = ctx.snap.link.connected_mut() {
                w.transfer = TransferState::Running { label: format!("{label}…"), pct: 1 };
            }
            ctx.push();
        }
        let _ = self.request_ok(0x28, 0x02, &info, true, Duration::from_secs(10), ctx)?;

        let (mut fid, mut unit, mut enc_chunks, mut last_pct) = (0u8, 200usize, true, 1u8);
        let stall_limit = if show_ui { Duration::from_secs(20) } else { Duration::from_secs(8) };
        let deadline = Instant::now() + if show_ui { Duration::from_secs(180) } else { Duration::from_secs(15) };
        let mut last_activity = Instant::now();
        while Instant::now() < deadline {
            if ctx.stop.load(Ordering::Relaxed) || (show_ui && ctx.cancel_transfer.load(Ordering::Relaxed)) {
                let _ = self.send(0x28, 0x08, &Tlv::new().u8(1, fid).u32(0x7F, 0x0001_86A1), true, false);
                let _ = self.send(0x28, 0x07, &Tlv::new().u32(0x7F, 0x0001_86A1).u8(1, fid), true, false);
                self.reset_link = true;
                return Err("Transfer cancelled — clearing Watch D3 screen…".into());
            }
            if last_activity.elapsed() >= stall_limit {
                let _ = self.send(0x28, 0x08, &Tlv::new().u8(1, fid).u32(0x7F, 0x0001_86A1), true, false);
                let _ = self.send(0x28, 0x07, &Tlv::new().u32(0x7F, 0x0001_86A1).u8(1, fid), true, false);
                if show_ui {
                    self.reset_link = true;
                }
                return Err(format!("Transfer stalled at {last_pct}%."));
            }
            let pkt = if let Some(pos) = self.inbox.iter().position(|p| p.sid == 0x28 || (p.sid == 0x25 && p.cid == 0x09))
                && let Some(p) = self.inbox.remove(pos)
            {
                p
            } else {
                let mut ps = self.pump()?;
                if ps.is_empty() {
                    continue;
                }
                let mut chosen = None;
                for p in ps.drain(..) {
                    if chosen.is_none() && (p.sid == 0x28 || (p.sid == 0x25 && p.cid == 0x09)) {
                        chosen = Some(p);
                    } else {
                        self.on_unsolicited(p, ctx);
                    }
                }
                let Some(first) = chosen else { continue };
                first
            };
            if pkt.sid == 0x25 && pkt.cid == 0x09 {
                last_activity = Instant::now();
                if let (Some(t), UploadMeta::Music(title, artist)) = (&pkt.tlv, meta) {
                    let idx = t.get_u64(1).unwrap_or(0) as u16;
                    let ans = Tlv::new()
                        .u16(1, idx)
                        .str(3, &title.chars().take(72).collect::<String>())
                        .str(4, &artist.chars().take(54).collect::<String>());
                    self.send(0x25, 0x09, &ans, true, false)?;
                }
                continue;
            }
            if pkt.sid != 0x28 {
                self.on_unsolicited(pkt, ctx);
                continue;
            }
            last_activity = Instant::now();
            let Some(tlv) = pkt.tlv.as_ref() else { continue };
            match pkt.cid {
                0x03 => {
                    fid = tlv.get(1).and_then(|v| v.first().copied()).unwrap_or(0);
                    self.send(0x28, 0x03, &Tlv::new().u8(1, fid).add(3, hash.to_vec()), true, false)?;
                }
                0x04 => {
                    unit = (tlv.get_u64(5).unwrap_or(200) as usize).max(32);
                    let no_enc = tlv.get_u64(9) == Some(1);
                    enc_chunks = !no_enc;
                    let mut ack = Tlv::new().u32(0x7F, RESULT_OK).u8(1, fid);
                    if no_enc { ack = ack.u8(9, 1); }
                    self.send(0x28, 0x04, &ack, true, false)?;
                }
                0x05 => {
                    let off = tlv.get_u64(2).unwrap_or(0) as usize;
                    let sz = tlv.get_u64(3).unwrap_or(0) as usize;
                    let end = off.saturating_add(sz).min(data.len());
                    if let Some(seg) = data.get(off..end) {
                        for (idx, piece) in seg.chunks(unit).enumerate() {
                            if ctx.cancel_transfer.load(Ordering::Relaxed) {
                                break;
                            }
                            let mut pl = Vec::with_capacity(6 + piece.len());
                            pl.push(fid);
                            pl.push((idx & 0xFF) as u8);
                            pl.extend_from_slice(&((off + idx * unit) as u32).to_be_bytes());
                            pl.extend_from_slice(piece);
                            self.send_raw(0x28, 0x06, &pl, enc_chunks, true)?;
                        }
                    }
                    let pct = ((end as u64 * 100) / data.len().max(1) as u64).min(100) as u8;
                    if show_ui && (pct >= last_pct + 4 || pct == 100) {
                        last_pct = pct;
                        if let Some(w) = ctx.snap.link.connected_mut() {
                            w.transfer = TransferState::Running { label: format!("{label}…"), pct };
                        }
                        ctx.push();
                    }
                }
                0x07 => {
                    let _ = self.send(0x28, 0x07, &Tlv::new().u32(0x7F, RESULT_OK).u8(1, fid), true, false);
                    if let UploadMeta::Music(title, artist) = meta {
                        self.wait_music_post_meta(title, artist, ctx);
                    }
                    return Ok(());
                }
                0x08 => {
                    let code = tlv.get_u64(0x7F).unwrap_or(0);
                    return Err(format!("Watch rejected upload (code {code})"));
                }
                _ => {}
            }
        }
        self.reset_link = true;
        Err("File upload timed out — Watch D3 screen cleared.".into())
    }

    fn drain_brief(&mut self, ms: u64, ctx: &mut Ctx<'_>) {
        let end = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < end {
            if let Ok(pkts) = self.pump() {
                #[cfg(feature="arm-source")]
                if self.arm.active(){ self.drive_motion(ctx,false); }
                for p in pkts {
                    self.on_unsolicited(p, ctx);
                }
            } else {
                break;
            }
        }
    }

    fn push_studio_photo(&mut self, design: &ScreenDesign, ctx: &mut Ctx<'_>) -> Result<String, String> {
        ctx.cancel_transfer.store(false, Ordering::Relaxed);
        let resume_hr = self.hr_stream.mode() == HrStreamMode::ActiveRri;
        if resume_hr {
            self.close_hr_stream(ctx);
        }
        self.inbox.retain(|p| p.sid != 0x28);

        let (sw, sh) = ctx.snap.link.connected().map_or((408, 480), |w| w.screen);
        if let Some(w) = ctx.snap.link.connected_mut() {
            w.transfer = TransferState::Running { label: format!("Rendering '{}'…", design.name), pct: 1 };
        }
        ctx.push();
        let bgra = studio::render_watch_photo_408x480(design, sw, sh).inspect_err(|_| {
            if let Some(w) = ctx.snap.link.connected_mut() { w.transfer = TransferState::Idle; }
            ctx.push();
        })?;

        let mut rreq = Tlv::new();
        for t in [1u8, 2, 3, 4, 8, 9, 0x0A, 0x0B, 0x11, 0x12, 0x13] { rreq = rreq.empty(t); }
        let gread = self.request(0x27, 0x08, &rreq, true, false, Duration::from_secs(6), ctx)?;
        let (max_n, mut photos) = gread.tlv.as_ref().map_or((20, Vec::new()), proto::parse_gallery_photos);
        let opt = gread.tlv.as_ref().and_then(|t| t.get_u64(0x0B)).map_or(1, |v| v as i32);
        let bin = proto::encode_photo_bin(sw, sh, &bgra, opt);

        let cap = usize::from(max_n.max(1));
        while photos.len() >= cap {
            photos.remove(0);
        }
        let norm = design.layout.normalized();
        let pname = format!("{}.png", unix_millis());
        photos.push(proto::GalleryPhoto {
            index: photos.len() as u8,
            name: pname,
            layout: norm.pos,
            color: norm.color.clone(),
        });
        let save_tlv = proto::build_gallery_save(&photos, &norm);
        let _ = self.request_ok(0x27, 0x09, &save_tlv, true, Duration::from_secs(8), ctx)?;

        let freq = self.wait_for(0x28, 0x01, None, Duration::from_secs(10), ctx).inspect_err(|_| {
            if let Some(w) = ctx.snap.link.connected_mut() { w.transfer = TransferState::Idle; }
            ctx.push();
        })?;
        let ft = freq.tlv.as_ref().ok_or("Gallery 28/01 malformed")?;
        let rname = ft.get_str(1);
        let rtype = ft.get_u64(2).unwrap_or(3) as u8;
        let mut rep = Tlv::new().str(1, &rname).u8(2, rtype);
        if let Some(res) = ft.get(5) { rep = rep.add(5, res.to_vec()); }
        self.send(0x28, 0x01, &rep.u32(0x7F, RESULT_OK), true, false)?;

        let res = self.upload_file(&bin, &rname, rtype, UploadMeta::None, &format!("Uploading '{}'", design.name), ctx);
        if resume_hr && !self.reset_link {
            self.last_hr_open = None;
            self.last_hr_attempt = Some(Instant::now());
            self.hr_backoff = Duration::from_secs(7);
        }
        res?;
        self.drain_brief(550, ctx);
        if let Some(pf) = ctx.snap.link.connected().and_then(|w| w.faces.iter().find(|f| f.is_photo())).cloned() {
            let _ = self.request(0x27, 0x03, &Tlv::new().str(1, &pf.name).str(2, &pf.version).u8(3, 1), true, false, Duration::from_secs(6), ctx);
        }
        self.refresh_faces(ctx);
        ctx.push();
        let total = ctx.snap.link.connected().map_or(1, |w| w.gallery_photos.len());
        Ok(format!("Screen '{}' uploaded ({total}/{max_n}) & activated on Watch D3!", design.name))
    }

    fn apply_studio_layout(&mut self, is_video: bool, layout: &WatchFaceLayout, ctx: &mut Ctx<'_>) -> Result<String, String> {
        let norm = layout.normalized();
        if is_video {
            let mut vreq = Tlv::new();
            for t in 1u8..=0x15 { vreq = vreq.empty(t); }
            let vread = self.request(0x27, 0x0F, &vreq, true, false, Duration::from_secs(6), ctx)?;
            let (_, videos) = vread.tlv.as_ref().map_or((11, Vec::new()), proto::parse_gallery_videos);
            if videos.is_empty() {
                return Err("No videos on Watch D3 yet — push a video screen first.".into());
            }
            let _ = self.request_ok(0x27, 0x10, &proto::build_video_save(&videos, &norm), true, Duration::from_secs(8), ctx)?;
            if let Some(vf) = ctx.snap.link.connected().and_then(|w| w.faces.iter().find(|f| f.is_video())).cloned() {
                let _ = self.request(0x27, 0x03, &Tlv::new().str(1, &vf.name).str(2, &vf.version).u8(3, 1), true, false, Duration::from_secs(5), ctx);
            }
        } else {
            let mut rreq = Tlv::new();
            for t in [1u8, 2, 3, 4, 8, 9, 0x0A, 0x0B, 0x11, 0x12, 0x13] { rreq = rreq.empty(t); }
            let gread = self.request(0x27, 0x08, &rreq, true, false, Duration::from_secs(6), ctx)?;
            let (_, photos) = gread.tlv.as_ref().map_or((20, Vec::new()), proto::parse_gallery_photos);
            if photos.is_empty() {
                return Err("No photos in Watch D3 Gallery yet — push a photo screen first.".into());
            }
            let _ = self.request_ok(0x27, 0x09, &proto::build_gallery_save(&photos, &norm), true, Duration::from_secs(8), ctx)?;
            if let Some(pf) = ctx.snap.link.connected().and_then(|w| w.faces.iter().find(|f| f.is_photo())).cloned() {
                let _ = self.request(0x27, 0x03, &Tlv::new().str(1, &pf.name).str(2, &pf.version).u8(3, 1), true, false, Duration::from_secs(5), ctx);
            }
        }
        self.drain_brief(350, ctx);
        self.refresh_gallery_state(ctx);
        ctx.push();
        Ok(format!(
            "Sent {} layout · Style {} · {}. Check the watch to confirm.",
            if is_video { "Video" } else { "Photo" },
            norm.style,
            WatchFaceLayout::pos_name(norm.pos),
        ))
    }

    fn delete_gallery_photo(&mut self, name: &str, ctx: &mut Ctx<'_>) -> Result<String, String> {
        let mut rreq = Tlv::new();
        for t in [1u8, 2, 3, 4, 8, 9, 0x0A, 0x0B, 0x11, 0x12, 0x13] { rreq = rreq.empty(t); }
        let gread = self.request(0x27, 0x08, &rreq, true, false, Duration::from_secs(6), ctx)?;
        let (_, photos) = gread.tlv.as_ref().map_or((20, Vec::new()), proto::parse_gallery_photos);
        let cur_layout = gread.tlv.as_ref().map_or_else(WatchFaceLayout::default, proto::parse_gallery_layout);
        let kept: Vec<_> = photos.into_iter().filter(|p| p.name != name).collect();
        if kept.is_empty() {
            return Err("Keep at least 1 photo in Watch D3 Gallery.".into());
        }
        let _ = self.request_ok(0x27, 0x09, &proto::build_gallery_save(&kept, &cur_layout), true, Duration::from_secs(8), ctx)?;
        self.drain_brief(350, ctx);
        self.refresh_gallery_state(ctx);
        ctx.push();
        Ok(format!("Removed photo {name} from Watch D3 Gallery ({} left).", kept.len()))
    }

    fn reorder_gallery_photo(&mut self, name: &str, up: bool, ctx: &mut Ctx<'_>) -> Result<String, String> {
        let mut rreq = Tlv::new();
        for t in [1u8, 2, 3, 4, 8, 9, 0x0A, 0x0B, 0x11, 0x12, 0x13] { rreq = rreq.empty(t); }
        let gread = self.request(0x27, 0x08, &rreq, true, false, Duration::from_secs(6), ctx)?;
        let (_, mut photos) = gread.tlv.as_ref().map_or((20, Vec::new()), proto::parse_gallery_photos);
        let cur_layout = gread.tlv.as_ref().map_or_else(WatchFaceLayout::default, proto::parse_gallery_layout);
        let Some(pos) = photos.iter().position(|p| p.name == name) else {
            return Err("Photo not found on watch.".into());
        };
        let target = if up { pos.saturating_sub(1) } else { (pos + 1).min(photos.len().saturating_sub(1)) };
        if target == pos {
            return Ok("Already at boundary.".into());
        }
        photos.swap(pos, target);
        let _ = self.request_ok(0x27, 0x09, &proto::build_gallery_save(&photos, &cur_layout), true, Duration::from_secs(8), ctx)?;
        self.drain_brief(300, ctx);
        self.refresh_gallery_state(ctx);
        ctx.push();
        Ok(format!("Moved photo to slot #{}.", target + 1))
    }

    fn push_studio_video(&mut self, design: &ScreenDesign, ctx: &mut Ctx<'_>) -> Result<String, String> {
        if design.bg_path.is_empty() {
            return Err("Choose a video or GIF in Background tab first.".into());
        }
        ctx.cancel_transfer.store(false, Ordering::Relaxed);
        let resume_hr = self.hr_stream.mode() == HrStreamMode::ActiveRri;
        if resume_hr {
            self.close_hr_stream(ctx);
        }
        self.inbox.retain(|p| p.sid != 0x28);

        let (sw, sh) = ctx.snap.link.connected().map_or((408, 480), |w| w.screen);
        let secs = design.clip_secs.clamp(2, 10);
        if let Some(w) = ctx.snap.link.connected_mut() {
            w.transfer = TransferState::Running { label: format!("Encoding {secs}s {sw}×{sh} H.264…"), pct: 1 };
        }
        ctx.push();
        let overlay = studio::render_video_overlay_png(design, sw, sh);
        let mp4_bytes = win::transcode_watch_video_at_speed(
            Path::new(&design.bg_path),
            u32::from(sw),
            u32::from(sh),
            design.crop,
            secs,
            overlay.as_deref(),
            design.speed_pct,
        )
        .inspect_err(|_| {
            if let Some(w) = ctx.snap.link.connected_mut() { w.transfer = TransferState::Idle; }
            ctx.push();
        })?;
        let mut vreq = Tlv::new();
        for t in 1u8..=0x15 { vreq = vreq.empty(t); }
        let vread = self.request(0x27, 0x0F, &vreq, true, false, Duration::from_secs(6), ctx)?;
        let (max_n, mut videos) = vread.tlv.as_ref().map_or((11, Vec::new()), proto::parse_gallery_videos);
        let mp4_name = win::format_video_timestamp_mp4();
        if videos.iter().any(|v| v.mp4==mp4_name) {
            if let Some(w)=ctx.snap.link.connected_mut(){w.transfer=TransferState::Idle;}
            ctx.push();
            return Err("The new video ID is already in use. Try again in a moment.".into());
        }
        while videos.len() >= usize::from(max_n) {
            if let Some(pos) = videos.iter().rposition(proto::GalleryVideo::is_custom) {
                videos.remove(pos);
            } else {
                if let Some(w) = ctx.snap.link.connected_mut() { w.transfer = TransferState::Idle; }
                ctx.push();
                return Err(format!("Watch video slots full ({max_n}/{max_n}) — remove a custom video first."));
            }
        }
        let norm = design.layout.normalized();
        for v in &mut videos {
            v.png.clear();
            v.pos = norm.pos;
            if v.is_custom() {
                v.kind = 2;
                v.hidden = false;
            } else {
                v.kind = 1;
                v.hidden = true;
            }
        }
        videos.insert(0, proto::GalleryVideo {
            index: 1,
            mp4: mp4_name.clone(),
            kind: 2,
            png: String::new(),
            hidden: false,
            style: norm.style,
            pos: norm.pos,
            color: norm.color.clone(),
        });
        let save_tlv = proto::build_video_save(&videos, &norm);
        let _ = self.request_ok(0x27, 0x10, &save_tlv, true, Duration::from_secs(8), ctx)?;

        let freq = self.wait_for(0x28, 0x01, None, Duration::from_secs(10), ctx).inspect_err(|_| {
            if let Some(w) = ctx.snap.link.connected_mut() { w.transfer = TransferState::Idle; }
            ctx.push();
        })?;
        let ft = freq.tlv.as_ref().ok_or("Video 28/01 malformed")?;
        let rname = ft.get_str(1);
        let rtype = ft.get_u64(2).unwrap_or(0x0A) as u8;
        let mut rep = Tlv::new().str(1, &rname).u8(2, rtype);
        if let Some(res) = ft.get(5) { rep = rep.add(5, res.to_vec()); }
        self.send(0x28, 0x01, &rep.u32(0x7F, RESULT_OK), true, false)?;

        let res = self.upload_file(&mp4_bytes, &rname, rtype, UploadMeta::None, &format!("Uploading '{}'", design.name), ctx);
        if resume_hr && !self.reset_link {
            self.last_hr_open = None;
            self.last_hr_attempt = Some(Instant::now());
            self.hr_backoff = Duration::from_secs(7);
        }
        res?;
        self.drain_brief(650, ctx);
        if let Some(vf) = ctx.snap.link.connected().and_then(|w| w.faces.iter().find(|f| f.is_video())).cloned() {
            let _ = self.request(0x27, 0x03, &Tlv::new().str(1, &vf.name).str(2, &vf.version).u8(3, 1), true, false, Duration::from_secs(6), ctx);
        }
        self.refresh_faces(ctx);
        ctx.push();
        if let Some(w)=ctx.snap.link.connected(){
            let matches=w.gallery_videos.iter().filter(|v|v.kind==2&&v.mp4==mp4_name).count();
            if studio::thumbs::confirmed(&mp4_name,&rname,matches) {
                studio::thumbs::uploaded(&w.mac_str,&mp4_name,mp4_bytes);
            }else{
                // Failed verification (including remote rename) must not identify an old poster.
                studio::thumbs::remove(&w.mac_str,&mp4_name);
            }
        }
        let total = ctx.snap.link.connected().map_or(1, |w| w.gallery_videos.len());
        Ok(format!("Video screen '{}' uploaded to slot #1 ({total}/{max_n}) & activated!", design.name))
    }

    fn delete_gallery_video(&mut self, mp4_name: &str, ctx: &mut Ctx<'_>) -> Result<String, String> {
        let mut vreq = Tlv::new();
        for t in 1u8..=0x15 { vreq = vreq.empty(t); }
        let vread = self.request(0x27, 0x0F, &vreq, true, false, Duration::from_secs(6), ctx)?;
        let (_, videos) = vread.tlv.as_ref().map_or((11, Vec::new()), proto::parse_gallery_videos);
        let cur_layout = vread.tlv.as_ref().map_or_else(WatchFaceLayout::default, proto::parse_video_layout);
        let mut kept: Vec<_> = videos.into_iter().filter(|v| !v.is_custom() || v.mp4 != mp4_name).collect();
        let has_custom = kept.iter().any(proto::GalleryVideo::is_custom);
        for v in &mut kept {
            v.png.clear();
            if v.is_custom() {
                v.kind = 2;
                v.hidden = false;
            } else {
                v.kind = 1;
                v.hidden = has_custom;
            }
        }
        let _ = self.request_ok(0x27, 0x10, &proto::build_video_save(&kept, &cur_layout), true, Duration::from_secs(8), ctx)?;
        studio::thumbs::remove(&self.mac_str,mp4_name);
        self.drain_brief(350, ctx);
        self.refresh_gallery_state(ctx);
        ctx.push();
        Ok(format!("Removed video {mp4_name} from Watch D3."))
    }

    fn reorder_gallery_video(&mut self, mp4_name: &str, up: bool, ctx: &mut Ctx<'_>) -> Result<String, String> {
        let mut vreq = Tlv::new();
        for t in 1u8..=0x15 { vreq = vreq.empty(t); }
        let vread = self.request(0x27, 0x0F, &vreq, true, false, Duration::from_secs(6), ctx)?;
        let (_, mut videos) = vread.tlv.as_ref().map_or((11, Vec::new()), proto::parse_gallery_videos);
        let cur_layout = vread.tlv.as_ref().map_or_else(WatchFaceLayout::default, proto::parse_video_layout);
        let custom_idxs: Vec<usize> = videos.iter().enumerate().filter(|(_, v)| v.is_custom()).map(|(i, _)| i).collect();
        let Some(ci) = custom_idxs.iter().position(|&idx| videos.get(idx).is_some_and(|v| v.mp4 == mp4_name)) else {
            return Err("Custom video not found.".into());
        };
        let target_ci = if up { ci.saturating_sub(1) } else { (ci + 1).min(custom_idxs.len().saturating_sub(1)) };
        if target_ci == ci {
            return Ok("Already at boundary.".into());
        }
        if let (Some(&a), Some(&b)) = (custom_idxs.get(ci), custom_idxs.get(target_ci)) {
            videos.swap(a, b);
        }
        let _ = self.request_ok(0x27, 0x10, &proto::build_video_save(&videos, &cur_layout), true, Duration::from_secs(8), ctx)?;
        self.drain_brief(300, ctx);
        self.refresh_gallery_state(ctx);
        ctx.push();
        Ok(format!("Moved video to slot #{}.", target_ci + 1))
    }

    fn toggle_preset_videos(&mut self, show: bool, ctx: &mut Ctx<'_>) -> Result<String, String> {
        let mut vreq = Tlv::new();
        for t in 1u8..=0x15 { vreq = vreq.empty(t); }
        let vread = self.request(0x27, 0x0F, &vreq, true, false, Duration::from_secs(6), ctx)?;
        let (_, mut videos) = vread.tlv.as_ref().map_or((11, Vec::new()), proto::parse_gallery_videos);
        let cur_layout = vread.tlv.as_ref().map_or_else(WatchFaceLayout::default, proto::parse_video_layout);
        for v in &mut videos {
            v.png.clear();
            if !v.is_custom() {
                v.kind = 1;
                v.hidden = !show;
            }
        }
        let _ = self.request_ok(0x27, 0x10, &proto::build_video_save(&videos, &cur_layout), true, Duration::from_secs(8), ctx)?;
        self.drain_brief(300, ctx);
        self.refresh_gallery_state(ctx);
        ctx.push();
        Ok(if show { "Built-in watch videos shown.".into() } else { "Built-in watch videos hidden.".into() })
    }

    fn install_hwt(&mut self, path: &str, replace: bool, ctx: &mut Ctx<'_>) -> Result<String, String> {
        let bin = win::extract_watchface_bin(Path::new(path))?;
        self.refresh_faces(ctx);
        if replace {
            let target = ctx.snap.link.connected()
                .and_then(|w| w.faces.iter().find(|f| f.is_replaceable()).cloned())
                .ok_or("No replaceable store watch face on watch. Download 1 free face in Huawei Health first, or use Gallery Photo.")?;
            let nver = proto::bump_version(&target.version).ok_or("Cannot bump face version")?;
            let _ = self.request_ok(0x27, 0x03, &Tlv::new().str(1, &target.name).str(2, &nver).u8(3, 1), false, Duration::from_secs(8), ctx)?;
            let up = format!("{}_{nver}", target.name);
            self.upload_file(&bin, &up, 1, UploadMeta::None, "Replacing watch face", ctx)?;
            thread::sleep(Duration::from_secs(2));
            self.refresh_faces(ctx);
            ctx.push();
            Ok(format!("Replaced '{}' ({} KB).", target.display_name(), bin.len() / 1024))
        } else {
            let mut r = [0u8; 4];
            let _ = crypto::random_bytes(&mut r);
            let num = 200_000_000 + (u32::from_le_bytes(r) % 99_999_999);
            let up = format!("{num}_1.0.0");
            self.upload_file(&bin, &up, 1, UploadMeta::None, "Uploading .hwt face", ctx)?;
            thread::sleep(Duration::from_secs(2));
            self.refresh_faces(ctx);
            ctx.push();
            if ctx.snap.link.connected().is_some_and(|w| w.faces.iter().any(|f| f.name == num.to_string())) {
                Ok(format!("Installed {up} on Watch D3!"))
            } else {
                Ok("Uploaded 100%, but HarmonyOS 7.0 requires a replaceable store slot or Gallery Photo.".into())
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Worker Main Loop & Command Dispatch
// ---------------------------------------------------------------------------

fn resolve_watch(store: &SessionStore, gate: win::ConnectGate<'_>) -> Result<(u64, String), String> {
    if store.blocked {return Err("Saved Pulse session unreadable. Original file kept.".into());}
    if !store.last_addr.is_empty() {
        let mac = parse_mac(&store.last_addr).filter(|m| *m != 0)
            .ok_or("Windows pairing failed: check the saved Watch D3 in Bluetooth settings.")?;
        let name = if store.last_name.is_empty() { "HUAWEI WATCH D3".into() } else { store.last_name.clone() };
        return Ok((mac, name));
    }
    win::find_paired_d3(gate)
}

fn retry_transport(error: &str) -> bool {
    // Restore an out-of-range Bluetooth or transient Wi-Fi Bridge drop, but never
    // loop on an auth/PIN failure, a declined prompt, or an interrupted pairing ceremony.
    error.contains("WSA 10060")
        || error.contains("WSA 10054")
        || error.contains("Could not reach Phone Bridge")
        || error.contains("Phone Bridge keepalive timed out")
        || error.contains("Phone Bridge disconnected")
        || error.contains("Phone Bridge read closed")
}

fn watch_prompt_after_send(write: Result<(), String>) -> Result<LinkState, String> {
    write?;
    Ok(LinkState::Pairing(AWAIT_WATCH.into()))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ConnectMode {
    Auto,
    ExplicitPair,
    RepairBluetooth,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct BridgeTarget {
    enabled: bool,
    host: String,
    port: u16,
    pin: String,
}

fn connect_watch(store: &mut SessionStore, mode: ConnectMode, bridge: &BridgeTarget, ctx: &mut Ctx<'_>) -> Result<Session, String> {
    let gate = win::ConnectGate {
        stop: ctx.stop,
        cancelled: ctx.cancel_connect,
        // Per-operation limits below are shorter. Bound the complete attempt
        // too, including discovery, authentication and the initial refresh.
        deadline: Instant::now() + Duration::from_secs(if mode == ConnectMode::Auto { 45 } else { 150 }),
    };
    gate.check()?;
    ctx.attempt = Some(gate);
    let result = open_watch(store, mode, bridge, ctx, gate);
    ctx.attempt = None;
    result
}

fn open_watch(
    store: &mut SessionStore, mode: ConnectMode, bridge: &BridgeTarget, ctx: &mut Ctx<'_>, gate: win::ConnectGate<'_>,
) -> Result<Session, String> {
    let explicit_pair = mode != ConnectMode::Auto;
    let (mac, name, stream, shared_cred) = if bridge.enabled {
        ctx.snap.link = LinkState::Connecting(format!("Connecting via Phone Bridge ({}:{})…", bridge.host, bridge.port));
        ctx.push();
        record(Sub::Bluetooth, Op::OpenChannel, Out::Started);
        let res = crate::phone_bridge::connect_rfcomm(&bridge.host, bridge.port, &bridge.pin, gate);
        record(Sub::Bluetooth, Op::OpenChannel, diagnostics::result(&res, Out::Ok));
        let (mac, name, bstream, cred) = res?;
        if !explicit_pair && cred.is_none() && store.get_token(&format_mac(mac)).is_none() {
            bstream.close_now();
            return Err(PAIR_REQUIRED.into());
        }
        (mac, name, RfcommStream::from_bridge(bstream), cred)
    } else {
        ctx.snap.link = LinkState::Connecting("Searching for Watch D3 in Windows Bluetooth…".into());
        ctx.push();
        record(Sub::Bluetooth, Op::Resolve, Out::Started);
        let watch = resolve_watch(store, gate);
        record(Sub::Bluetooth, Op::Resolve, diagnostics::result(&watch, Out::Ok));
        let (mac, name) = watch?;
        ctx.snap.link = LinkState::Connecting(if mode == ConnectMode::RepairBluetooth {
            "Resetting old Windows Bluetooth pairing…".into()
        } else {
            "Checking Windows Bluetooth pairing…".into()
        });
        ctx.push();
        record(Sub::Bluetooth, Op::CheckWindowsPairing, Out::Started);
        let windows_bond = if mode == ConnectMode::RepairBluetooth {
            win::repair_os_pairing(mac, gate, |stage, pairing_prompt| {
                ctx.snap.link = if pairing_prompt {
                    LinkState::Pairing(AWAIT_WINDOWS.into())
                } else {
                    LinkState::Connecting(stage.to_owned())
                };
                ctx.push();
            })
        } else {
            win::ensure_os_paired(mac, explicit_pair, gate, || {
                ctx.snap.link = LinkState::Pairing(AWAIT_WINDOWS.into());
                ctx.push();
            })
        };
        record(Sub::Bluetooth, Op::CheckWindowsPairing, diagnostics::result(&windows_bond, Out::Ok));
        windows_bond?;
        if !explicit_pair && store.get_token(&format_mac(mac)).is_none() {
            return Err(PAIR_REQUIRED.into());
        }
        gate.check()?;
        ctx.snap.link = LinkState::Connecting("Opening RFCOMM.".into());
        ctx.push();
        record(Sub::Bluetooth, Op::OpenChannel, Out::Started);
        let stream = if explicit_pair {
            RfcommStream::connect_after_repair(mac, gate, |attempt| {
                if attempt > 1 {
                    ctx.snap.link =
                        LinkState::Connecting(format!("Opening RFCOMM (attempt {attempt})…"));
                    ctx.push();
                }
            })
        } else {
            RfcommStream::connect(mac, gate)
        };
        record(Sub::Bluetooth, Op::OpenChannel, diagnostics::result(&stream, Out::Ok));
        (mac, name, stream?, None)
    };
    let active_dev_id = shared_cred
        .as_ref()
        .map_or(store.device_id.as_str(), |c| c.device_id.as_str());
    let mut sess = Session::new(stream, active_dev_id, mac, name);
    ctx.snap.link = LinkState::Connecting("Checking the saved Pulse connection.".into());
    ctx.push();
    record(Sub::Bluetooth, Op::Authenticate, Out::Started);
    let verified = sess.handshake(
        store,
        explicit_pair,
        shared_cred.as_ref().map(|c| c.token.as_slice()),
        ctx,
    );
    record(Sub::Bluetooth, Op::Authenticate, diagnostics::result(&verified, Out::Ok));
    verified?;
    gate.check()?;
    ctx.snap.link = LinkState::Connecting("Syncing watch telemetry…".into());
    ctx.push();
    // ensure_os_paired already verified Classic address, model family and bond.
    // Re-use that evidence only after the encrypted handshake and account checks.
    // A user-facing name is not a second transport authorization.
    sess.authenticated_d3_endpoint=true;
    if sess.motion_allowed() { sess.motion.supported(); }
    sess.bind_wrist(ctx);
    // A report on a fresh link that never requested a stream is not a
    // report from a link that started live HR and then turned it off.
    sess.passive_epoch = ctx.live_hr.off_generation();
    sess.refresh_all(ctx);
    gate.check()?;
    Ok(sess)
}

pub(crate) fn reconnect_due(auto:bool,now:Instant,next_try:Instant)->bool { auto && now>=next_try }

#[allow(clippy::too_many_lines, clippy::cognitive_complexity)]
fn worker_loop(
    rx: &mpsc::Receiver<WatchCmd>,
    stop: &AtomicBool,
    cancel_transfer: &AtomicBool,
    cancel_connect: &AtomicBool,
    pair_pending:&AtomicBool,
    live_hr: &LiveHrGate,
    initial_flags: WatchFlags,
    initial_city: String,
    emit: &Arc<dyn Fn(WatchEvent) + Send + Sync>,
) {
    let mut store = load_session();
    let mut ctx = Ctx {
        wrist: wrist::WristGate::default(),
        paused_ticket: None,
        live_hr,
        snap: WatchSnapshot::default(),
        flags: initial_flags,
        weather_city: initial_city,
        stop,
        cancel_transfer,
        cancel_connect,
        attempt: None,
        emit,
    };
    ctx.push();

    let mut active: Option<Session> = None;
    let mut bridge = BridgeTarget {
        enabled: false,
        host: String::new(),
        port: crate::phone_bridge::DEFAULT_PORT,
        pin: String::new(),
    };
    // Process-only: no profile changes. No discovery, pairing or retry timer
    // can start the radio until an explicit Connect or Pair watch action.
    let mut auto = crate::Launch::current().is_ok_and(|mode|mode.auto);
    let mut next_try = Instant::now();
    let mut connecting = Op::Connect;

    while !stop.load(Ordering::Relaxed) {
        while let Ok(cmd) = rx.try_recv() {
            #[cfg(feature="arm-source")]
            if let WatchCmd::StartArm(submission)=cmd {
                if let Some(s)=active.as_mut() { s.begin_arm(submission,&mut ctx); }
                else { submission.lease.finish(); }
                continue;
            }
            if let WatchCmd::StartMotion(req)=cmd {
                if let Some(s)=active.as_mut() { s.begin_motion(req,&mut ctx); }
                else {req.finish();}
                continue;
            }
            // The full gallery transaction uses its own strict envelope
            // reader. Finish the current sensor job before it takes the link.
            #[cfg(feature="arm-source")]
            if matches!(cmd, WatchCmd::AutoLayout(_)) && let Some(s)=active.as_mut() && s.arm.active(){
                s.end_motion(&mut ctx);
            }
            if let Some(s)=active.as_mut() && s.sensor_active() {
                if matches!(cmd, WatchCmd::Disconnect | WatchCmd::Connect | WatchCmd::ForgetSession
                    | WatchCmd::PairWatch | WatchCmd::RepairBluetooth | WatchCmd::RefreshAll | WatchCmd::CallPulse(_)
                    | WatchCmd::FindWatch(true) | WatchCmd::FetchLiveWeather(_)
                    | WatchCmd::PushStudioPhoto(_) | WatchCmd::PushStudioVideo(_)
                    | WatchCmd::InstallHwt { .. } | WatchCmd::UploadMusic(_) | WatchCmd::InstallApp(_)) {
                    s.end_motion(&mut ctx);
                } else {
                    s.drive_motion(&mut ctx, false);
                }
            }
            if let Some(s) = active.as_mut() { s.settle_wrist(&mut ctx); }
            if let WatchCmd::ResumeLive { session, interruption } = cmd {
                if let Some(s) = active.as_mut() {
                    s.resume_live_from_ui(&mut ctx, session, interruption);
                }
                continue;
            }
            // Do not leave an interval request open across blocking operations.
            if let Some(s) = active.as_mut() && s.periodic.in_flight() {
                s.finish_periodic(&mut ctx);
            }
            match cmd {
                WatchCmd::SetWatchPrefs { flags, weather_city } => {
                    let prev_wn = ctx.flags.has(WatchFlags::WIN_NOTIFS);
                    ctx.flags = flags;
                    ctx.weather_city = weather_city;
                    if let Some(s) = active.as_mut() {
                        // Do not replay notifications that arrived while mirroring was
                        // disabled, even if a pending manual Stop defers permission and I/O.
                        let changed = prev_wn != flags.has(WatchFlags::WIN_NOTIFS);
                        if changed { s.notif_watcher.reset_watermark(); }
                        if s.call_timer.active().is_some() {continue;}
                        s.maintain_bg_hr(&mut ctx);
                        s.push_media(&mut ctx, true);
                        if changed && flags.has(WatchFlags::WIN_NOTIFS) {
                            let _ = s.enable_notifications(&mut ctx);
                            let _ = s.notif_watcher.poll();
                        }
                    }
                }
                WatchCmd::SaveAccountId(_) | WatchCmd::ClearAccountId => {
                    let edit=if let WatchCmd::SaveAccountId(ref id)=cmd {
                        AccountEdit::Save(id)
                    }else{AccountEdit::Clear};
                    match config::data_dir().and_then(|dir|persist_account_id(&dir,edit)) {
                        Ok(saved)=>{
                            ctx.snap.account_edited(saved);
                            ctx.push();
                            ctx.notice(if saved{"Huawei ID saved on this PC."}else{"Huawei ID cleared from this PC."});
                        }
                        Err(e)=>ctx.notice(e),
                    }
                }
                WatchCmd::SelectWatch { mac, name } => {
                    store.last_addr = mac;
                    store.last_name = name.clone();
                    let _ = save_session(&mut store);
                    auto = true;
                    if let Some(s) = active.take() { s.close_link(); }
                    connecting = Op::Reconnect;
                    next_try = Instant::now();
                    ctx.notice(format!("Selected {name} — connecting…"));
                }
                WatchCmd::SetBridgeTarget { enabled, host, port, pin } => {
                    let next = BridgeTarget { enabled, host, port, pin };
                    if bridge != next {
                        bridge = next;
                        if let Some(s) = active.take() {
                            s.close_link();
                            ctx.snap.link = LinkState::Disconnected("Transport mode changed. Choose Connect to link.".into());
                            ctx.push();
                        }
                    }
                }
                WatchCmd::ForgetSession => {
                    let mut candidate=store.clone();
                    let selected=candidate.last_addr.clone();
                    candidate.tokens.retain(|(mac,_)|!mac.eq_ignore_ascii_case(&selected));
                    candidate.last_addr.clear();
                    candidate.last_name.clear();
                    let saved = save_session(&mut candidate);
                    record(Sub::Bluetooth, Op::ForgetSession, diagnostics::result(&saved, Out::Ok));
                    if saved.is_err(){
                        ctx.notice("Could not forget the Pulse session. The previous session was kept.");
                        continue;
                    }
                    store=candidate;
                    if let Some(s)=active.take(){s.rfcomm.close_now();}
                    auto=false;
                    ctx.snap.link=LinkState::Disconnected("Pulse session removed. Windows pairing was kept.".into());
                    ctx.push();
                    ctx.notice("Forgot the selected Pulse session on this PC.");
                }
                WatchCmd::Disconnect => {
                    auto = false;
                    ctx.cancel_connect.store(false, Ordering::Release);
                    if let Some(s) = active.take() { s.close_link(); }
                    record(Sub::Bluetooth, Op::Disconnect, Out::Complete);
                    ctx.snap.link = LinkState::Disconnected("Disconnected. Choose Connect watch to retry.".into());
                    ctx.push();
                }
                WatchCmd::Connect => {
                    auto = true;
                    connecting = if let Some(s) = active.take() { s.close_link(); Op::Reconnect } else { Op::Connect };
                    next_try = Instant::now();
                }
                WatchCmd::PairWatch | WatchCmd::RepairBluetooth => {
                    let repair = matches!(cmd, WatchCmd::RepairBluetooth);
                    let mode = if repair { ConnectMode::RepairBluetooth } else { ConnectMode::ExplicitPair };
                    auto = true;
                    if let Some(s) = active.take() { s.close_link(); }
                    record(Sub::Bluetooth, Op::Pair, Out::Started);
                    match connect_watch(&mut store, mode, &bridge, &mut ctx) {
                        Ok(mut s) => {
                            record(Sub::Bluetooth, Op::Pair, Out::Complete);
                            s.maintain_bg_hr(&mut ctx);
                            active = Some(s);
                            ctx.notice(if repair {
                                "Windows Bluetooth repaired and Watch D3 connected!"
                            } else {
                                "Watch D3 paired and connected!"
                            });
                        }
                        Err(_) if ctx.cancel_connect.load(Ordering::Acquire) || stop.load(Ordering::Acquire) => {
                            record(Sub::Bluetooth, Op::Pair, Out::Cancelled);
                            auto = false; // Disconnect publishes the final state; cancellation is not a failure.
                        }
                        Err(e) => {
                            record(Sub::Bluetooth, Op::Pair, diagnostics::failure(&e));
                            ctx.snap.link = LinkState::Disconnected(format!("Pair failed: {e}"));
                            ctx.push();
                            ctx.notice(format!("Pair failed: {e}"));
                            auto = false; // no hidden retries after an explicit pairing attempt
                        }
                    }
                    pair_pending.store(false,Ordering::Release);
                }
                WatchCmd::CancelTransfer => {
                    ctx.cancel_transfer.store(false, Ordering::Relaxed);
                }
                WatchCmd::VrchatTouch(event,session) => {
                    if let Some(s) = active.as_mut()
                        && event.valid_at(Instant::now())
                        && ctx.snap.link.check_contact_session(session).is_ok()
                    {
                        if let Err(e)=s.enable_notifications(&mut ctx) {
                            ctx.notice(format!("Could not prepare watch alerts: {e}"));
                            continue;
                        }
                        if !event.valid_at(Instant::now()) || ctx.snap.link.check_contact_session(session).is_err(){
                            ctx.notice("Alert expired while preparing notifications. Nothing sent. Try again.");
                            continue;
                        }
                        let res = if let Some(pat) = event.haptic().pulse_pattern() {
                            s.play_touch_haptic(pat, &mut ctx).map(|()| {
                                format!(
                                    "D3 played {} haptic for {}: {}.",
                                    event.haptic().label(),
                                    event.title,
                                    event.label()
                                )
                            })
                        } else {
                            s.send_notification(NotifStyle::App, event.title, event.label(), &mut ctx)
                                .map(|_| {
                                    format!(
                                        "D3 replied to {}: {}. Check your wrist; vibration follows watch settings.",
                                        event.title,
                                        event.label()
                                    )
                                })
                        };
                        match res {
                            Ok(msg) => ctx.notice(msg),
                            Err(e) => ctx.notice(format!("Watch contact alert failed: {e}")),
                        }
                    } else if event.title == "VRChat touch test" {
                        ctx.notice("Test expired or Watch D3 unavailable. Nothing sent.");
                    }
                }
                WatchCmd::AutoLayout(ref req) if active.is_none()
                    ||!ctx.snap.link.connected().is_some_and(|w|req.validate(w))=>{
                    record(Sub::Studio, Op::AutoLayout, if active.is_none() { Out::Unavailable } else { Out::Rejected });
                    continue;
                },
                other => {
                    let event = diagnostics::command(&other);
                    if let Some(s) = active.as_mut() {
                        if let Some((event, _)) = event { diagnostics::write(event, Out::Started); }
                        let res = dispatch_cmd(s, other, &mut ctx);
                        if let Some((event, success)) = event {
                            diagnostics::write(event, diagnostics::result(&res, success));
                        }
                        ctx.notice(res.unwrap_or_else(|e| format!("Watch error: {e}")));
                        if s.reset_link {
                            if let Some(dead) = active.take() {
                                dead.rfcomm.close_now();
                            }
                            connecting = Op::Reconnect;
                            record(Sub::Bluetooth, Op::Disconnect, Out::Disconnected);
                            ctx.snap.link = LinkState::Connecting("Reconnecting Watch D3 after channel reset…".into());
                            ctx.push();
                            next_try = Instant::now() + Duration::from_secs(2);
                        }
                    } else {
                        if let Some((event, _)) = event { diagnostics::write(event, Out::Unavailable); }
                        ctx.notice("Connect Huawei Watch D3 first.");
                    }
                }
            }
        }

        if active.is_none() {
            if reconnect_due(auto,Instant::now(),next_try) {
                record(Sub::Bluetooth, connecting, Out::Started);
                match connect_watch(&mut store, ConnectMode::Auto, &bridge, &mut ctx) {
                    Ok(mut s) => {
                        record(Sub::Bluetooth, connecting, Out::Complete);
                        s.maintain_bg_hr(&mut ctx);
                        active = Some(s);
                        ctx.notice(if ctx.live_hr.ticket().is_some() {
                            "Watch D3 verified. Waiting for heart rate."
                        } else {
                            "Watch D3 connected. Live HR is off on this PC."
                        });
                    }
                    Err(_) if ctx.cancel_connect.load(Ordering::Acquire) || stop.load(Ordering::Acquire) => {
                        record(Sub::Bluetooth, connecting, Out::Cancelled);
                        auto = false; // Disconnect publishes the final state; cancellation is not a failure.
                    }
                    Err(e) => {
                        record(Sub::Bluetooth, connecting, diagnostics::failure(&e));
                        auto = retry_transport(&e);
                        if auto { connecting = Op::Reconnect; }
                        ctx.snap.link = LinkState::Disconnected(format!("Watch idle ({e})"));
                        ctx.push();
                        next_try = Instant::now() + Duration::from_secs(8);
                    }
                }
            }
            thread::sleep(Duration::from_millis(120));
            continue;
        }

        let err = if let Some(s) = active.as_mut() {
            s.settle_wrist(&mut ctx);
            s.drive_motion(&mut ctx, true);
            let manual_stop = s.call_timer.active().is_some();
            if !manual_stop || ctx.live_hr.ticket().is_none() {
                s.maintain_bg_hr(&mut ctx);
            }
            // Only here, after the queue is empty, with the current
            // authenticated, idle D3. Cleanup may always proceed.
            let ready = !manual_stop && ctx.snap.link.contact_target().is_ok();
            s.service_periodic(&mut ctx, ready);
            if !manual_stop && !s.periodic.in_flight() {
                s.push_media(&mut ctx, false);
                s.poll_win_notifs(&mut ctx);
                if !s.sensor_active() && ctx.flags.has(WatchFlags::AUTO_WEATHER)
                    && !ctx.weather_city.trim().is_empty()
                    && s.last_auto_weather.is_none_or(|t| t.elapsed() >= Duration::from_mins(30))
                {
                    s.last_auto_weather = Some(Instant::now());
                    let city = ctx.weather_city.clone();
                    if let Ok(msg) = s.fetch_and_push_live_weather(&city, &mut ctx) {
                        ctx.notice(msg);
                    }
                }
                if s.last_health.elapsed() >= Duration::from_secs(120) {
                    s.refresh_health(&mut ctx);
                    ctx.push();
                }
            }
            match if manual_stop {s.pump_while_waiting_for_stop()} else {s.pump()} {
                Ok(pkts) => {
                    for p in pkts { s.on_unsolicited(p, &mut ctx); }
                    s.drive_motion(&mut ctx, true);
                    s.settle_wrist(&mut ctx);
                    if s.periodic.in_flight() { s.service_periodic(&mut ctx, false); }
                    None
                }
                Err(e) => Some(e),
            }
        } else {
            None
        };

        if let Some(e) = err {
            record(Sub::Bluetooth, Op::Disconnect, Out::Disconnected);
            connecting = Op::Reconnect;
            if let Some(s)=active.as_mut() { s.sensors_disconnected(); }
            active = None;
            ctx.snap.link = LinkState::Disconnected(format!("Reconnecting ({e})…"));
            ctx.push();
            next_try = Instant::now() + Duration::from_secs(4);
        }
    }

    if let Some(mut s) = active.take() {
        s.end_motion(&mut ctx);
        s.close_link();
        record(Sub::Bluetooth, Op::Disconnect, Out::Complete);
    }
}

#[allow(clippy::too_many_lines)]
fn dispatch_cmd(s: &mut Session, cmd: WatchCmd, ctx: &mut Ctx<'_>) -> Result<String, String> {
    if s.call_timer.active().is_some() && !pulse_worker::allowed_during_stop(&cmd) {
        return Err("Stop not verified. Check your watch. If quiet, reconnect.".into())
    }
    match cmd {
        WatchCmd::RefreshAll => {
            s.refresh_all(ctx);
            Ok("Synced Watch D3 info, health, alarms, faces, music, and apps.".into())
        }
        WatchCmd::FindWatch(start) => {
            s.send(0x37, 0x01, &proto::build_find_watch(start), true, false)?;
            if let Some(w) = ctx.snap.link.connected_mut() { w.finding = start; }
            ctx.push();
            Ok(if start { "Ringing Watch D3… click Stop Ring to silence.".into() } else { "Stopped Watch D3 ring.".into() })
        }
        WatchCmd::CallPulse(request) => s.call_pulse(request,ctx),
        WatchCmd::RetryCallStop(key,token) => s.retry_call_stop(key,&token,ctx),
        WatchCmd::SyncTime => {
            s.sync_time(ctx)?;
            Ok("Watch D3 clock & timezone synced to PC.".into())
        }
        WatchCmd::SetLanguage { locale, imperial } => {
            let _ = s.request_ok(0x0C, 0x01, &Tlv::new().str(1, &locale).u8(2, u8::from(imperial)), false, Duration::from_secs(5), ctx)?;
            Ok(format!("Watch locale set to {locale} ({}).", if imperial { "Imperial" } else { "Metric" }))
        }
        WatchCmd::SendNotification { style, title, text } => {
            s.enable_notifications(ctx)?;
            s.send_notification(style, &title, &text, ctx)
        }
        WatchCmd::PushWeather { city, temp_c, icon } => s.push_weather(&city, temp_c, icon, ctx),
        WatchCmd::FetchLiveWeather(city) => s.fetch_and_push_live_weather(&city, ctx),
        WatchCmd::CancelTransfer => Ok("No active transfer.".into()),
        WatchCmd::SyncHealth => {
            s.refresh_health(ctx);
            ctx.push();
            let t = ctx.snap.link.connected().map_or(FitnessTotals::default(), |w| w.totals);
            Ok(format!("Health synced: {} steps · {} kcal · {} m.", t.steps, t.calories, t.distance_m))
        }
        WatchCmd::ApplySensors { flags, high_hr, low_hr, step_goal } => {
            let _ = s.request_ok(0x07, 0x17, &Tlv::new().u8(1, u8::from(flags.has(WatchFlags::AUTO_HR))), false, Duration::from_secs(4), ctx)?;
            let _ = s.request_ok(0x07, 0x16, &Tlv::new().u8(1, u8::from(flags.has(WatchFlags::TRUSLEEP))), false, Duration::from_secs(4), ctx)?;
            let _ = s.request_ok(0x07, 0x24, &Tlv::new().u8(1, u8::from(flags.has(WatchFlags::AUTO_SPO2))), false, Duration::from_secs(4), ctx)?;
            let mut hi = Tlv::new().u8(1, u8::from(flags.has(WatchFlags::HIGH_HR)));
            if flags.has(WatchFlags::HIGH_HR) { hi = hi.u8(2, high_hr.clamp(100, 180)); }
            let _ = s.request_ok(0x07, 0x1D, &hi, false, Duration::from_secs(4), ctx)?;
            let mut lo = Tlv::new().u8(1, u8::from(flags.has(WatchFlags::LOW_HR)));
            if flags.has(WatchFlags::LOW_HR) { lo = lo.u8(2, low_hr.clamp(40, 70)); }
            let _ = s.request_ok(0x07, 0x22, &lo, false, Duration::from_secs(4), ctx)?;
            let goal = Tlv::new().sub(0x81, &Tlv::new().u8(2, 1).u32(4, step_goal.clamp(1000, 50_000)));
            let _ = s.request_ok(0x07, 0x01, &goal, false, Duration::from_secs(4), ctx)?;
            Ok("Applied sensor settings & step goal (confirmed by Watch D3).".into())
        }
        WatchCmd::RefreshAlarms => {
            s.refresh_alarms(ctx);
            ctx.push();
            let n = ctx.snap.link.connected().map_or(0, |w| w.alarms.len());
            Ok(format!("Loaded {n} alarm(s) from Watch D3."))
        }
        WatchCmd::SaveAlarms(list) => {
            if ctx.snap.link.connected().is_some_and(|w| w.alarms.len()>proto::ALARM_SLOTS) {
                return Err("Pulse cannot replace a longer alarm list. Edit it on your watch.".into());
            }
            let payload=proto::build_alarms_tlv(&list)?;
            let _ = s.request_ok(0x08, 0x01, &payload, false, Duration::from_secs(5), ctx)?;
            s.refresh_alarms(ctx);
            ctx.push();
            let n = ctx.snap.link.connected().map_or(0, |w| w.alarms.len());
            Ok(format!("Saved {n} alarm(s) to Watch D3 (confirmed)."))
        }
        WatchCmd::RefreshFaces => {
            s.refresh_faces(ctx);
            ctx.push();
            let n = ctx.snap.link.connected().map_or(0, |w| w.faces.len());
            Ok(format!("Loaded {n} watch face(s)."))
        }
        WatchCmd::ActivateFace { name, version } => {
            let _ = s.request_ok(0x27, 0x03, &Tlv::new().str(1, &name).str(2, &version).u8(3, 1), false, Duration::from_secs(6), ctx)?;
            s.refresh_faces(ctx);
            ctx.push();
            Ok(format!("Activated watch face {name}."))
        }
        WatchCmd::DeleteFace { name, version } => {
            let _ = s.request_ok(0x27, 0x03, &Tlv::new().str(1, &name).str(2, &version).u8(3, 2), false, Duration::from_secs(6), ctx)?;
            s.refresh_faces(ctx);
            ctx.push();
            Ok(format!("Deleted watch face {name}."))
        }
        WatchCmd::PushStudioPhoto(design) => s.push_studio_photo(&design, ctx),
        WatchCmd::PushStudioVideo(design) => s.push_studio_video(&design, ctx),
        WatchCmd::AutoLayout(req) => s.auto_cosmetic(&req,ctx),
        WatchCmd::ApplyStudioLayout { is_video, layout } => s.apply_studio_layout(is_video, &layout, ctx),
        WatchCmd::DeleteGalleryPhoto(name) => s.delete_gallery_photo(&name, ctx),
        WatchCmd::ReorderGalleryPhoto { name, up } => s.reorder_gallery_photo(&name, up, ctx),
        WatchCmd::DeleteGalleryVideo(mp4) => s.delete_gallery_video(&mp4, ctx),
        WatchCmd::ReorderGalleryVideo { mp4, up } => s.reorder_gallery_video(&mp4, up, ctx),
        WatchCmd::TogglePresetVideos(show) => s.toggle_preset_videos(show, ctx),
        WatchCmd::InstallHwt { path, replace } => s.install_hwt(&path, replace, ctx),
        WatchCmd::RefreshMusic => {
            s.refresh_music(ctx);
            ctx.push();
            let (n, mb) = ctx.snap.link.connected().map_or((0, 0), |w| (w.songs.len(), w.music_free_mb));
            Ok(format!("Watch music: {n} track(s), {mb} MB free."))
        }
        WatchCmd::UploadMusic(path) => {
            let p = Path::new(&path);
            let stem = p.file_stem().map_or_else(|| "Track".into(), |s| s.to_string_lossy().into_owned());
            if let Some(w) = ctx.snap.link.connected_mut() {
                w.transfer = TransferState::Running { label: format!("Preparing {stem}…"), pct: 1 };
            }
            ctx.push();
            let (fname, bytes) = win::prepare_watch_audio(p, &stem, "Nyades Pulse").inspect_err(|_| {
                if let Some(w) = ctx.snap.link.connected_mut() { w.transfer = TransferState::Idle; }
                ctx.push();
            })?;
            s.upload_file(&bytes, &fname, 2, UploadMeta::Music(&stem, "Nyades Pulse"), &format!("Uploading {fname}"), ctx)?;
            s.refresh_music(ctx);
            ctx.push();
            Ok(format!("Uploaded '{fname}' to Watch D3!"))
        }
        WatchCmd::DeleteMusic(id) => {
            let _ = s.request_ok(0x25, 0x08, &Tlv::new().u8(1, 4).u8(2, 0).u16(4, id), false, Duration::from_secs(6), ctx)?;
            s.refresh_music(ctx);
            ctx.push();
            Ok(format!("Deleted track #{id} from Watch D3."))
        }
        WatchCmd::RefreshApps => {
            s.refresh_apps(ctx);
            ctx.push();
            let n = ctx.snap.link.connected().map_or(0, |w| w.apps.len());
            Ok(format!("Loaded {n} installed app(s)."))
        }
        WatchCmd::InstallApp(path) => {
            let p = Path::new(&path);
            let fname = p.file_name().map_or_else(|| "app.hap".into(), |s| s.to_string_lossy().into_owned());
            let bytes = fs::read(p).map_err(|e| format!("Read app: {e}"))?;
            s.upload_file(&bytes, &fname, 6, UploadMeta::None, &format!("Installing {fname}"), ctx)?;
            s.refresh_apps(ctx);
            ctx.push();
            Ok(format!("Uploaded app '{fname}' to Watch D3."))
        }
        WatchCmd::DeleteApp(pkg) => {
            let _ = s.request_ok(0x2A, 0x01, &Tlv::new().u8(1, 1).str(2, &pkg), false, Duration::from_secs(8), ctx)?;
            s.refresh_apps(ctx);
            ctx.push();
            Ok(format!("Uninstalled {pkg}."))
        }
        _ => Ok(String::new()),
    }
}

#[cfg(test)]
mod pairing_status_tests {
    use super::{LinkState, WatchPrompt};

    #[test]
    fn windows_is_not_a_watch_confirmation() {
        assert_eq!(LinkState::Pairing("Windows Bluetooth: awaiting pairing.".into()).prompt(),
                   Some(WatchPrompt::AwaitWindowsPair));
        assert_eq!(LinkState::Connecting("Opening RFCOMM.".into()).prompt(), None);
        assert_eq!(LinkState::Pairing("Windows connected. Confirm on Watch D3 within 60 seconds.".into()).prompt(),
                   Some(WatchPrompt::AwaitConfirmation));
    }

    #[test]
    fn timeouts_and_transport_failures_keep_the_correct_stage() {
        for (msg, expected) in [
            ("Pair failed: Watch D3 did not confirm within 60 seconds. Windows pairing was kept.", WatchPrompt::ConfirmationTimeout),
            ("Watch idle (RFCOMM connect failed (WSA 10051))", WatchPrompt::TransportFailed),
            ("Pair failed: Windows pairing failed: authentication failed (9).", WatchPrompt::WindowsPairFailed),
            ("Watch idle (Pair watch to authorize Pulse on your D3.)", WatchPrompt::PairRequired),
        ] {
            assert_eq!(LinkState::Disconnected(msg.into()).prompt(), Some(expected));
        }
        assert_eq!(LinkState::Disconnected("Cancelled.".into()).prompt(), None);
    }
}

#[cfg(test)]
mod pairing_flow_tests {
    use super::*;

    #[test]
    fn disconnect_reaches_a_blocked_worker_before_it_reads_its_queue() {
        let (tx,rx)=mpsc::channel();
        let control=WatchControl { motion:Default::default(), tx, stop:Arc::default(), cancel_transfer:Arc::default(), cancel_connect:Arc::default(), pair_pending:Arc::default(), pulse:Default::default() };
        control.send(WatchCmd::Disconnect);
        assert!(control.cancel_connect.load(Ordering::Acquire));
        assert!(matches!(rx.try_recv(),Ok(WatchCmd::Disconnect)));
        assert!(!control.cancel_transfer.load(Ordering::Acquire));
    }

    #[test]
    fn rapid_repeat_and_closed_channel_do_not_leave_a_second_pair() {
        let (tx,rx)=mpsc::channel();
        let control=WatchControl{motion:Default::default(),tx,stop:Arc::default(),cancel_transfer:Arc::default(),cancel_connect:Arc::default(),pair_pending:Arc::default(),pulse:Default::default()};
        control.send(WatchCmd::PairWatch);
        control.send(WatchCmd::PairWatch);
        assert!(matches!(rx.try_recv(),Ok(WatchCmd::PairWatch)));
        assert!(rx.try_recv().is_err());
        control.send(WatchCmd::Disconnect);
        assert!(control.cancel_connect.load(Ordering::Acquire));
        assert!(matches!(rx.try_recv(),Ok(WatchCmd::Disconnect)));
        control.pair_pending.store(false,Ordering::Release);
        drop(rx);
        control.send(WatchCmd::PairWatch);
        assert!(!control.pair_pending.load(Ordering::Acquire));
    }

    #[test]
    fn repair_bluetooth_shares_single_flight_pair_guard() {
        let (tx, rx) = mpsc::channel();
        let control = WatchControl {
            motion: Default::default(),
            tx,
            stop: Arc::default(),
            cancel_transfer: Arc::default(),
            cancel_connect: Arc::default(),
            pair_pending: Arc::default(),
            pulse: Default::default(),
        };
        control.send(WatchCmd::RepairBluetooth);
        control.send(WatchCmd::PairWatch);
        control.send(WatchCmd::RepairBluetooth);
        assert!(matches!(rx.try_recv(), Ok(WatchCmd::RepairBluetooth)));
        assert!(rx.try_recv().is_err());
        control.pair_pending.store(false, Ordering::Release);
        drop(rx);
        control.send(WatchCmd::RepairBluetooth);
        assert!(!control.pair_pending.load(Ordering::Acquire));
    }

    #[test]
    fn no_watch_prompt_until_write_succeeds() {
        assert!(watch_prompt_after_send(Err("RFCOMM failed".into())).is_err());
        assert_eq!(watch_prompt_after_send(Ok(())).map(|s|s.prompt()), Ok(Some(WatchPrompt::AwaitConfirmation)));
    }

    #[test]
    fn reconnect_can_never_start_a_pin_even_after_explicit_pair() {
        for explicit in [false,true] {
            assert!(d3::authorize(d3::Route::Reconnect,None,explicit).is_err());
            assert!(matches!(d3::authorize(d3::Route::Reconnect,Some(vec![0]),explicit), Ok(d3::Auth::Resume(_))));
        }
    }

    #[test]
    fn no_silent_retry_after_user_or_security_failure() {
        assert!(!retry_transport("Windows pairing failed: authentication failed (9)."));
        assert!(!retry_transport("RFCOMM connect failed (WSA 10051)"));
        assert!(!retry_transport(PAIR_REQUIRED));
        assert!(!retry_transport(WATCH_TIMEOUT));
        assert!(retry_transport("RFCOMM connect failed (WSA 10060)"));
    }
}

mod d3;
