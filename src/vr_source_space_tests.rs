
fn step_clock(at: u64) -> impl FnMut() -> Option<u64> {
    let mut next = at;
    move || {
        let n = next;
        next += 1_000_000;
        Some(n)
    }
}

#[test]
fn read_only_space_witness_is_same_side_and_same_optical_snapshot() {
    for left in [false, true] {
        let t = with_thunks();
        let at = Instant::now();
        let mut reader = Tracker::default();
        let sample = reader
            .read_with_qpc(t, left, at, step_clock(1_000_000_000))
            .unwrap();
        let witness = sample.raw.expect("two aligned observations");
        let id = witness.binding();
        assert_eq!(id.left, left);
        assert_eq!(id.optical_epoch, sample.standing.epoch);
        assert_eq!(id.universe, 41);
        let held = reader
            .read_with_qpc(t, left, at, step_clock(1_020_000_000))
            .unwrap()
            .raw
            .unwrap();
        assert_eq!(held.binding(), id);
        let now = held.read_window_qpc_ns().1;
        let raw = held
            .point_to_raw(held.binding(), now, sample.standing.hand)
            .unwrap();
        let from_raw = FIXTURE.with_borrow(|f| f.converted_hand(left));
        assert!(
            raw.into_iter()
                .zip(from_raw)
                .all(|(a, b)| (a - f64::from(b)).abs() < 1e-6)
        );
        let (mut client, _) = Client::simulated();
        client.shared.set_sample(Ok(sample));
        let (associated, bound) = client.latest_with_space(at).unwrap();
        assert_eq!(associated.epoch, bound.binding().optical_epoch);
        assert_eq!(
            client
                .latest_with_space(at + Duration::from_millis(80))
                .err(),
            Some(Fault::Stale)
        );
        client.stop();
        assert_eq!(client.latest_with_space(at).err(), Some(Fault::Off));
    }
}

#[test]
fn witness_loses_universe_disagreement_loss_events_and_clock_discontinuity() {
    let t = with_thunks();
    let at = Instant::now();
    let mut reader = Tracker::default();
    let mut serial = 1_000_000_000;
    let mut grab = |reader: &mut Tracker| {
        serial += 20_000_000;
        reader.read_with_qpc(t, true, at, step_clock(serial))
    };
    let id = grab(&mut reader).unwrap().raw.unwrap().binding();
    FIXTURE.with_borrow_mut(|f| f.universe_during_raw = Some(42));
    assert!(grab(&mut reader).unwrap().raw.is_none());
    let next = grab(&mut reader).unwrap().raw.unwrap().binding();
    assert_eq!(next.universe, 42);
    assert_ne!(id.origin_epoch, next.origin_epoch);
    FIXTURE.with_borrow_mut(|f| {
        f.basis_during_raw = Some([[1., 0., 0., 0.4], [0., 1., 0., 0.], [0., 0., 1., 0.]])
    });
    assert!(grab(&mut reader).unwrap().raw.is_none());
    let same_universe = grab(&mut reader).unwrap().raw.unwrap().binding();
    assert_eq!(same_universe.universe, next.universe);
    assert_ne!(same_universe.origin_epoch, next.origin_epoch);
    FIXTURE.with_borrow_mut(|f| f.disconnect_raw = true);
    assert!(grab(&mut reader).unwrap().raw.is_none());
    FIXTURE.with_borrow_mut(|f| f.disconnect_raw = false);
    let fresh = grab(&mut reader).unwrap().raw.unwrap().binding();
    assert_ne!(fresh.origin_epoch, same_universe.origin_epoch);
    assert!(
        reader
            .read_with_qpc(t, true, at, step_clock(1000))
            .unwrap()
            .raw
            .is_none()
    );
    FIXTURE.with_borrow_mut(|f| f.event_during_raw = Some((808, 0)));
    assert_eq!(grab(&mut reader).unwrap_err(), Fault::Changed);
    let healthy = grab(&mut reader).unwrap().raw.unwrap().binding();
    assert_ne!(healthy.optical_epoch, fresh.optical_epoch);
    assert_ne!(healthy.origin_epoch, fresh.origin_epoch);
    FIXTURE.with_borrow_mut(|f| f.property_error = true);
    assert!(grab(&mut reader).unwrap().raw.is_none());
}
