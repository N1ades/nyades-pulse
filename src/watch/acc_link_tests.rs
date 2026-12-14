use super::*;
use crate::watch::{
    Arc, AtomicBool, ConnectedWatch, LinkState, LiveHrGate, ProductInfo, RfcommStream, WatchFlags,
    WatchSnapshot,
    acc::tests::{ack, data, descriptor, inspect},
    api, wrist,
};
use crate::{
    proto::{Packet, Tlv},
    watch::WatchEvent,
};
use std::cell::RefCell;
use std::collections::VecDeque;

#[derive(Default)]
pub(in crate::watch) struct Wire {
    replies: VecDeque<Vec<Packet>>,
    writes: RefCell<Vec<(u8, u8, Vec<u8>)>>,
}
impl Wire {
    pub(in crate::watch) fn write(
        &self,
        s: u8,
        c: u8,
        b: &[u8],
        encrypted: bool,
        sliced: bool,
    ) -> Result<(), String> {
        assert!(encrypted);
        if s == 48 {
            assert!(sliced && c == 2);
        }
        self.writes.borrow_mut().push((s, c, b.to_vec()));
        Ok(())
    }
    pub(in crate::watch) fn read(&mut self) -> Result<Vec<Packet>, String> {
        self.replies
            .pop_front()
            .ok_or_else(|| "Fixture drained".into())
    }
}
fn fake() -> Session {
    let mut s = Session::new(RfcommStream::isolated_wrist_fixture(), "", 0, String::new());
    s.motion_wire = Some(Wire::default());
    s.authenticated_d3_endpoint = true;
    s.negotiating = false;
    s.motion_capable = true;
    s.key = Some(vec![0x42; 32]);
    s.verified_info.model = "Riva-B10".into();
    assert!(s.motion_allowed() && s.link.uses_gcm());
    s.motion.supported();
    s
}
fn scenario(enabled: bool, run: impl FnOnce(&mut Session, &mut Ctx<'_>)) {
    let mut s = fake();
    let live_hr = LiveHrGate::new(enabled);
    let flag = AtomicBool::new(false);
    let emit: Arc<dyn Fn(WatchEvent) + Send + Sync> = Arc::new(|ev| {
        assert!(
            !matches!(
                ev,
                WatchEvent::LiveBeat { .. } | WatchEvent::Periodic { .. }
            ),
            "late report"
        );
    });
    let cw = ConnectedWatch {
        layout_session: 91,
        periodic_supported: true,
        contact_device: api::contact_gate::ContactDevice::authenticated(
            true,
            &ProductInfo::default(),
        ),
        ..Default::default()
    };
    let mut ctx = Ctx {
        wrist: wrist::WristGate::default(),
        paused_ticket: None,
        live_hr: &live_hr,
        snap: WatchSnapshot {
            link: LinkState::Connected(Box::new(cw)),
            account_linked: false,
            account_hint: String::new(),
        },
        flags: WatchFlags(0),
        weather_city: String::new(),
        stop: &flag,
        cancel_transfer: &flag,
        cancel_connect: &flag,
        attempt: None,
        emit: &emit,
    };
    s.bind_wrist(&mut ctx);
    run(&mut s, &mut ctx)
}

fn packet(cid: u8, payload: Vec<u8>) -> Packet {
    let body = Tlv::new().add(1, payload).serialize();
    let protected = crate::proto::encrypt_body(&body, &[0x42; 32], true).unwrap();
    Packet::new(48, cid, &protected)
}
fn enqueue(s: &mut Session, frames: Vec<Packet>) {
    s.motion_wire.as_mut().unwrap().replies.push_back(frames);
}
fn command(s: &Session, index: usize) -> Option<Tlv> {
    let out = s.motion_wire.as_ref().unwrap().writes.borrow();
    let (a, b, bytes) = out.get(index)?;
    assert_eq!((*a, *b), (48, 2));
    Tlv::parse(bytes)
}
fn list() -> Vec<Packet> {
    [(7, 1), (32, 4), (43, 5), (71, 3), (90, 6), (91, 8)]
        .into_iter()
        .map(|(slot, kind)| packet(2, descriptor(slot, kind)))
        .collect()
}
fn start(s: &mut Session, ctx: &mut Ctx<'_>) -> Request {
    let req = Request::new(91);
    s.begin_motion(req.clone(), ctx);
    assert_eq!(
        ctx.snap.link.connected().unwrap().motion.phase,
        Phase::Catalogue
    );
    assert_eq!(command(s, 0).unwrap().get(1).unwrap().len(), 16);
    enqueue(s, list());
    assert!(s.pump().unwrap().is_empty());
    let now = Instant::now() + Duration::from_millis(451);
    s.drive_motion_at(ctx, false, now); // no Start inside another request
    assert!(command(s, 1).is_none());
    s.drive_motion_at(ctx, true, now);
    inspect(command(s, 1), "ENABLE", 20000);
    req
}
#[test]
fn acc_link_signed_counts_and_stop_share_one_pump_with_hr_and_notifications() {
    scenario(false, |s, ctx| {
        s.drive_motion(ctx, true);
        assert!(command(s, 0).is_none());
        let req = start(s, ctx);
        let busy = Request::new(91);
        s.begin_motion(busy.clone(), ctx);
        assert!(busy.done() && !req.done());
        let hr = Packet::new(25, 1, &Tlv::new().u32(127, 100000).serialize());
        enqueue(
            s,
            vec![packet(2, ack(20000, 200)), hr, packet(1, data(71, 1))],
        );
        let hr = s
            .wait_for(25, 1, None, Duration::from_secs(2), ctx)
            .unwrap();
        assert_eq!(hr.result_code(), Some(100000));
        let v = ctx.snap.link.connected().unwrap().motion;
        assert_eq!(v.phase, Phase::Live);
        assert_eq!(v.axes, Some([-17, 518, -959]));
        assert_eq!(v.count, 10);
        req.cancel();
        let reply = Packet::new(2, 1, &Tlv::new().u32(127, 100000).serialize());
        enqueue(s, vec![packet(1, data(71, 2)), reply]);
        assert_eq!(
            s.wait_for(2, 1, None, Duration::from_secs(2), ctx)
                .unwrap()
                .result_code(),
            Some(100000)
        );
        inspect(command(s, 2), "DISABLE", 20001);
        assert_eq!(s.motion.view.axes, None);
        enqueue(s, vec![packet(2, ack(20000, 200))]);
        s.pump().unwrap();
        assert_eq!(s.motion.view.phase, Phase::Stopping);
        enqueue(s, vec![packet(2, ack(20001, 200))]);
        s.pump().unwrap();
        assert_eq!(s.motion.view.phase, Phase::Tail);
        s.drive_motion_at(ctx, true, Instant::now() + Duration::from_secs(1));
        assert!(req.done());
        assert_eq!(
            ctx.snap.link.connected().unwrap().motion.phase,
            Phase::Stopped
        );
        assert!(command(s, 3).is_none());
    });
}
#[test]
fn acc_link_admission_rejects_stale_link_capability_unprotected_and_other_writers() {
    for reason in 0..9 {
        scenario(false, |s, ctx| {
            let req = Request::new(91);
            match reason {
                0 => s.motion_capable = false,
                1 => s.key = None,
                2 => s.negotiating = true,
                3 => s.authenticated_d3_endpoint = false,
                4 => s.verified_info.model = "Riva-B10B".into(),
                5 => ctx.snap.link.connected_mut().unwrap().layout_session = 95,
                6 => ctx.snap.link.connected_mut().unwrap().finding = true,
                7 => req.cancel(),
                _ => s.motion_packet(packet(1, data(71, 2)), Instant::now()),
            }
            s.begin_motion(req.clone(), ctx);
            assert!(req.done());
            assert!(s.send_raw(48, 2, &[], true, true).is_err());
            assert!(s.send_raw(48, 2, &[], false, true).is_err());
            assert!(s.send_raw(48, 1, &[], true, true).is_err());
            assert!(command(s, 0).is_none());
        });
    }
}
#[test]
fn acc_link_wrong_envelope_never_publishes_values_and_leads_to_one_cleanup() {
    for phase in 0..3 {
        scenario(false, |s, ctx| {
            let req = start(s, ctx);
            let broken = match phase {
                0 => Packet::new(48, 2, &Tlv::new().add(1, ack(20000, 200)).serialize()),
                1 => packet(2, ack(20000, 500)),
                _ => packet(2, ack(20001, 200)),
            };
            enqueue(s, vec![broken, packet(1, data(71, 1))]);
            s.pump().unwrap();
            s.drive_motion(ctx, false);
            inspect(command(s, 2), "DISABLE", 20001);
            assert_eq!(s.motion.view.axes, None);
            let then = Instant::now() + Duration::from_secs(6);
            s.drive_motion_at(ctx, true, then);
            assert!(req.done());
            assert_eq!(s.motion.view.phase, Phase::Unverified);
            assert!(command(s, 3).is_none());
        });
    }
}
#[test]
fn acc_link_departure_while_start_pending_never_resurrects_stream() {
    scenario(false, |s, ctx| {
        let req = start(s, ctx);
        enqueue(
            s,
            vec![
                packet(2, ack(20000, 200)),
                packet(2, ack(20001, 200)),
                packet(1, data(71, 66)),
            ],
        );
        s.end_motion(ctx);
        assert!(req.done());
        inspect(command(s, 2), "DISABLE", 20001);
        assert_eq!(s.motion.view.phase, Phase::Unverified);
        assert!(command(s, 3).is_none());
        assert_eq!(s.motion.view.axes, None);
    });
}

#[test]
fn acc_link_prevents_duplicate_writes_even_from_the_same_session() {
    scenario(false, |s, ctx| {
        let req = start(s, ctx);
        let duplicate = command(s, 1).unwrap();
        assert!(s.send(48, 2, &duplicate, true, true).is_err());
        req.cancel();
        s.drive_motion(ctx, false);
        let duplicate = command(s, 2).unwrap();
        assert!(s.send(48, 2, &duplicate, true, true).is_err());
        assert!(command(s, 3).is_none());
    });
}
#[test]
fn acc_link_cancel_before_enable_never_writes_and_wrong_cipher_is_not_a_catalogue() {
    for cancel in [true, false] {
        scenario(false, |s, ctx| {
            let req = Request::new(91);
            s.begin_motion(req.clone(), ctx);
            if cancel {
                enqueue(s, list());
                s.pump().unwrap();
                req.cancel();
            } else {
                let body = Tlv::new().add(1, descriptor(71, 3)).serialize();
                let cbc = crate::proto::encrypt_body(&body, &[0x42; 32], false).unwrap();
                enqueue(s, vec![Packet::new(48, 2, &cbc)]);
                s.pump().unwrap();
            }
            s.drive_motion_at(ctx, true, Instant::now() + Duration::from_secs(1));
            assert!(command(s, 1).is_none() && req.done());
            assert_eq!(s.motion.view.can_start(), cancel);
        });
    }
}

#[test]
fn acc_link_hr_owner_off_wrist_still_closes_while_motion_and_notifications_are_pumped() {
    scenario(true, |s, ctx| {
        let req = start(s, ctx);
        let protect = |sid: u8, cid: u8, body: Tlv| {
            let enc = crate::proto::encrypt_body(&body.serialize(), &[0x42; 32], true).unwrap();
            Packet::new(sid, cid, &enc)
        };
        let ok = || protect(25, 1, Tlv::new().u32(127, 100000));
        enqueue(
            s,
            vec![packet(2, ack(20000, 200)), ok(), packet(1, data(71, 11))],
        );
        s.maintain_bg_hr(ctx);
        assert!(ctx.snap.link.connected().unwrap().bg_hr_active);
        let battery = protect(
            0x34,
            1,
            Tlv::new()
                .u8(1, 2)
                .u16(2, 7)
                .str(3, "com.huawei.BatteryEventMgr")
                .str(4, "offline")
                .str(7, r#"{"type":"battery","wearingStatus":"OFF"}"#),
        );
        enqueue(s, vec![packet(1, data(71, 12)), battery]);
        for frame in s.pump().unwrap() {
            s.on_unsolicited(frame, ctx);
        }
        enqueue(s, vec![ok(), packet(1, data(71, 13))]);
        s.settle_wrist(ctx);
        let w = ctx.snap.link.connected().unwrap();
        assert!(w.off_wrist && !w.bg_hr_active);
        assert_eq!(w.live_hr_release, crate::watch::LiveHrRelease::Acknowledged);
        assert_eq!(s.motion.view.count, 30);
        assert_eq!(s.motion.view.phase, Phase::Live);
        req.cancel();
        s.drive_motion(ctx, false);
        let out = s.motion_wire.as_ref().unwrap().writes.borrow();
        let hr = out
            .iter()
            .filter(|(sid, _, _)| *sid == 25)
            .map(|(_, _, body)| Tlv::parse(body).unwrap().get_u64(1).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(hr, [1, 2]);
        assert_eq!(out.iter().filter(|(sid, _, _)| *sid == 48).count(), 3);
    });
}

#[cfg(feature = "arm-source")]
#[path = "arm_link_tests.rs"]
mod dual;
