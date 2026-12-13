//! Segment a single qualified, foreground-only stream. The original sensor
//! stamps and every in-motion pair go into the independent trajectory check.
//! Never compare the user to a nominal right angle or train on the control.
use super::*;
use crate::arm::calibration::NaturalError as ErrArc;

fn separation(a: V, b: V) -> Option<f64> {
    Some(dot(unit(a)?, unit(b)?).clamp(-1., 1.).acos().to_degrees())
}
fn average(rows: &[Pair]) -> Option<V> {
    let n = rows.len();
    let a = rows
        .iter()
        .try_fold([0.; 3], |a, p| Some(add(a, signed(p.acc)?)))?;
    (n > 0).then(|| mul(a, 1. / n as f64))
}
// Smallest WHOLE suffix spanning at least 500 ms and 50 samples. The
// extra direction check rejects a slow creep within the original 6% ball.
fn suffix(rows: &[Pair]) -> Option<(usize, Option<Rest>)> {
    let n = usize::from(rows.first()?.batch_count);
    if n == 0 {
        return None;
    }
    let at = rows.last()?;
    let offset = rows.chunks_exact(n).enumerate().rev().find_map(|(i, b)| {
        (rows.len() - i * n >= 50
            && at.utc_ms.checked_sub(b[0].utc_ms)? >= 500
            && at.gyro_utc_ms.checked_sub(b[0].gyro_utc_ms)? >= 500)
            .then_some(i * n)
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
fn away(batch: &[Pair], base: Rest) -> bool {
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
        self.phase = Phase::Prepare;
        self.at_motion = 0;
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
        self.turn = Some(pose);
        self.ui.issue = None;
        self.ui.angle = Some(0.);
    }

    fn evaluate(&self, pre: Rest, post: Rest, end: usize) -> Result<Turn, Issue> {
        let n = usize::from(self.raw[0].batch_count);
        let first = Stamp::from(&self.raw[0]);
        let mut previous = Stamp::from(&self.raw[self.before * n - 1]);
        let mut motion = Vec::with_capacity(end - self.before * n);
        for b in self.raw[self.before * n..end].chunks_exact(n) {
            let now = Stamp::from(&b[0]);
            let dt = now
                .seconds_per_sample(previous, first)
                .ok_or(Issue::Unsteady)?;
            motion.extend(b.iter().map(|p| (p.acc, p.gyro, dt)));
            previous = now;
        }
        Turn::natural(pre, post, &motion).map_err(|why| match why {
            ErrArc::Short => Issue::Short,
            ErrArc::Long => Issue::Long,
            ErrArc::TooFast => Issue::TooFast,
            ErrArc::TooSlow => Issue::TooSlow,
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
            self.reject(Issue::TooSlow);
            return Ok(None);
        }
        if self.raw.capacity() == 0 {
            self.raw = Vec::with_capacity(MAX_ROWS);
        }
        self.raw.extend_from_slice(batch);
        let Some(base) = self.turn else {
            self.align(n);
            return Ok(None);
        };
        let latest = average(batch).and_then(|v| separation(base.a, v));
        self.ui.angle = latest;
        if self.phase == Phase::Still {
            if latest.is_some_and(|d| d <= MOVE) {
                // Keep one rolling rest, not all the time spent waiting.
                // Freeze the pre-motion boundary on the first gyro evidence.
                if !away(batch, base)
                    && let Some((i, Some(pose))) = suffix(&self.raw)
                    && self.matches_start(pose.a)
                    && separation(base.a, pose.a).is_some_and(|d| d <= MOVE)
                    && self.raw[i..].chunks_exact(n).all(|b| !away(b, base))
                {
                    self.raw.drain(..i);
                    self.before = self.raw.len() / n;
                } else if at.utc - self.raw[self.before * n].utc_ms > 500 && !away(batch, base) {
                    // A slow, eased lift can spend more than one plateau
                    // near the starting pose. Never forget that onset while
                    // the gyro is still moving. Re-arm only on quiet data.
                    self.clear_motion();
                }
                return Ok(None);
            }
            self.phase = Phase::Turn;
            self.at_motion = self.raw[self.before * n].utc_ms;
        }

        // The user gets a rest cue immediately when the turn slows, never
        // a marker that they have to chase. No plateau, no endpoint.
        self.phase = if !away(batch, base) {
            Phase::Hold
        } else {
            Phase::Turn
        };
        self.ui.issue = None;
        if at.utc - self.at_motion > 7_000 {
            self.reject(Issue::Unsteady);
            return Ok(None);
        }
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
        let Some((_, Some(pre))) = suffix(&self.raw[..self.before * n]) else {
            self.reject(Issue::Bias);
            return Ok(None);
        };
        let Some(deg) = separation(pre.a, post.a) else {
            self.reject(Issue::Unsteady);
            return Ok(None);
        };
        self.ui.angle = Some(deg);
        let prev = Stamp::from(&self.raw[self.before * n - 1]);
        let last = Stamp::from(&self.raw[end - 1]);
        let elapsed = (last.utc - prev.utc) + (last.g_utc - prev.g_utc);
        if elapsed > 12_000 {
            self.reject(Issue::TooSlow);
            return Ok(None);
        }
        // A correction of the resting arm, not an angle measurement.
        // Consume a new rest and never integrate its return.
        if deg <= 12. {
            if !away(batch, base) {
                self.clear_motion();
            }
            return Ok(None);
        }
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
        let rate = norm(sub(post.b, pre.b));
        let support = (self.before * n..end)
            .map(|k| signed(self.raw[k].gyro).map_or(0., |v| norm(sub(v, pre.b))))
            .sum::<f64>()
            / (end - self.before * n) as f64;
        if support < 1e-8 {
            self.reject(Issue::NoMotion);
            return Ok(None);
        }
        let time = elapsed as f64 * 0.0005;
        let predicted_gain = deg.to_radians() / (time * support);
        if post.peak_rate * predicted_gain > 0.05 || rate * predicted_gain > 0.04 {
            self.phase = Phase::Hold;
            self.ui.issue = Some(Issue::Still);
            return Ok(None);
        }
        let turn = match self.evaluate(pre, post, end) {
            Ok(t) => t,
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
    fn clear_motion(&mut self) {
        let (start, elapsed, home) = (self.start, self.elapsed, self.home);
        self.clear_step();
        self.home = home;
        self.start = start;
        self.elapsed = elapsed;
        self.ui.issue = Some(Issue::Still);
    }
}
