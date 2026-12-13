//! Segment a single qualified, foreground-only stream. The original sensor
//! stamps and every in-motion pair go into the independent trajectory check.
//! Never compare the user to a nominal right angle or train on the control.
use super::*;
#[path = "rate.rs"]
mod rate;
#[path = "tail.rs"]
mod tail;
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
fn spread(rows: &[Sample], n: usize) -> Option<f64> {
    let mut max: f64 = 0.;
    // O(rows) conservative upper bound for atypically tiny (> 64
    // batches per window) input. Do not do quadratic work on UI.
    if rows.len() / n > 64 {
        let middle = average(rows)?;
        for chunk in rows.chunks_exact(n) {
            max = max.max(2. * separation(average(chunk)?, middle)?);
        }
        return Some(max);
    }
    let means: Vec<_> = rows.chunks_exact(n).map(average).collect::<Option<_>>()?;
    for (i, &a) in means.iter().enumerate() {
        for &b in &means[..i] {
            max = max.max(separation(a, b)?);
        }
    }
    Some(max)
}
// Smallest WHOLE suffix spanning at least 500 ms and 50 samples. The
// extra direction check rejects a slow creep within the original 6% ball.
fn suffix(rows: &[Sample], check: &mut Check) -> Option<(usize, Result<Rest, RestGate>)> {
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
    *check = Check::window(tail, n);
    let still = (|| {
        // Compare all complete batch means. When the sensor clocks
        // straddle 499/500 ms, a seventh batch can alias an alternating
        // pair of support directions into identical first/last means.
        let deviation = spread(tail, n).ok_or(RestGate::Gravity)?;
        check.metric = Some(Criterion::Degrees(deviation, MOVE / 2.));
        if deviation > MOVE / 2. {
            return Err(RestGate::Tilt);
        }
        let samples: Vec<_> = tail.iter().map(|p| (p.acc, p.gyro)).collect();
        let (mut mag, mut creep) = (0., 0.);
        let Some(pose) = Rest::measured(&samples, &mut mag, &mut creep) else {
            check.metric = (mag > 0.).then_some(Criterion::Percent(mag * 100., 6.));
            return Err(RestGate::Gravity);
        };
        if pose.creep {
            check.metric = Some(Criterion::Degrees(creep, 1.5));
            return Err(RestGate::Tilt);
        }
        Ok(pose)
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
// The same resolution-aware test as the rolling *starting* rest.
// Never walk this reference forward by comparing adjacent windows.
fn same_rest(fixed: Rest, current: Rest, len: usize) -> bool {
    separation(fixed.a, current.a)
        .is_some_and(|d| d.to_radians() <= 3_f64.sqrt().atan2(norm(fixed.a)))
        && norm(sub(current.b, fixed.b))
            <= (fixed.peak_rate + current.peak_rate + 3_f64.sqrt()) / (len as f64).sqrt()
}
impl Trial {
    pub(super) fn clear_step(&mut self) {
        self.raw.clear();
        self.probe = None;
        self.before = 0;
        self.still = None;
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

    pub(super) fn reject(&mut self, issue: Issue) {
        self.raw.clear();
        self.probe = None;
        // Keep only the pre-turn rest as an anchor. No second motion
        // buffer and no reset of the watchdog or packet sequence.
        self.turn = None;
        self.ui.issue = Some(issue);
        self.still = None;
        self.ui.tilt = None;
        self.phase = Phase::Retry;
    }

    fn wait_at_end(&mut self, gate: RestGate, pose: Rest, end: usize, previous: Option<Witness>) {
        self.phase = Phase::Hold;
        self.ui.gate = gate;
        self.ui.issue = Some(Issue::Still);
        // Only two nonoverlapping, fully qualified rest windows at the
        // same support direction and sensor zero may end a stuck hold.
        // This is a conservative rejection, NEVER a path to acceptance.
        if let Some(first) = previous
            && first.gate == gate
            && same_rest(first.pose, pose, self.raw.len() - end)
        {
            if end >= first.through {
                self.reject(Issue::Bias);
            } else {
                self.still = Some(first);
            }
            return;
        }
        self.still = Some(Witness {
            pose,
            end,
            through: self.raw.len(),
            gate,
        });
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
        let mut check = Check::default();
        let Some((start, pose)) = suffix(&self.raw, &mut check) else {
            return;
        };
        self.raw.drain(..start);
        if self.phase != Phase::Retry {
            self.ui.check = check;
        }
        let pose = match pose {
            Ok(pose) => pose,
            Err(reason) => {
                if self.phase != Phase::Retry {
                    self.ui.issue = Some(Issue::Still);
                    self.ui.gate = reason;
                }
                return;
            }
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
        self.ui.tilt = Some(0.);
        self.ui.gate = RestGate::Window;
        self.still = None;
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
        self.ui.tilt = latest;
        self.ui.check = Check::default();
        self.ui.rates = None;
        self.ui.gate = RestGate::Window;
        if self.phase == Phase::Still {
            if latest.is_some_and(|d| d <= MOVE) {
                // Pure spin about gravity has no visible tilt. Tell the
                // wearer only after a full suffix showed both facts.
                if let Some((i, Ok(_))) = suffix(&self.raw, &mut self.ui.check)
                    && self.raw[i..].chunks_exact(n).all(|b| away(b, base))
                {
                    self.ui.gate = RestGate::Rotation;
                }
                // Keep one rolling rest, not all the time spent waiting.
                // Freeze the pre-motion boundary on the first gyro evidence.
                if !away(batch, base)
                    && let Some((i, Ok(pose))) = suffix(&self.raw,&mut self.ui.check)
                    && self.matches_start(pose.a)
                    // Freeze the first actual rest, not the most recent
                    // almost-flat part of a gradual acceleration. A short
                    // ring may discard *only* direction- and rate-neutral
                    // windows relative to the original ready reference.
                    && same_rest(base,pose,self.raw.len()-i)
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
        let Some((end, post)) = suffix(&self.raw, &mut self.ui.check) else {
            return Ok(None);
        };
        if end <= self.before * n {
            return Ok(None);
        }
        let post = match post {
            Ok(rest) => rest,
            Err(gate) => {
                self.still = None;
                self.probe = None;
                if self.phase == Phase::Hold {
                    self.ui.gate = gate;
                    self.ui.issue = Some(Issue::Still);
                }
                return Ok(None);
            }
        };
        let pre = base;
        // A failure witness is valid only on the next equivalent check.
        // Paused arcs instead keep their own frozen movement boundary.
        let prior_wait = self.still.take();
        self.still = prior_wait.filter(|w| w.gate == RestGate::Pause);
        // 'away' is a sensitive START trigger in raw counts. It cannot
        // distinguish a small quantization pulse from sustained rotation.
        // Never discard readings or use that trigger as an end-of-turn veto.
        let mut tail = self.raw[end..].chunks_exact(n);
        let away_end = tail.clone().any(|b| away(b, pre));
        let every = away_end && tail.all(|b| away(b, pre));
        if every && norm(sub(post.b, pre.b)) > pre.peak_rate + post.peak_rate + 3_f64.sqrt() {
            // A repeated directional offset even with a quiet gravity
            // vector could be a turn about gravity. Do not zero it out.
            self.probe = None;
            self.ui.check.metric = Some(Criterion::Counts(
                norm(sub(post.b, pre.b)),
                pre.peak_rate + post.peak_rate + 3_f64.sqrt(),
            ));
            self.wait_at_end(RestGate::Rotation, post, end, prior_wait);
            return Ok(None);
        }
        let current_end = end;
        let size = self.raw.len() - end;
        let current_post = post;
        let previous = self.probe.filter(|s| {
            if !away_end && norm(sub(pre.b, post.b)) <= 3_f64.sqrt() / (size as f64).sqrt() {
                // A genuinely quiet plateau after braking supersedes a
                // tentative moving one. Its preceding data are integrated.
                return false;
            }
            s.pose.compatible(post)
                && separation(s.pose.a, post.a).is_some_and(|d| d <= MOVE / 2.)
                && self.raw.len() - s.end <= 3 * size
        });
        let (end, post) = if let Some(first) = previous {
            let extended: Vec<_> = self.raw[first.end..]
                .iter()
                .map(|x| (x.acc, x.gyro))
                .collect();
            if let Some(merged) = Rest::from_counts(&extended).filter(|x| {
                !x.creep && spread(&self.raw[first.end..], n).is_some_and(|s| s <= MOVE / 2.)
            }) {
                (first.end, merged)
            } else {
                self.probe = None;
                (end, post)
            }
        } else {
            self.probe = None;
            (end, post)
        };
        // A qualified partial rest is the endpoint of movement *so far*.
        // Rechecking it against a longer and longer span of stationary
        // noise tightened the 1% test each time a fresh packet arrived.
        // Freeze the cut and pose while this same quiet rest persists.
        // New evidence restores the entire raw path, including the pause.
        let prior = self.still.filter(|s| {
            s.gate == RestGate::Pause
                && s.pose.compatible(post)
                && same_rest(s.pose, post, self.raw.len() - end)
        });
        let end = prior.map_or(end, |s| s.end);
        let Some(deg) = separation(pre.a, prior.map_or(post, |s| s.pose).a) else {
            self.reject(Issue::Unsteady);
            return Ok(None);
        };
        self.ui.angle = Some(deg);
        if prior.is_some() {
            // The already qualified rest can never turn into a pass merely
            // by waiting. A real resumption must be evaluated in full.
            for row in &mut self.raw[current_end..] {
                row.paused = true;
            }
            self.ui.issue = Some(Issue::Short);
            self.ui.gate = RestGate::Pause;
            self.phase = Phase::Hold;
            return Ok(None);
        }
        // A genuine return home is a new starting rest, never a
        // continuation through a reversal. The watchdog is unchanged.
        if deg <= MOVE {
            self.probe = None;
            self.turn = None;
            self.still = None;
            self.ui.tilt = None;
            self.phase = Phase::Prepare;
            self.align(n);
            return Ok(None);
        }
        let Some(mut candidate) = self.reference(n, pre, post, end) else {
            self.reject(Issue::NoMotion);
            return Ok(None);
        };
        let predicted_gain = deg.to_radians() / candidate.support;
        let rate = norm(sub(post.b, pre.b));
        let mut timed = false;
        let peak = post.peak_rate * predicted_gain;
        let shift = rate * predicted_gain;
        if peak > 0.05 || shift > 0.04 {
            self.ui.check = Check::window(&self.raw[end..], n);
            if peak > 0.05 {
                self.ui.rates = rate::observe(&self.raw[end..], pre, post, predicted_gain);
            }
            self.ui.check.metric = Some(if peak > 0.05 {
                Criterion::Rate(peak, 0.05)
            } else {
                Criterion::Rate(shift, 0.04)
            });
            self.probe = None;
            if every && peak > 0.05 {
                self.still = None;
                self.ui.gate = RestGate::Rotation;
                self.phase = Phase::Hold;
                self.ui.issue = Some(Issue::Still);
                return Ok(None);
            }
            if peak <= 0.05 {
                self.wait_at_end(RestGate::Zero, post, end, prior_wait);
                return Ok(None);
            }
            let Some(recovered) = self.impulse(n, pre, current_post, current_end, prior_wait)
            else {
                return Ok(None);
            };
            candidate = recovered;
            timed = true;
        }
        let rate::Motion {
            end,
            post,
            deg,
            support,
        } = candidate;
        let rate = norm(sub(post.b, pre.b));
        // A very slow braking tail can stay under the single-sample
        // threshold yet bias a long integral. Test the shift that using
        // the end rest would introduce into the mean-zero integral.
        // Set aside 1/5 of the existing 5% rate-consistency budget.
        // Wait for a real rest instead of accepting or restarting.
        let duration = self.raw[self.before * n..end]
            .iter()
            .map(|p| p.dt())
            .sum::<f64>();
        let drifting = 0.5 * rate * duration > 0.01 * support;
        let mut rescue_end = None;
        self.ui.check = Check::window(&self.raw[end..], n);
        self.ui.check.metric = Some(Criterion::Percent(50. * rate * duration / support, 1.));
        if (away_end && !timed) || self.probe.is_some() || drifting {
            // Freeze the first eligible cutoff. Confirm small or ambiguous
            // rates over disjoint gravity-stable windows, never by dropping
            // outliers or letting later rest inflate the movement integral.
            let gate = if drifting {
                RestGate::Drift
            } else {
                RestGate::Window
            };
            let first = *self.probe.get_or_insert(Witness {
                pose: post,
                end,
                through: self.raw.len(),
                gate,
            });
            let count = self.raw.len() - first.end;
            if count < 2 * size || current_end < first.through || drifting {
                self.phase = Phase::Hold;
                self.ui.gate = gate;
                self.ui.issue = Some(Issue::Still);
                if drifting
                    && current_end >= first.through
                    && same_rest(first.pose, current_post, size)
                    && first.gate == RestGate::Drift
                {
                    // Default remains the original endpoint and drift check.
                    // Consider a shorter *trailing* interval only at a
                    // confirmed R7d, never during a provisional hold.
                    let start = self.before * n;
                    let original = Check {
                        ms: (duration * 1000.).round() as u32,
                        pairs: (end - start) as u32,
                        metric: self.ui.check.metric,
                    };
                    let mut reduced = Check::default();
                    let candidate = if self.partial.is_some() || count < 2 * size {
                        Err(TailResult::NoPlateau)
                    } else {
                        tail::qualify(&self.raw[start..end], n, pre, post, deg, &mut reduced)
                    };
                    self.fallback = Some(TailAudit {
                        rates: None,
                        step: (self.index + 1) as u8,
                        original,
                        reduced,
                        outcome: candidate.err().unwrap_or(TailResult::Geometry),
                    });
                    match candidate {
                        Ok(cut) => rescue_end = Some(start + cut),
                        Err(_) => self.reject(Issue::Bias),
                    }
                }
                if rescue_end.is_none() {
                    return Ok(None);
                }
            }
        }
        let end = rescue_end.unwrap_or(end);
        self.still = None;
        self.probe = None;
        let turn = match self.evaluate(pre, post, end) {
            Ok(t) => t,
            Err(Issue::Short) if rescue_end.is_none() && !timed => {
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
                    self.still = Some(Witness {
                        pose: post,
                        end,
                        through: self.raw.len(),
                        gate: RestGate::Pause,
                    });
                    self.ui.gate = RestGate::Pause;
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
        if timed && let Some(audit) = self.fallback.as_mut() {
            audit.reduced.metric = Some(Criterion::Rate(post.verified_rate * gain, 0.05));
        }
        if !gain.is_finite() || pre.peak_rate * gain > 0.05 {
            self.ui.check = Check::window(&self.raw[..self.before * n], n);
            self.ui.check.metric = Some(Criterion::Rate(pre.peak_rate * gain, 0.05));
            self.reject(Issue::Bias);
            return Ok(None);
        }
        // Turn::natural also checks both fitted peak rates and relative
        // zero. Never accept a mismatch if its internal contract changes.
        if post.verified_rate * gain > 0.05 || rate * gain > 0.04 {
            if post.verified_rate * gain > 0.05 {
                self.ui.gate = RestGate::Noise;
                self.ui.check.metric = Some(Criterion::Rate(post.verified_rate * gain, 0.05));
            } else {
                self.ui.gate = RestGate::Zero;
                self.ui.check.metric = Some(Criterion::Rate(rate * gain, 0.04));
            }
            self.reject(Issue::Bias);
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
