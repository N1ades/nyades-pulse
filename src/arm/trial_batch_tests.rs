//! Complete paired batches with synthetic clocks. These tests never use the
//! real watch, profiles, or the user's device data.
use super::*;

struct Wire {
    now: Instant,
    i: u64,
    seq: u64,
    ms: u64,
    c: Capture,
}

impl Wire {
    fn new() -> Self {
        Self {
            now: Instant::now(),
            i: 0,
            seq: 0,
            ms: 0,
            c: Capture::new((7, 8)),
        }
    }

    fn next(&mut self, step: u64, rel: i64, sweep: u64, n: u16, gap: u64) -> Vec<Pair> {
        self.ms += gap;
        let mut batch = paced(self.now, self.i, step, rel, sweep, 90.);
        self.i += 1;
        batch.truncate(usize::from(n));
        for p in &mut batch {
            self.seq += 1;
            p.sequence = self.seq;
            p.batch_count = n;
            p.received = self.now + Duration::from_millis(self.ms);
            p.tick = 1000 + self.ms;
            p.gyro_tick = 2000 + self.ms;
            p.utc_ms = 1_800_000_000_000 + self.ms;
            p.gyro_utc_ms = p.utc_ms;
        }
        batch
    }

    fn put(
        &mut self,
        step: u64,
        rel: i64,
        sweep: u64,
        n: u16,
        gap: u64,
    ) -> Result<Option<Report>, &'static str> {
        let batch = self.next(step, rel, sweep, n, gap);
        self.c.ingest(batch[0].received, &batch)
    }

    fn complete(&mut self, step: u64) -> Option<Report> {
        for k in -14..36 {
            let got = self
                .put(step, k, 18, 10, 101)
                .expect("a clean full-size turn");
            if self.c.cue().0 > step as usize || got.is_some() {
                return got;
            }
        }
        panic!("clean turn {step} did not complete: {:?}", self.c.cue());
    }

    fn start_arc(&mut self, step: u64) {
        // Exactly 34 full packets after entering this step, including 22
        // initial stationary packets. At packet 35 the turn is still partial.
        for k in -22..12 {
            assert!(matches!(self.put(step, k, 24, 10, 101), Ok(None)));
        }
        assert_eq!(self.c.cue().0, step as usize);
        assert!(matches!(self.c.cue().1, Phase::Turn | Phase::Hold));
    }

    fn require_home(&mut self, step: u64) {
        // The channel is back to n=10, but the wrong stationary endpoint
        // cannot become the new start, regardless of how long it is held.
        for _ in 0..14 {
            assert!(matches!(self.put(step, 28, 24, 10, 101), Ok(None)));
            assert_ne!(self.c.cue().1, Phase::Still);
        }
        // Only a new full plateau at the original start can rearm.
        for _ in 0..5 {
            assert!(matches!(self.put(step, -1, 24, 10, 101), Ok(None)));
        }
        assert_ne!(self.c.cue().1, Phase::Still);
        for _ in 0..10 {
            assert!(matches!(self.put(step, -1, 24, 10, 101), Ok(None)));
        }
        assert_eq!(self.c.cue().1, Phase::Still);
    }
}

#[test]
fn one_nine_pair_packet_restarts_only_the_current_step() {
    for gap in [91, 101] {
        let mut w = Wire::new();
        assert!(w.complete(0).is_none());
        let done = w.c.progress().done;
        assert!(done[0].is_some());
        w.start_arc(1);
        let budget = w.c.cue().2;
        let prior = w.c.0.as_ref().unwrap();
        let (start, first, last, seq, home) = (
            prior.start,
            prior.first.unwrap(),
            prior.last.unwrap(),
            prior.seq,
            prior.home,
        );
        assert!(home.is_some());

        let result = w.put(1, 12, 24, 9, gap);
        assert!(
            matches!(result, Ok(None)),
            "single complete n=9 with {gap}ms: {result:?}"
        );
        assert_eq!(w.c.cue().0, 1);
        assert_eq!(w.c.cue().1, Phase::Retry);
        assert!(
            w.c.cue().2 < budget,
            "automatic recovery extended the watchdog"
        );
        // Compare by name so this RED also compiles against the pre-feature
        // baseline, where Issue::Batch does not yet exist.
        assert_eq!(format!("{:?}", w.c.progress().issue), "Some(Batch)");
        assert_eq!(w.c.progress().done, done);

        let after = w.c.0.as_ref().unwrap();
        assert_eq!(after.start, start);
        assert_eq!(after.home, home);
        assert_eq!(after.seq, seq + 9);
        assert!(after.first.is_some_and(|s| s == first));
        assert!(
            after
                .last
                .is_some_and(|s| s.count == 9 && s.utc == last.utc + gap)
        );
        assert!(after.turns[0].is_some());

        w.require_home(1);
        assert_eq!(w.c.progress().done, done);
        assert!(w.complete(1).is_none());
        let report = w
            .complete(2)
            .expect("independent third turn after recovery");
        assert!(report.has_case_axes());
        assert!(report.max_error < 1.);
    }
}

#[test]
fn second_nine_pair_packet_in_the_same_step_is_fatal() {
    for returned_to_ten in [false, true] {
        let mut w = Wire::new();
        w.start_arc(0);
        assert_eq!(w.i, 34);
        assert!(matches!(w.put(0, 12, 24, 9, 91), Ok(None)));
        if returned_to_ten {
            w.require_home(0);
            for k in 0..12 {
                assert!(matches!(w.put(0, k, 24, 10, 101), Ok(None)));
            }
            assert!(matches!(w.c.cue().1, Phase::Turn | Phase::Hold));
        }
        assert!(
            w.put(0, if returned_to_ten { 12 } else { 13 }, 24, 9, 101)
                .is_err(),
            "a second n=9 was tolerated; returned to n=10: {returned_to_ten}"
        );
        assert!(w.c.0.is_none(), "fatal fault retained a usable capture");
    }
}

#[test]
fn length_exception_does_not_mask_bad_pairing_or_a_fault() {
    for fault in 0..6 {
        let mut w = Wire::new();
        w.start_arc(0);
        let n = match fault {
            0 => 10, // only nine rows delivered despite advertising ten
            1 => 8,  // full packet, but a two-row size change
            _ => 9,
        };
        let mut batch = w.next(0, 12, 24, n, if fault == 3 { 160 } else { 101 });
        match fault {
            0 => {
                batch.pop();
            }
            2 => batch.iter_mut().for_each(|p| p.sequence += 1),
            4 => batch[0].gyro[0] = i16::MIN,
            5 => batch.iter_mut().for_each(|p| p.gyro_utc_ms += 2),
            _ => {}
        }
        let got = w.c.ingest(batch[0].received, &batch);
        assert!(got.is_err(), "fault {fault} was not fatal: {got:?}");
        assert!(w.c.0.is_none());
    }
}

#[test]
fn a_nine_pair_packet_before_six_stable_batches_is_fatal() {
    let mut w = Wire::new();
    for _ in 0..5 {
        assert!(matches!(w.put(0, -1, 24, 10, 101), Ok(None)));
    }
    assert!(w.put(0, -1, 24, 9, 91).is_err());
    assert!(w.c.0.is_none());
}
