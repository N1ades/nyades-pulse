use super::*;
use std::time::{Duration, Instant};

fn t() -> Instant {
    Instant::now()
}
fn snapshot(now: Instant) -> Observation {
    Observation {
        hand: Hand::Left,
        epoch: 0x0807_0605_0403_0201,
        optical: Some((now, 0x0807_0605_0403_0201)),
        watch: Some(now),
        oldest: Some(now),
        quality: Quality::Candidate,
    }
}
fn test_challenge() -> [u8; 40] {
    let mut w = [0x4d; 40];
    w[..8].copy_from_slice(b"NYC1\x01\x00\x00\x00");
    w
}
#[test]
fn diagnostic_projection_never_promotes_a_candidate() {
    let now = t();
    let mut s = snapshot(now);
    let r = observe(Some(s), now);
    assert_eq!(
        r,
        Report {
            status: Status::DiagnosticOnly,
            hand: Some(Hand::Left),
            epoch: s.epoch
        }
    );
    s.quality = Quality::Ambiguous;
    assert_eq!(observe(Some(s), now).status, Status::Ambiguous);
    s.watch = None;
    assert_eq!(observe(Some(s), now).status, Status::Waiting);
    s.epoch = 0;
    s.optical = None;
    assert_eq!(observe(Some(s), now).epoch, 0);
    assert_eq!(
        observe(None, now),
        Report {
            status: Status::Stop,
            hand: None,
            epoch: 0
        }
    );
}
#[test]
fn age_or_epoch_mismatch_cannot_be_freshened_by_serialization() {
    let now = t();
    let mut s = snapshot(now);
    s.optical = Some((now - Duration::from_millis(80), s.epoch));
    assert_eq!(observe(Some(s), now).status, Status::Stale);
    s.optical = Some((now - Duration::from_millis(79), s.epoch));
    assert_eq!(observe(Some(s), now).status, Status::DiagnosticOnly);
    s.optical = Some((now, s.epoch + 1));
    assert_eq!(observe(Some(s), now).status, Status::Stale);
    s.optical = Some((now, s.epoch));
    s.watch = Some(now + Duration::from_millis(1));
    assert_eq!(observe(Some(s), now).status, Status::Stale);
    s.watch = Some(now);
    s.oldest = Some(now - Duration::from_millis(200));
    assert_eq!(observe(Some(s), now).status, Status::Stale);
    s.optical = None;
    assert_eq!(observe(Some(s), now).epoch, 0);
}
#[test]
fn exact_signed_wire_no_windows_config_or_pose_fields() {
    let c = test_challenge();
    let mut s = Session::new(c).expect("challenge");
    let r = observe(Some(snapshot(t())), t());
    let p = s
        .packet(r, 0x1817_1615_1413_1211, |b| {
            assert_eq!(&b[..8], b"NYE1\x01\x03\x01\x00");
            assert_eq!(&b[8..40], &c[8..40]);
            assert_eq!(&b[40..48], &1u64.to_le_bytes());
            assert_eq!(&b[48..56], &0x1817_1615_1413_1211u64.to_le_bytes());
            assert_eq!(&b[56..64], &0x0807_0605_0403_0201u64.to_le_bytes());
            assert_eq!(&b[64..80], &[0; 16]);
            Some([0x83; 64])
        })
        .expect("packet");
    assert_eq!(&p[80..], &[0x83; 64]);
    let stop = s
        .packet(observe(None, t()), 0x1817_1615_1413_1212, |_| {
            Some([0x83; 64])
        })
        .expect("stop");
    assert_eq!(&stop[..8], b"NYE1\x01\x05\x00\x00");
    assert_eq!(&stop[40..48], &2u64.to_le_bytes());
    assert_eq!(&stop[56..80], &[0; 24]);
    let mut next = Session::new(c).expect("challenge");
    assert_eq!(
        &next.packet(r, 9, |_| Some([0x83; 64])).expect("fresh")[40..48],
        &1u64.to_le_bytes()
    );
}
#[test]
fn reserved_bytes_zero_challenge_and_failed_signatures_fail_closed() {
    for i in 0..8 {
        let mut c = test_challenge();
        c[i] ^= 0x5a;
        assert!(Session::new(c).is_none());
    }
    let mut c = test_challenge();
    c[8..].fill(0);
    assert!(Session::new(c).is_none());
    let mut s = Session::new(test_challenge()).expect("challenge");
    let r = observe(None, t());
    assert!(s.packet(r, 0, |_| panic!("zero timestamp")).is_none());
    assert!(s.packet(r, 42, |_| None).is_none());
    let out = s.packet(r, 43, |_| Some([2; 64])).expect("signed");
    assert_eq!(&out[40..48], &1u64.to_le_bytes());
    assert!(s.packet(r, 42, |_| panic!("backdated timestamp")).is_none());
}
