//! Single active wizard observer. No references to transport, profiles or raw rows.
use super::{Cue, Issue, Progress, RestGate, Stage};
use crate::arm::{BatchChange, Criterion};
use crate::diagnostics::{
    Event, EventKind as Kind, Metric, MetricKind as Unit, Operation as Op, Outcome as ResultCode,
    Phase, Quality, Reason, Subsystem as Sub, Window, emit, record,
};
use crate::watch::arm_api::{ArmPhase, ArmView};
use std::time::Instant;

#[derive(Default)]
pub(super) struct Session {
    attempt: u32,
    worker_reason: Option<Reason>,
    since: Option<Instant>,
    last: Option<(u8, Phase, Reason)>,
    accepted: u8,
    step: u8,
    closing: bool,
    terminal: bool,
}
impl Session {
    fn send(
        &self,
        now: Instant,
        kind: Kind,
        phase: Phase,
        reason: Reason,
        quality: Quality,
        measurement: Option<Metric>,
        window: Option<Window>,
    ) {
        let Some(start) = self.since else { return };
        emit(Event {
            attempt: self.attempt,
            kind,
            step: Some(self.step),
            phase,
            reason,
            elapsed: now.saturating_duration_since(start),
            metric: measurement,
            quality,
            window,
        });
    }
    pub(super) fn begin(&mut self, now: Instant) {
        use std::sync::atomic::{AtomicU32, Ordering};
        // A per-process ordinal, not a watch, user, session or stream identifier.
        static ATTEMPT: AtomicU32 = AtomicU32::new(1);
        *self = Self {
            attempt: ATTEMPT.fetch_add(1, Ordering::Relaxed),
            since: Some(now),
            step: 1,
            ..Default::default()
        };
        self.send(
            now,
            Kind::Start,
            Phase::Starting,
            Reason::NONE,
            Quality::Waiting,
            None,
            None,
        );
    }
    pub(super) fn boundary(&mut self, now: Instant, v: ArmView) {
        if self.since.is_none() || self.terminal {
            return;
        }
        // A complete transport rejection may arrive between UI frames,
        // including together with the final Stop. Preserve only a recognized
        // code, never the text or contents of the underlying packet.
        for note in [v.stop_detail.trigger, v.stop_detail.issue, v.note] {
            let code = match note {
                "Paired data expired." => "B09",
                "Unrecognized motion frame." => "B10",
                _ => note.split_once(':').map_or("", |x| x.0),
            };
            let reason = Reason::from_code(code);
            if reason != Reason::NONE && self.worker_reason.is_none() {
                self.worker_reason = Some(reason);
                self.send(
                    now,
                    Kind::Reason,
                    Phase::Closing,
                    reason,
                    Quality::Rejected,
                    None,
                    None,
                );
            }
        }
        let (phase, reason) = match v.phase {
            ArmPhase::Starting => (Phase::Starting, "S1"),
            ArmPhase::Waiting => (Phase::Waiting, "S2"),
            ArmPhase::Queued | ArmPhase::Catalogue => (Phase::Starting, "S0"),
            ArmPhase::Stopped | ArmPhase::Unverified => {
                let verified = v.phase == ArmPhase::Stopped
                    && v.stop_ack == [true; 2]
                    && !v.stop_detail.timed_out
                    && !v.stop_detail.lost
                    && !v.stop_detail.sensors.iter().any(|x| x.after_ack != 0);
                for (i, s) in v.stop_detail.sensors.iter().enumerate() {
                    let result = if s.after_ack != 0 {
                        ResultCode::Unverified
                    } else if v.stop_ack[i] && (s.code == Some(200) || !s.required) {
                        ResultCode::Acknowledged
                    } else if v.stop_detail.timed_out {
                        ResultCode::Timeout
                    } else if s.code.is_some_and(|c| c != 200) {
                        ResultCode::Rejected
                    } else if !s.required {
                        ResultCode::Skipped
                    } else {
                        ResultCode::Unverified
                    };
                    record(Sub::Calibration, [Op::StopAcc, Op::StopGyro][i], result);
                }
                let code = if verified {
                    "S3"
                } else if v.stop_detail.timed_out {
                    "S4"
                } else {
                    "S5"
                };
                self.send(
                    now,
                    Kind::Stop,
                    if verified {
                        Phase::Closing
                    } else {
                        Phase::Unverified
                    },
                    Reason::from_code(code),
                    if verified {
                        Quality::Verified
                    } else {
                        Quality::Unverified
                    },
                    None,
                    None,
                );
                self.terminal = true;
                return;
            }
            ArmPhase::Stopping | ArmPhase::Tail => {
                self.closing(now, "X9");
                return;
            }
            _ => return,
        };
        let reason = Reason::from_code(reason);
        if self.last != Some((self.step, phase, reason)) {
            self.send(
                now,
                Kind::Phase,
                phase,
                reason,
                Quality::Waiting,
                None,
                None,
            );
            self.last = Some((self.step, phase, reason));
        }
    }
    fn rate_stats(
        &self,
        now: Instant,
        source: Kind,
        ms: u32,
        pairs: u32,
        r: crate::arm::RestRates,
    ) {
        for (code, kind, value, limit) in [
            ("V8", Unit::RadiansPerSecond, r.rms, 0.05),
            ("V9", Unit::Degrees, r.excursion_deg, r.limit_deg),
            ("V10", Unit::Above, f64::from(r.max_events), 1.),
        ] {
            self.send(
                now,
                source,
                Phase::Hold,
                Reason::from_code(code),
                if value > limit {
                    Quality::Rejected
                } else {
                    Quality::Waiting
                },
                Some(Metric {
                    kind,
                    value,
                    threshold: Some(limit),
                }),
                Some(Window {
                    ms,
                    pairs,
                    packet: None,
                }),
            );
        }
    }
    // Two aggregate decisions for the same attempt and step. F4/V2 mark
    // an admitted turn only, not a profile or either sensor's Stop ACK.
    pub(super) fn tail_check(
        &mut self,
        now: Instant,
        audit: Option<crate::arm::TailAudit>,
        valid: bool,
    ) {
        use crate::arm::TailResult::*;
        let Some(a) = audit else {
            return;
        };
        let decision = match a.outcome {
            Recovered if valid => "F4",
            NoPlateau => "F5",
            Budget => "F6",
            Gravity => "F7",
            Spin => "F8",
            Geometry | Recovered => "F9",
            Sparse if valid => "V2",
            Energy => "V3",
            Excursion => "V4",
            Recurrent => "V5",
            Inconsistent => "V6",
            Sparse | Pose => "V7",
        };
        self.step = a.step;
        if let Some(r) = a.rates {
            self.rate_stats(now, Kind::PairedWindows, a.reduced.ms, a.reduced.pairs, r);
        }
        for (code, check, quality) in [
            (
                if decision.starts_with("V") {
                    "V1"
                } else {
                    "F3"
                },
                a.original,
                Quality::Waiting,
            ),
            (
                decision,
                a.reduced,
                if matches!(decision, "F4" | "V2") {
                    Quality::Accepted
                } else {
                    Quality::Rejected
                },
            ),
        ] {
            self.send(
                now,
                Kind::Reason,
                Phase::Hold,
                Reason::from_code(code),
                quality,
                check.metric.map(comparison),
                (check.pairs > 0).then_some(Window {
                    ms: check.ms,
                    pairs: check.pairs,
                    packet: None,
                }),
            );
        }
    }
    pub(super) fn split(&self, now: Instant, b: Option<BatchChange>) {
        let Some(b) = b else { return };
        self.send(
            now,
            if b.recovered {
                Kind::Retry
            } else {
                Kind::Reason
            },
            if b.recovered {
                Phase::Retry
            } else {
                Phase::Failed
            },
            Reason::from_code(if b.incomplete { "B03" } else { "B02" }),
            Quality::Rejected,
            Some(Metric {
                kind: Unit::Pairs,
                value: f64::from(b.actual),
                threshold: Some(f64::from(b.expected)),
            }),
            Some(Window {
                ms: 0,
                packet: Some(b.deltas),
                pairs: u32::from(b.actual),
            }),
        );
    }
    pub(super) fn closing(&mut self, now: Instant, why: &'static str) {
        if self.closing || self.terminal {
            return;
        }
        self.closing = true;
        self.send(
            now,
            Kind::Phase,
            Phase::Closing,
            Reason::from_code(why),
            Quality::Waiting,
            None,
            None,
        );
    }
    pub(super) fn abort(&mut self, now: Instant, err: &'static str, step_ms: u64) {
        let time = err.starts_with("No step completed");
        let reason = if time {
            "TIMEOUT"
        } else if err.starts_with("The paired stream had a gap") {
            "B11"
        } else if err.starts_with("The sample sequence changed") {
            "B12"
        } else if err.starts_with("The paired stream had no Start") {
            "B13"
        } else if err.starts_with("A sensor clipped") {
            "X7"
        } else if err.starts_with("Sample capacity") {
            "CAPACITY"
        } else {
            err.split_once(':').map_or("X8", |x| x.0)
        };
        self.send(
            now,
            if time { Kind::Timeout } else { Kind::Reason },
            Phase::Failed,
            Reason::from_code(reason),
            Quality::Rejected,
            time.then_some(Metric {
                kind: Unit::Milliseconds,
                value: step_ms as f64,
                threshold: Some(60000.),
            }),
            None,
        );
    }
    pub(super) fn reset(&mut self, now: Instant) {
        self.send(
            now,
            Kind::Retry,
            Phase::Prepare,
            Reason::from_code("RESET"),
            Quality::Waiting,
            None,
            None,
        );
        self.last = None;
    }
    pub(super) fn end(&mut self, phase: Stage) {
        if self.since.is_none() {
            return;
        }
        let (state, q) = match phase {
            Stage::Complete => (Phase::Complete, Quality::Verified),
            Stage::Cancelled => (Phase::Cancelled, Quality::Unknown),
            Stage::Unverified => (Phase::Unverified, Quality::Unverified),
            Stage::Failed => (Phase::Failed, Quality::Rejected),
            _ => return,
        };
        let now = Instant::now();
        if self.closing && !self.terminal {
            self.send(
                now,
                Kind::Stop,
                state,
                Reason::from_code("S5"),
                Quality::Unverified,
                None,
                None,
            );
        }
        self.send(now, Kind::Phase, state, Reason::NONE, q, None, None);
        self.since = None;
    }
    pub(super) fn accept(&mut self, now: Instant, complete: u8) {
        while self.accepted < complete.min(3) {
            self.accepted += 1;
            self.step = self.accepted;
            // Accepted means a complete local move. The final sensor
            // report is still blocked until both Stop replies and tail.
            self.send(
                now,
                Kind::Accept,
                if self.step == 3 {
                    Phase::Closing
                } else {
                    Phase::Prepare
                },
                Reason::from_code(["A1", "A2", "A3"][usize::from(self.step - 1)]),
                Quality::Accepted,
                None,
                None,
            );
        }
    }
    pub(super) fn observe(
        &mut self,
        now: Instant,
        index: usize,
        cue: Cue,
        p: Progress,
        code: &'static str,
    ) {
        self.accept(now, index as u8);
        self.step = index as u8 + 1;
        let phase = match cue {
            Cue::Prepare => Phase::Prepare,
            Cue::Still => Phase::Still,
            Cue::Turn => Phase::Turn,
            Cue::Hold => Phase::Hold,
            Cue::Retry => Phase::Retry,
        };
        let suffix = match (code, p.gate, p.issue) {
            ("R7", RestGate::Drift, _) => "R7d",
            ("R7", RestGate::Zero, _) => "R7z",
            ("H7", RestGate::Drift, _) => "H7d",
            ("H5", RestGate::Zero, _) => "H7z",
            ("R4", RestGate::Noise, _) => "R4p",
            ("H4", RestGate::Noise, _) => "H4p",
            _ => code,
        };
        let reason = Reason::from_code(suffix);
        let key = (self.step, phase, reason);
        if self.last == Some(key) {
            return;
        }
        let changed = self
            .last
            .is_none_or(|(s, f, _)| s != self.step || f != phase);
        self.last = Some(key);
        if p.issue == Some(Issue::Batch) {
            return;
        } // captured with the measured lengths.
        let kind = if cue == Cue::Retry {
            Kind::Retry
        } else if changed {
            Kind::Phase
        } else {
            Kind::Reason
        };
        let quality = if cue == Cue::Retry {
            Quality::Rejected
        } else {
            Quality::Waiting
        };
        // Only endpoint checks or initial stability, never the pose angle.
        let relevant = matches!(cue, Cue::Hold | Cue::Retry | Cue::Prepare)
            && matches!(p.issue, Some(Issue::Still | Issue::Bias));
        let metric = if relevant {
            p.check.metric.map(comparison)
        } else {
            None
        };
        let window = (relevant && p.check.pairs > 0).then_some(Window {
            ms: p.check.ms,
            packet: None,
            pairs: p.check.pairs,
        });
        self.send(now, kind, phase, reason, quality, metric, window);
        if cue == Cue::Hold
            && let Some(r) = p.rates
        {
            let source = if p.gate == RestGate::Rotation {
                Kind::RotationWindow
            } else {
                Kind::RestWindow
            };
            self.rate_stats(now, source, p.check.ms, p.check.pairs, r);
        }
    }
}

fn comparison(m: Criterion) -> Metric {
    let (kind, value, limit) = match m {
        Criterion::Degrees(v, l) => (Unit::Degrees, v, l),
        Criterion::Percent(v, l) => (Unit::Percent, v, l),
        Criterion::Counts(v, l) => (Unit::Counts, v, l),
        Criterion::Rate(v, l) => (Unit::RadiansPerSecond, v, l),
    };
    Metric {
        kind,
        value,
        threshold: Some(limit),
    }
}
