//! Segment a single qualified, foreground-only stream. The original sensor
//! stamps and every in-motion pair go into the independent trajectory check.
//! Never compare the user to a nominal right angle or train on the control.
use super::*;
use crate::arm::calibration::NaturalError as ErrArc;

fn separation(a: V, b: V) -> Option<f64> {
    Some(dot(unit(a)?, unit(b)?).clamp(-1., 1.).acos().to_degrees())
}
fn average(rows: &[Sample]) -> Option<V> {
    let n = rows.len();
    let a = rows
        .iter()
        .try_fold([0.; 3], |a, p| Some(add(a, signed(p.acc)?)))?;
    (n > 0).then(|| mul(a, 1. / n as f64))
}
// Smallest WHOLE suffix spanning at least 500 ms and 50 samples. The
// extra direction check rejects a slow creep within the original 6% ball.
fn suffix(rows: &[Sample]) -> Option<(usize, Option<Rest>)> {
    let n = usize::from(rows.first()?.count);
    if n == 0 {
        return None;
    }
    // Work backwards: a row's delta belongs to the interval *before*
    // this batch. Both clocks must span the full plateau independently.
    let (mut a_ms, mut g_ms) = (0u32, 0u32);
    let offset = rows.chunks_exact(n).enumerate().rev().find_map(|(i, b)| {
        let eligible = rows.len() - i * n >= 50 && a_ms >= 500 && g_ms >= 500;
        a_ms += u32::from(b[0].a_ms);
        g_ms += u32::from(b[0].g_ms);
        eligible.then_some(i * n)
    })?;
    let tail = &rows[offset..];
    let still = (|| {
        let a = average(&tail[..n])?;
        let b = average(&tail[tail.len() - n..])?;
        if separation(a, b)? > MOVE / 2. {
            return None;
        }
        let samples: Vec<_> = tail.iter().map(|p| (p.acc, p.gyro)).collect();
        Rest::from_counts(&samples)
    })();
    Some((offset, still))
}
fn away(batch: &[Sample], base: Rest) -> bool {
    // Trigger detection only. The floor is one count on each signed axis;
    // these counts never substitute for a calibrated motion threshold.
    let noise = base.peak_rate * 2. + 3_f64.sqrt();
    batch
        .iter()
        .any(|r| signed(r.gyro).is_some_and(|v| norm(sub(v, base.b)) > noise))
}
impl Trial {
    pub(super) fn clear_step(&mut self) {
        self.raw.clear();
        self.before = 0;
        self.turn = None;
        self.home = None;
        self.partial = None;
        self.phase = Phase::Prepare;
        self.ui = Progress {
            done: self.ui.done,
            ..Default::default()
        };
        self.start = None;
        self.elapsed = 0;
    }

    fn reject(&mut self, issue: Issue) {
        self.raw.clear();
        // Keep only the pre-turn rest as an anchor. No second motion
        // buffer and no reset of the watchdog or packet sequence.
        self.turn = None;
        self.ui.issue = Some(issue);
        self.phase = Phase::Retry;
    }

    fn matches_start(&self, pose: V) -> bool {
        if let Some(home) = self.home
            && separation(home, pose).is_none_or(|d| d > 12.)
        {
            return false;
        }
        match (self.index, self.turns[0], self.turns[1]) {
            (1, Some(a), _) => separation(a.a.a, pose).is_some_and(|d| d <= 12.),
            // The first raised edge need not be vertical. Its endpoint
            // is *not* the starting direction for checking the third axis.
            (2, Some(a), Some(b)) => Fit::third_start(a, b, pose),
            (0, _, _) => true,
            _ => false,
        }
    }

    fn align(&mut self, n: usize) {
        let Some((start, pose)) = suffix(&self.raw) else {
            return;
        };
        self.raw.drain(..start);
        let Some(pose) = pose else {
            if self.phase != Phase::Retry {
                self.ui.issue = Some(Issue::Still);
            }
            return;
        };
        if !self.matches_start(pose.a) {
            if self.phase != Phase::Retry {
                self.ui.issue = Some(Issue::Position);
            }
            return;
        }
        // Every automatic rearm consumes a new complete plateau, without
        // restarting the sensor, extending the timeout, or losing good turns.
        // Only the first plateau defines this step's reference. Several
        // small nudges must not walk its home across the dial.
        if self.home.is_none() {
            self.home = unit(pose.a);
        }
        self.before = self.raw.len() / n;
        self.phase = Phase::Still;
        self.partial = None;
        self.turn = Some(pose);
        self.ui.issue = None;
        self.ui.angle = Some(0.);
    }

    fn evaluate(&self, pre: Rest, post: Rest, end: usize) -> Result<Turn, Issue> {
        let n = usize::from(self.raw[0].count);
        Turn::natural(pre, post, &self.raw[self.before * n..end]).map_err(|why| match why {
            ErrArc::Short => Issue::Short,
            ErrArc::Long => Issue::Long,
            ErrArc::TooFast => Issue::TooFast,
            ErrArc::Unsteady => Issue::Unsteady,
            ErrArc::Axis => Issue::Axis,
            ErrArc::Bend => Issue::Bend,
            ErrArc::Bias => Issue::Bias,
            ErrArc::Control => Issue::Control,
        })
    }

    pub(super) fn add_batch(
        &mut self,
        batch: &[Pair],
        at: Stamp,
    ) -> Result<Option<Report>, &'static str> {
        let n = batch.len();
        if self.raw.len() + n > MAX_ROWS {
            return Err("Sample capacity reached. Both sensors were asked to stop.");
        }
        if self.raw.capacity() == 0 {
            self.raw = Vec::with_capacity(MAX_ROWS);
        }
        let prior = self.last.unwrap_or(at);
        let a_ms = u8::try_from(at.utc - prior.utc).map_err(|_| CLOCK)?;
        let g_ms = u8::try_from(at.g_utc - prior.g_utc).map_err(|_| CLOCK)?;
        let appended = self.raw.len();
        // The channel carries <= MAX_QUEUED per batch (64 at present).
        let count = u8::try_from(at.count).map_err(|_| BAD)?;

        self.raw.extend(batch.iter().map(|p| Sample {
            acc: p.acc,
            gyro: p.gyro,
            a_ms,
            g_ms,
            count,
            paused: false,
        }));
        let Some(base) = self.turn else {
            self.align(n);
            return Ok(None);
        };
        let batch = &self.raw[appended..];
        let latest = average(batch).and_then(|v| separation(base.a, v));
        self.ui.angle = latest;
        if self.phase == Phase::Still {
            if latest.is_some_and(|d| d <= MOVE) {
                // Keep one rolling rest, not all the time spent waiting.
                // Freeze the pre-motion boundary on the first gyro evidence.
                if !away(batch, base)
                    && let Some((i, Some(pose))) = suffix(&self.raw)
                    && self.matches_start(pose.a)
                    // Freeze the first actual rest, not the most recent
                    // almost-flat part of a gradual acceleration. A short
                    // ring may discard *only* direction- and rate-neutral
                    // windows relative to the original ready reference.
                    && separation(base.a,pose.a).is_some_and(|d|
                        d.to_radians() <= 3_f64.sqrt().atan2(norm(base.a)))
                    && norm(sub(pose.b,base.b)) <=
                        (base.peak_rate+pose.peak_rate+3_f64.sqrt())/((self.raw.len()-i) as f64).sqrt()
                    && self.raw[i..].chunks_exact(n).all(|b| !away(b, base))
                {
                    self.raw.drain(..i);
                    self.before = self.raw.len() / n;
                }
                return Ok(None);
            }
        }

        // The user gets a rest cue immediately when the turn slows, never
        // a marker that they have to chase. No plateau, no endpoint.
        self.phase = if !away(batch, base) {
            Phase::Hold
        } else {
            Phase::Turn
        };
        self.ui.issue = None;
        let Some((end, post)) = suffix(&self.raw) else {
            return Ok(None);
        };
        if end <= self.before * n {
            return Ok(None);
        }
        let Some(post) = post else {
            if self.phase == Phase::Hold {
                self.ui.issue = Some(Issue::Still);
            }
            return Ok(None);
        };
        // Ready already passed the complete plateau checks. Its
        // physical zero must not follow the first few degrees of travel.
        let pre = base;
        let Some(deg) = separation(pre.a, post.a) else {
            self.reject(Issue::Unsteady);
            return Ok(None);
        };
        self.ui.angle = Some(deg);
        // In-flight samples can flatten out briefly. A brake within the
        // endpoint window is not a stationary endpoint. Delay judgement
        // until this actual rest is supported by both sensors.
        // A slow eased stop may barely change the support vector and
        // still have a long braking tail. Do not mix it into the bias
        // estimate. Wait for a complete gyro rest, not just quiet gravity.
        if self.raw[end..].chunks_exact(n).any(|b| away(b, pre)) {
            self.phase = Phase::Hold;
            self.ui.issue = Some(Issue::Still);
            return Ok(None);
        }
        // A genuine return home is a new starting rest, never a
        // continuation through a reversal. The watchdog is unchanged.
        if deg <= MOVE {
            self.turn = None;
            self.phase = Phase::Prepare;
            self.align(n);
            return Ok(None);
        }
        let rate = norm(sub(post.b, pre.b));
        let support = self.raw[self.before * n..end]
            .iter()
            .map(|p| signed(p.gyro).map_or(0., |v| norm(sub(v, pre.b)) * p.dt()))
            .sum::<f64>();
        if support < 1e-8 {
            self.reject(Issue::NoMotion);
            return Ok(None);
        }
        let predicted_gain = deg.to_radians() / support;
        if post.peak_rate * predicted_gain > 0.05 || rate * predicted_gain > 0.04 {
            self.phase = Phase::Hold;
            self.ui.issue = Some(Issue::Still);
            return Ok(None);
        }
        // A very slow braking tail can stay under the single-sample
        // threshold yet bias a long integral. Test the shift that using
        // the end rest would introduce into the mean-zero integral.
        // Set aside 1/5 of the existing 5% rate-consistency budget.
        // Wait for a real rest instead of accepting or restarting.
        let duration = self.raw[self.before * n..end]
            .iter()
            .map(|p| p.dt())
            .sum::<f64>();
        if 0.5 * rate * duration > 0.01 * support {
            self.phase = Phase::Hold;
            self.ui.issue = Some(Issue::Still);
            return Ok(None);
        }
        let turn = match self.evaluate(pre, post, end) {
            Ok(t) => t,
            Err(Issue::Short) => {
                // A short *resting* arc is an intermediate hold. Preserve
                // its start and all motion; do not make a new radio request.
                // A settled return can still re-arm at the original pose.
                let axis = unit(cross(post.a, pre.a));
                let wrong_axis = deg > 12.
                    && match (self.index, self.turns[0], self.turns[1], axis) {
                        (1, Some(a), _, Some(v)) => {
                            dot(a.physical, v).abs() > 12_f64.to_radians().sin()
                        }
                        (2, Some(a), Some(b), Some(v)) => {
                            // Even a partial held-out arc must have the
                            // signed direction predicted by the first
                            // two references. It never trains them.
                            let bias = mul(add(pre.b, post.b), 0.5);
                            let delta = self.raw[self.before * n..end]
                                .iter()
                                .try_fold([0.; 3], |sum, p| {
                                    Some(add(sum, mul(sub(signed(p.gyro)?, bias), p.dt())))
                                });
                            !Fit::third_axis(a, b, v)
                                || delta.is_none_or(|d| !Fit::predicts_axis(a, b, d, v))
                        }
                        _ => false,
                    };
                let Some(axis) = axis else {
                    self.reject(Issue::Axis);
                    return Ok(None);
                };
                if wrong_axis {
                    self.reject(Issue::Axis);
                } else if self.partial.is_some_and(|(peak, reference)| {
                    deg + MOVE < peak
                        || (peak > 12.
                            && deg > 12.
                            && separation(reference, axis).is_none_or(|d| d > 12.))
                }) {
                    self.reject(Issue::Bend);
                } else {
                    let (peak, reference) = self.partial.unwrap_or((deg, axis));
                    self.partial =
                        Some((peak.max(deg), if peak <= 12. { axis } else { reference }));
                    // The entire suffix passed both original rest tests.
                    // Keep the samples, not just a synthetic zero in their place.
                    for row in &mut self.raw[end..] {
                        row.paused = true;
                    }
                    self.phase = Phase::Hold;
                    self.ui.issue = Some(Issue::Short);
                }
                return Ok(None);
            }
            Err(reason) => {
                self.reject(reason);
                return Ok(None);
            }
        };
        // Re-evaluate the *actual* integrated rate at each endpoint.
        // The independent fit recomputes these checks against the shared gain.
        let gain = turn.reference_degrees().to_radians() / norm(turn.raw);
        if !gain.is_finite() || pre.peak_rate * gain > 0.05 {
            self.reject(Issue::Bias);
            return Ok(None);
        }
        if post.peak_rate * gain > 0.05 || rate * gain > 0.04 {
            self.phase = Phase::Hold;
            self.ui.issue = Some(Issue::Still);
            return Ok(None);
        }
        if self.index == 1 {
            let a = self.turns[0].ok_or(BAD)?;
            if dot(a.physical, turn.physical).abs() > 12_f64.to_radians().sin() {
                self.reject(Issue::Axis);
                return Ok(None);
            }
            if !Fit::consistent_references(a, turn) {
                self.reject(Issue::Tilt);
                return Ok(None);
            }
        }
        if self.index == 2 {
            let [Some(a), Some(b)] = self.turns else {
                return Err(BAD);
            };
            if !Fit::third_axis(a, b, turn.physical) {
                self.reject(Issue::Axis);
                return Ok(None);
            }
            let Some(fit) = Fit::train(a, b, turn) else {
                self.reject(Issue::Control);
                return Ok(None);
            };
            // The held-out rotation must pass independently. It can
            // validate sensor scale and axes without proving the
            // orientation of the labelled edges on the case.
            return Ok(Some(Report {
                max_error: fit.max_error_deg(),
                fit,
            }));
        }
        self.turns[self.index] = Some(turn);
        self.ui.done[self.index] = Some(turn.reference_degrees());
        self.index += 1;
        self.clear_step();
        Ok(None)
    }
}
