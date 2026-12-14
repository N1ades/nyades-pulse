//! Inert transport seam. Exercise production packet handling, ownership,
//! normal and interval scheduling and the snapshots seen by the UI.
//! No address, Winsock initialization, profile, database or BLE access.
use super::*;
use std::cell::RefCell;

#[derive(Default)]
pub(super) struct Wire {
    replies: VecDeque<Vec<Packet>>,
    commands: RefCell<Vec<u8>>,
}
impl Wire {
    pub(super) fn write(&self, sid: u8, cid: u8, raw: &[u8], enc: bool) -> Result<(), String> {
        assert!(enc);
        let t = Tlv::parse(raw).expect("fixture TLV");
        match (sid, cid) {
            (0x19, 1) => self
                .commands
                .borrow_mut()
                .push(t.get_u64(1).expect("operation") as u8),
            (0x34, 1) => assert_eq!(t.get_u64(1), Some(3)), // existing P2P ACK only
            _ => panic!("unexpected outbound command"),
        }
        Ok(())
    }
    pub(super) fn read(&mut self) -> Result<Vec<Packet>, String> {
        self.replies
            .pop_front()
            .ok_or_else(|| "Timeout in synthetic wire".into())
    }
}
fn fake() -> Session {
    let mut s = Session::new(RfcommStream::isolated_wrist_fixture(), "", 0, String::new());
    s.wrist_wire = Some(Wire::default());
    s.authenticated_d3_endpoint = true;
    s.negotiating = false;
    s.periodic_supported = true;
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
fn queue(s: &mut Session, frames: Vec<Packet>) {
    s.wrist_wire.as_mut().unwrap().replies.push_back(frames);
}
fn commands(s: &Session) -> Vec<u8> {
    s.wrist_wire.as_ref().unwrap().commands.borrow().clone()
}
fn ack() -> Packet {
    Packet::new(0x19, 1, &Tlv::new().u32(127, RESULT_OK).serialize())
}
fn battery(data: &str) -> Packet {
    Packet::new(
        0x34,
        1,
        &Tlv::new()
            .u8(1, 2)
            .u16(2, 7)
            .str(3, "com.huawei.BatteryEventMgr")
            .str(4, "fake")
            .str(7, data)
            .serialize(),
    )
}
fn off() -> Packet {
    battery(r#"{"type":"battery","wearingStatus":"OFF"}"#)
}
fn on() -> Packet {
    battery(r#"{"type":"battery","wearingStatus":"ON"}"#)
}
fn cw<'a>(ctx: &'a Ctx<'_>) -> &'a ConnectedWatch {
    ctx.snap.link.connected().unwrap()
}
fn arm(ctx: &Ctx<'_>) {
    assert!(ctx.live_hr.request_periodic(cw(ctx), 91, 60));
}
#[test]
fn wrist_worker_power_only_is_unknown_not_removal() {
    scenario(true, |s, ctx| {
        s.on_unsolicited(battery(r#"{"type":"battery","powerValue":54}"#), ctx);
        assert_eq!(cw(ctx).battery, Some(54));
        assert_eq!(cw(ctx).wear, WearState::Unknown);
        queue(s, vec![ack()]);
        s.maintain_bg_hr(ctx);
        assert_eq!(commands(s), [1]);
        assert!(cw(ctx).bg_hr_active);
    });
}
#[test]
fn wrist_worker_live_release_within_start_ack_batch() {
    for first in [false, true] {
        scenario(true, |s, ctx| {
            queue(
                s,
                if first {
                    vec![off(), on(), ack()]
                } else {
                    vec![ack(), off(), on()]
                },
            );
            queue(s, vec![ack()]);
            s.maintain_bg_hr(ctx);
            assert_eq!(commands(s), [1, 2]);
            assert_eq!(cw(ctx).live_hr_release, LiveHrRelease::Acknowledged);
            for _ in 0..3 {
                s.maintain_bg_hr(ctx);
            }
            assert_eq!(commands(s), [1, 2]);
        });
    }
}
#[test]
fn wrist_worker_interval_stops_and_keeps_plan() {
    scenario(false, |s, ctx| {
        arm(ctx);
        queue(s, vec![ack()]);
        s.service_periodic(ctx, true);
        assert_eq!(cw(ctx).periodic_hr, PeriodicHr::Waiting);
        queue(s, vec![ack()]);
        s.on_unsolicited(off(), ctx);
        s.service_periodic(ctx, true);
        assert_eq!(commands(s), [1, 2]);
        assert_eq!(cw(ctx).periodic_hr, PeriodicHr::Sleeping);
        s.on_unsolicited(on(), ctx);
        s.service_periodic(ctx, true);
        assert_eq!(commands(s), [1, 2]);
    });
}

#[test]
fn wrist_worker_live_and_rr_stop_only_what_the_same_link_owns() {
    for (flags, start, stop) in [(0, 1, 2), (WatchFlags::HRV_RRI, 3, 4)] {
        scenario(true, |s, ctx| {
            ctx.flags = WatchFlags(flags);
            queue(s, vec![ack()]);
            s.maintain_bg_hr(ctx);
            s.on_unsolicited(battery(r#"{"type":"battery","chargingStatus":"ON"}"#), ctx);
            s.on_unsolicited(
                battery(r#"{"type":"battery","wearingStatus":"unknown"}"#),
                ctx,
            );
            assert!(!cw(ctx).off_wrist);
            assert_eq!(commands(s), [start]);
            // Change the requested future profile, not the current owner.
            ctx.flags = WatchFlags(0);
            s.on_unsolicited(off(), ctx);
            assert_eq!(
                commands(s),
                [start],
                "never nest a Stop inside on_unsolicited"
            );
            assert!(cw(ctx).off_wrist);
            queue(s, vec![off(), ack(), off()]);
            s.settle_wrist(ctx);
            assert_eq!(cw(ctx).live_hr_release, LiveHrRelease::Acknowledged);
            for _ in 0..3 {
                s.on_unsolicited(battery(r#"{"type":"battery","powerValue":0}"#), ctx);
                assert!(cw(ctx).off_wrist);
                s.maintain_bg_hr(ctx);
            }
            s.on_unsolicited(on(), ctx);
            assert!(!cw(ctx).off_wrist);
            assert!(cw(ctx).live_wrist_paused);
            s.last_hr_attempt = None;
            s.maintain_bg_hr(ctx);
            assert_eq!(
                commands(s),
                [start, stop],
                "no retry on rewear or settings replay"
            );
            ctx.live_hr.set(false);
            s.maintain_bg_hr(ctx);
            ctx.live_hr.set(true);
            queue(s, vec![ack()]);
            s.maintain_bg_hr(ctx);
            assert_eq!(commands(s), [start, stop, 1]);
            assert!(!cw(ctx).live_wrist_paused);
        });
    }
}
#[test]
fn wrist_worker_idle_never_starts_or_stops_and_never_arms_from_a_battery_report() {
    for enabled in [false, true] {
        scenario(enabled, |s, ctx| {
            s.on_unsolicited(off(), ctx);
            assert!(cw(ctx).off_wrist);
            assert!(!ctx.live_hr.request_periodic(cw(ctx), 91, 60));
            s.maintain_bg_hr(ctx);
            s.on_unsolicited(
                battery(r#"{"type":"battery","wearingStatus":"ON","chargingStatus":"ON"}"#),
                ctx,
            );
            assert!(cw(ctx).off_wrist);
            assert!(commands(s).is_empty());
            s.on_unsolicited(on(), ctx);
            s.maintain_bg_hr(ctx);
            assert!(commands(s).is_empty());
        });
    }
}
#[test]
fn wrist_worker_reconnect_resets_the_signal_and_rejects_late_evidence() {
    scenario(true, |old, ctx| {
        queue(old, vec![ack()]);
        old.maintain_bg_hr(ctx);
        old.on_unsolicited(off(), ctx);
        let mut current = fake();
        current.bind_wrist(ctx);
        ctx.snap.link = LinkState::Connecting("fixture".into());
        let mut fresh = ConnectedWatch {
            layout_session: 92,
            ..Default::default()
        };
        current.snapshot_wrist(&mut fresh, ctx);
        ctx.snap.link = LinkState::Connected(Box::new(fresh));
        assert_eq!(cw(ctx).wear, WearState::Unknown);
        assert!(cw(ctx).live_wrist_paused);
        assert!(!cw(ctx).off_wrist);
        old.latch_wrist(&off(), ctx);
        old.settle_wrist(ctx);
        assert!(!cw(ctx).off_wrist);
        current.maintain_bg_hr(ctx);
        assert!(commands(&current).is_empty());
        assert_eq!(commands(old), [1]);
        assert!(!ctx.live_hr.request_periodic(cw(ctx), 91, 1));
    });
}
#[test]
fn wrist_worker_unconfirmed_ack_is_not_ownership_or_a_restart() {
    for interval in [false, true] {
        for failed_start in [false, true] {
            for timed_out in [false, true] {
                scenario(!interval, |s, ctx| {
                    if interval {
                        arm(ctx);
                    }
                    let incomplete = Packet::new(0x19, 1, &[]);
                    if failed_start {
                        if timed_out {
                            queue(s, vec![off()]);
                        } else {
                            queue(s, vec![off(), incomplete]);
                        }
                    } else {
                        queue(s, vec![ack(), off()]);
                        if !timed_out {
                            queue(s, vec![incomplete]);
                        }
                    }
                    if interval {
                        s.service_periodic(ctx, true);
                    } else {
                        s.maintain_bg_hr(ctx);
                    }
                    assert_eq!(cw(ctx).live_hr_release, LiveHrRelease::Unverified);
                    assert!(cw(ctx).live_hr_needs_reconnect);
                    s.on_unsolicited(ack(), ctx); // too late, cannot grant ownership
                    s.on_unsolicited(on(), ctx);
                    ctx.live_hr.set(false);
                    if !interval {
                        ctx.live_hr.set(true);
                    }
                    s.last_hr_attempt = None;
                    for _ in 0..4 {
                        s.maintain_bg_hr(ctx);
                        s.service_periodic(ctx, true);
                    }
                    assert_eq!(commands(s), if failed_start { vec![1] } else { vec![1, 2] });
                    assert_eq!(cw(ctx).live_hr_release, LiveHrRelease::Unverified);
                });
            }
        }
    }
}
#[test]
fn wrist_worker_worn_between_interval_ack_and_worker_return_does_not_restore_it() {
    scenario(false, |s, ctx| {
        arm(ctx);
        queue(s, vec![ack(), off(), on()]);
        queue(s, vec![ack()]);
        s.service_periodic(ctx, true);
        assert_eq!(commands(s), [1, 2]);
        assert_eq!(cw(ctx).periodic_hr, PeriodicHr::Sleeping);
        s.service_periodic(ctx, true);
        assert_eq!(commands(s), [1, 2]);
        ctx.live_hr.stop_periodic(91);
        s.service_periodic(ctx, true);
        assert_eq!(cw(ctx).periodic_hr, PeriodicHr::Off);
        assert!(ctx.live_hr.request_periodic(cw(ctx), 91, 1));
        s.on_unsolicited(off(), ctx);
        s.service_periodic(ctx, true);
        assert_eq!(cw(ctx).periodic_hr, PeriodicHr::Sleeping);
        s.on_unsolicited(on(), ctx);
        s.service_periodic(ctx, true);
        assert_eq!(commands(s), [1, 2]);
    });
}

#[test]
fn wrist_worker_resume_requires_same_session_and_interruption() {
    scenario(true, |s, ctx| {
        s.on_unsolicited(off(), ctx);
        let epoch = cw(ctx).wrist_epoch;
        s.resume_live_from_ui(ctx, 91, epoch);
        s.maintain_bg_hr(ctx);
        assert!(commands(s).is_empty());
        s.on_unsolicited(on(), ctx);
        s.resume_live_from_ui(ctx, 92, epoch);
        s.maintain_bg_hr(ctx);
        assert!(commands(s).is_empty());
        s.on_unsolicited(off(), ctx);
        s.on_unsolicited(on(), ctx);
        s.resume_live_from_ui(ctx, 91, epoch);
        s.maintain_bg_hr(ctx);
        assert!(commands(s).is_empty());
        let next = cw(ctx).wrist_epoch;
        s.resume_live_from_ui(ctx, 91, next);
        assert!(commands(s).is_empty());
        assert!(!cw(ctx).live_wrist_paused);
        queue(s, vec![ack()]);
        s.maintain_bg_hr(ctx);
        assert_eq!(commands(s), [1]);
        s.resume_live_from_ui(ctx, 91, next);
        s.maintain_bg_hr(ctx);
        assert_eq!(commands(s), [1]);
    });
}

#[test]
fn wrist_worker_rejects_malformed_untrusted_and_unsolicited_without_owned_start() {
    scenario(true, |s, ctx| {
        s.authenticated_d3_endpoint = false;
        s.on_unsolicited(off(), ctx);
        s.authenticated_d3_endpoint = true;
        s.negotiating = true;
        s.on_unsolicited(off(), ctx);
        s.negotiating = false;
        for data in [
            r#"{"type":"battery","a":{"wearingStatus":"OFF"}}"#,
            r#"{"type":"battery","wearingStatus":"OFF","wearingStatus":"OFF"}"#,
            r#"{"type":"battery","wearingStatus":"OFF"} trailing"#,
            r#"{"wearingStatus":"OFF"}"#,
            r#"{"type":"battery","wearingStatus":0}"#,
            r#"{"type":"battery","chargingStatus":"ON"}"#,
        ] {
            s.on_unsolicited(battery(data), ctx);
        }
        assert!(!cw(ctx).off_wrist);
        assert!(!cw(ctx).live_wrist_paused);
        s.on_unsolicited(off(), ctx);
        s.on_unsolicited(Packet::new(0x19, 3, &Tlv::new().u8(1, 0).serialize()), ctx);
        s.settle_wrist(ctx);
        assert!(commands(s).is_empty());
        assert!(cw(ctx).off_wrist);
    });
}
