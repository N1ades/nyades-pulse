//! Session-local event detector. The raw ring contains one candidate only.
//! The numerical acceptance gate still receives two measured rests and the
//! original, fixed 90-degree reference. Angles below are feedback, not scale.
use super::*;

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
        if separation(a, b)? > LIMIT / 2. {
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
        self.turn = None;
        self.ui.issue = Some(issue);
        self.ui.on_axis = false;
        self.phase = Phase::Retry;
    }
    fn matches_start(&self, pose: V) -> bool {
        // The case frame may later correct each edge by at most 6 degrees.
        // Before it exists, the two readings of the same edge must be
        // compatible with *one* such direction; do not assume a sensor axis.
        match (self.index, self.turns[0]) {
            (1, Some(a)) => separation(a.a.a, pose).is_some_and(|d| d <= 12.),
            (2, Some(a)) => separation(a.b.a, pose).is_some_and(|d| d <= 12.),
            (0, _) => true,
            _ => false,
        }
    }
    fn align(&mut self, n: usize) {
        let Some((start, pose)) = suffix(&self.raw) else {
            return;
        };
        let Some(pose) = pose else {
            self.ui.issue = Some(Issue::Still);
            self.raw.drain(..start);
            return;
        };
        if !self.matches_start(pose.a) {
            self.ui.issue = Some(Issue::Position);
            self.raw.drain(..start);
            return;
        }
        self.raw.drain(..start);
        self.before = self.raw.len() / n;
        self.phase = Phase::Still;
        self.turn = Some(pose);
        self.ui.issue = None;
        self.ui.angle = Some(0.);
    }

    // Both feedback and acceptance use the same path evidence. This does
    // not identify the printed edges. Only the operator can label those.
    // The accelerometer can also see translation: decline an ambiguous arc
    // instead of treating this as a calibrated orientation during motion.
    fn path(&self, pre: Rest, post: Rest, stop: usize, angle: f64) -> Result<(), Issue> {
        let start = unit(pre.a).ok_or(Issue::Still)?;
        let axis = unit(cross(post.a, start)).ok_or(Issue::NoMotion)?;
        let n = usize::from(self.raw[0].batch_count);
        let mut path = 0.;
        let mut net = [0.; 3];
        let first = Stamp::from(&self.raw[0]);
        let mut previous = Stamp::from(&self.raw[self.before * n - 1]);
        let mut high = 0_f64;
        let mut travel = Vec::new();
        let bias = mul(add(pre.b, post.b), 0.5);
        for b in self.raw[self.before * n..stop].chunks_exact(n) {
            let now = Stamp::from(&b[0]);
            let dt = now
                .seconds_per_sample(previous, first)
                .ok_or(Issue::Unsteady)?;
            let dir = average(b).and_then(unit).ok_or(Issue::Bend)?;
            // Compare every full batch with one plane (not its neighbour,
            // which can follow an accumulating twist). Two 6° edge tolerances.
            let d = separation(start, dir).ok_or(Issue::Unsteady)?;
            if dot(dir, axis).abs() > 12_f64.to_radians().sin()
                || dot(cross(dir, start), axis) < -(2. * LIMIT).to_radians().sin()
                || high - d > 2. * LIMIT
                || d - angle > 2. * LIMIT
            {
                return Err(Issue::Bend);
            }
            high = high.max(d);
            let mut norm_sum = 0.;
            for p in b {
                let v = mul(sub(signed(p.gyro).ok_or(Issue::Unsteady)?, bias), dt);
                net = add(net, v);
                norm_sum += norm(v);
            }
            travel.push((
                norm_sum,
                (now.utc - previous.utc) + (now.g_utc - previous.g_utc),
            ));
            path += norm_sum;
            previous = now;
        }
        let length = norm(net);
        if length <= 1e-8 {
            return Err(Issue::NoMotion);
        }
        // Avoid encouraging motion on a still-moving gyro. This is a
        // conservative hint gate, never an alternative fit. No measured
        // endpoint angle is fed back as the declared calibration angle.
        let upper_gain = std::f64::consts::FRAC_PI_2 / length;
        if angle < 90. - LIMIT
            && (post.peak_rate * upper_gain > 0.05 || norm(sub(pre.b, post.b)) * upper_gain > 0.04)
        {
            return Err(Issue::Still);
        }
        if length < path * 0.96 {
            return Err(Issue::Bend);
        }
        // A brief spike followed by rest must not pad a 2-batch impulse to
        // the 300 ms minimum. Trim up to one reference tolerance from each
        // tail for this additional check only. Never trim the fit integral.
        let margin = length * LIMIT / 90.;
        let mut left = margin;
        let lo = travel
            .iter()
            .position(|(v, _)| {
                left -= v;
                left < 0.
            })
            .ok_or(Issue::NoMotion)?;
        let mut right = margin;
        let hi = travel
            .iter()
            .rposition(|(v, _)| {
                right -= v;
                right < 0.
            })
            .ok_or(Issue::NoMotion)?;
        if hi < lo
            || (angle >= 90. - LIMIT && travel[lo..=hi].iter().map(|(_, dt)| dt).sum::<u64>() < 600)
        {
            return Err(Issue::TooFast);
        }
        let aligned = match (self.index, self.turns[0], self.turns[1]) {
            (0, _, _) => true,
            (1, Some(a), _) => dot(axis, a.physical).abs() <= 12_f64.to_radians().sin(),
            (2, Some(a), Some(b)) => {
                unit(cross(b.b.a, a.b.a)).is_some_and(|v| dot(v, axis) >= 12_f64.to_radians().cos())
                    && Fit::predicts_axis(a, b, net, axis)
            }
            _ => false,
        };
        if !aligned {
            return Err(Issue::Axis);
        }
        Ok(())
    }
    pub(super) fn add_batch(
        &mut self,
        batch: &[Pair],
        at: Stamp,
    ) -> Result<Option<Report>, &'static str> {
        if self.phase == Phase::Retry {
            return Ok(None);
        }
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
            if latest.is_some_and(|d| d <= LIMIT) {
                // Keep one rolling rest, not all the time spent waiting.
                // Freeze the pre-motion boundary on the first gyro evidence.
                if !away(batch, base)
                    && let Some((i, Some(pose))) = suffix(&self.raw)
                    && self.matches_start(pose.a)
                    && separation(base.a, pose.a).is_some_and(|d| d <= LIMIT)
                    && self.raw[i..].chunks_exact(n).all(|b| !away(b, base))
                {
                    self.raw.drain(..i);
                    self.before = self.raw.len() / n;
                } else if at.utc - self.raw[self.before * n].utc_ms > 500 {
                    // A small correction or vibration before the actual tilt.
                    // Acquire a new stable start instead of integrating a wait.
                    self.clear_motion();
                }
                return Ok(None);
            }
            self.phase = Phase::Turn;
            self.at_motion = self.raw[self.before * n].utc_ms;
        }
        let in_motion = at.utc - self.at_motion;
        self.phase = if latest.is_some_and(|d| d >= 90. - LIMIT) {
            Phase::Hold
        } else {
            Phase::Turn
        };
        self.ui.issue = None;
        self.ui.on_axis = false;
        // Six seconds is the existing maximum integration window. Allow
        // settling observations after the last sample, never extra integration.
        if in_motion > 7_000 {
            self.reject(if latest.is_some_and(|d| d < 90. - LIMIT) {
                Issue::Short
            } else if latest.is_some_and(|d| d > 90. + LIMIT) {
                Issue::Over
            } else {
                Issue::Unsteady
            });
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
        // Do not mistake a small brake at the beginning of a rest for a
        // stationary gyro sample. Fit checks the measured gain again.
        let prior = &self.raw[..self.before * n];
        let Some((_, Some(pre))) = suffix(prior) else {
            self.reject(Issue::Still);
            return Ok(None);
        };
        let Some(deg) = separation(pre.a, post.a) else {
            self.reject(Issue::Still);
            return Ok(None);
        };
        self.ui.angle = Some(deg);
        let prev = Stamp::from(&self.raw[self.before * n - 1]);
        let last = Stamp::from(&self.raw[end - 1]);
        let duration = ((last.utc - prev.utc) + (last.g_utc - prev.g_utc)) as f64 * 0.0005;
        if duration > 6. {
            self.reject(Issue::TooSlow);
            return Ok(None);
        }
        if deg > 90. + LIMIT {
            self.reject(Issue::Over);
            return Ok(None);
        }
        if deg < LIMIT {
            self.reject(Issue::NoMotion);
            return Ok(None);
        }
        if let Err(issue) = self.path(pre, post, end, deg) {
            if issue == Issue::Still {
                self.ui.issue = Some(Issue::Still);
                self.phase = Phase::Hold;
                return Ok(None);
            }
            self.reject(issue);
            return Ok(None);
        }
        if deg < 90. - LIMIT {
            // A partial rest would re-enter the integral if the wearer
            // continued. Never suggest a movement after that window closes.
            if (at.utc - prev.utc) + (at.g_utc - prev.g_utc) >= 12_000 {
                self.reject(Issue::TooSlow);
                return Ok(None);
            }
            self.phase = Phase::Turn;
            self.ui.on_axis = true;
            self.ui.issue = Some(Issue::Short);
            return Ok(None);
        }
        if duration < 0.3 {
            self.reject(Issue::TooFast);
            return Ok(None);
        }
        let after = (self.raw.len() - end) / n;
        let Some(turn) = Turn::from_batches(&self.raw, self.before, after, 90.) else {
            self.reject(Issue::Bend);
            return Ok(None);
        };
        let gain = std::f64::consts::FRAC_PI_2 / norm(turn.raw);
        if turn.a.peak_rate * gain > 0.05 {
            self.reject(Issue::Bias);
            return Ok(None);
        }
        if turn.b.peak_rate * gain > 0.05 || norm(sub(turn.a.b, turn.b.b)) * gain > 0.04 {
            self.ui.issue = Some(Issue::Still);
            return Ok(None);
        }
        if self.index == 1 {
            let a = self.turns[0].ok_or(BAD)?;
            if separation(a.b.a, turn.b.a).is_none_or(|angle| (angle - 90.).abs() > 12.)
                || dot(a.physical, turn.physical).abs() > 12_f64.to_radians().sin()
            {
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
            if separation(turn.b.a, b.b.a).is_none_or(|d| d > 12.) {
                self.reject(Issue::Axis);
                return Ok(None);
            }
            let Some(fit) = Fit::train(a, b, turn) else {
                self.reject(Issue::Control);
                return Ok(None);
            };
            if fit.case.is_none() {
                self.reject(Issue::Axis);
                return Ok(None);
            }
            return Ok(Some(Report {
                max_error: fit.max_error_deg(),
                fit,
            }));
        }
        self.turns[self.index] = Some(turn);
        self.ui.done[self.index] = Some(deg);
        self.index += 1;
        self.clear_step();
        Ok(None)
    }
    fn clear_motion(&mut self) {
        let (start, elapsed) = (self.start, self.elapsed);
        self.clear_step();
        self.start = start;
        self.elapsed = elapsed;
        self.ui.issue = Some(Issue::Still);
    }
}
