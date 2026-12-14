//! A point above the instantaneous rest limit is not evidence that the
//! whole pose is rotating. Check every signed reading, including peaks.
//! No filtering, interpolation, or modification of the fit's samples.
use super::*;

const LIMIT: f64 = 0.05; // same rad/s cap as natural() and the shared fit
const BIN: f64 = 0.050; // seconds, same temporal aperture as trajectory checks
const HOLD: f64 = 0.5; // seconds, minimum independent rest span

#[derive(Default, Clone, Copy)]
struct Envelope {
    rms: f64,
    excursion: f64,
    repeated: f64,
}
impl Envelope {
    // Diagnostics are scalar summaries of the same two independent rests.
    // Count over-limit samples, not radio packets or above-limit intervals.
    fn summary(
        self,
        rows: &[Sample],
        split: usize,
        pre: Rest,
        post: Rest,
        gain: f64,
    ) -> Option<RestRates> {
        let mut max_events = 0;
        for zero in [pre.b, post.b] {
            for window in [&rows[..split], &rows[split..]] {
                let mut count = 0;
                for p in window {
                    if norm(sub(signed(p.gyro)?, zero)) * gain > LIMIT {
                        count += 1;
                    }
                }
                max_events = max_events.max(count);
            }
        }
        Some(RestRates {
            rms: self.rms * gain,
            excursion_deg: (self.excursion * BIN * gain).to_degrees(),
            max_events,
            limit_deg: (LIMIT * BIN).to_degrees(),
        })
    }

    fn rate(self) -> f64 {
        self.rms.max(self.excursion).max(self.repeated)
    }
    fn result(self, gain: f64) -> TailResult {
        if self.excursion * gain > LIMIT {
            TailResult::Excursion
        } else if self.repeated * gain > LIMIT {
            TailResult::Recurrent
        } else if self.rms * gain > LIMIT {
            TailResult::Energy
        } else {
            TailResult::Pose
        }
    }
}

// Piecewise constant rate on measured pair intervals. A maximum of the
// rectangular integral occurs when either edge is a sample boundary.
// Check both sets, so a peak on a packet edge gets no special treatment.
fn sliding(rows: &[Sample], zero: V, reverse: bool) -> Option<f64> {
    let sample = |i: usize| {
        let p = rows[if reverse { rows.len() - 1 - i } else { i }];
        let w = sub(signed(p.gyro)?, zero);
        Some((dot(w, w), p.dt()))
    };
    let mut left = 0;
    let (mut width, mut area, mut worst) = (0., 0., 0_f64);
    for right in 0..rows.len() {
        let (e, dt) = sample(right)?;
        if dt <= 0. || dt > BIN {
            return None;
        }
        width += dt;
        area += dt * e;
        while left < right {
            let (l, d) = sample(left)?;
            if width - d < BIN {
                break;
            }
            area -= l * d;
            width -= d;
            left += 1;
        }
        if width >= BIN {
            worst = worst.max(area - (width - BIN) * sample(left)?.0);
        }
    }
    (width >= BIN).then_some((worst / BIN).sqrt())
}

// At most one above-limit point per independent rest. Requiring separation
// between the two largest also catches a pulse straddling their seam.
#[derive(Default, Clone, Copy)]
struct Peak {
    top: f64,
    other: f64,
    when: f64,
}
impl Peak {
    fn add(&mut self, value: f64, when: f64) {
        if value > self.top {
            self.other = self.top;
            self.top = value;
            self.when = when;
        } else {
            self.other = self.other.max(value);
        }
    }
}
fn envelope(rows: &[Sample], split: usize, pre: Rest, post: Rest) -> Option<Envelope> {
    let mut result = Envelope::default();
    for zero in [pre.b, post.b] {
        result.rms = result
            .rms
            .max(sliding(rows, zero, false)?)
            .max(sliding(rows, zero, true)?);
        let mut peaks = [Peak::default(); 2];
        let (mut sum, mut lo, mut hi) = ([0.; 3], [0_f64; 3], [0_f64; 3]);
        let mut time = 0.;
        for (i, p) in rows.iter().enumerate() {
            let w = sub(signed(p.gyro)?, zero);
            peaks[usize::from(i >= split)].add(norm(w), time);
            time += p.dt();
            sum = add(sum, mul(w, p.dt()));
            for m in 0..3 {
                lo[m] = lo[m].min(sum[m]);
                hi[m] = hi[m].max(sum[m]);
            }
        }
        // Every interior vector integral is a difference of two prefixes.
        // Componentwise extrema give an upper bound even on a full return.
        result.excursion = result.excursion.max(norm(sub(hi, lo)) / BIN);
        result.repeated = result.repeated.max(peaks[0].other).max(peaks[1].other);
        if (peaks[1].when - peaks[0].when).abs() < HOLD {
            result.repeated = result.repeated.max(peaks[0].top.min(peaks[1].top));
        }
    }
    Some(result)
}

// Temporary H4p/H3: report the actual current suffix even if capture
// is cancelled before a second disjoint window is available.
pub(super) fn observe(rows: &[Sample], pre: Rest, post: Rest, gain: f64) -> Option<RestRates> {
    envelope(rows, rows.len(), pre, post)?.summary(rows, rows.len(), pre, post, gain)
}

#[derive(Clone, Copy)]
pub(super) struct Motion {
    pub end: usize,
    pub post: Rest,
    pub deg: f64,
    pub support: f64,
}
impl Trial {
    pub(super) fn reference(&self, n: usize, pre: Rest, post: Rest, end: usize) -> Option<Motion> {
        let deg = separation(pre.a, post.a)?;
        let support = self
            .raw
            .get(self.before * n..end)?
            .iter()
            .try_fold(0., |s, p| {
                Some(s + norm(sub(signed(p.gyro)?, pre.b)) * p.dt())
            })?;
        (support >= 1e-8).then_some(Motion {
            end,
            post,
            deg,
            support,
        })
    }
    // Returns a candidate, never an accepted turn. Independent trajectory,
    // support, endpoint-zero and shared scale checks must still all pass.
    pub(super) fn impulse(
        &mut self,
        n: usize,
        pre: Rest,
        pose: Rest,
        end: usize,
        prior: Option<Witness>,
    ) -> Option<Motion> {
        self.phase = Phase::Hold;
        self.ui.gate = RestGate::Noise;
        self.ui.issue = Some(Issue::Still);
        let rows = &self.raw[end..];
        let single = self.reference(n, pre, pose, end)?;
        let gain = single.deg.to_radians() / single.support;
        // An older merged probe may have contained a peak that is not
        // in the current physical suffix. It cannot be reused as a witness.
        if pose.peak_rate * gain <= LIMIT {
            return None;
        }
        let sparse = |rows: &[Sample], rest: Rest, k: f64| {
            envelope(rows, rows.len(), pre, rest).is_some_and(|x| {
                // Retain the transition on the movement side if its
                // integrated departure still exceeds the same_rest
                // resolution. A slow braking tail is not a spike.
                x.rate() * k <= LIMIT && x.excursion * BIN * k <= 3_f64.sqrt().atan2(norm(rest.a))
            })
        };
        let quiet = sparse(rows, pose, gain);
        let witness = Witness {
            pose,
            end,
            through: self.raw.len(),
            gate: RestGate::Noise,
        };
        let Some(first) = prior.filter(|w| {
            w.gate == RestGate::Noise
                && same_rest(w.pose, pose, rows.len())
                && self.reference(n, pre, w.pose, w.end).is_some_and(|a| {
                    sparse(
                        &self.raw[w.end..w.through],
                        w.pose,
                        a.deg.to_radians() / a.support,
                    ) == quiet
                })
        }) else {
            self.still = Some(witness);
            return None;
        };
        if end < first.through {
            self.still = Some(first);
            return None;
        }
        let mut original = Check::window(rows, n);
        original.metric = Some(Criterion::Rate(pose.peak_rate * gain, LIMIT));
        let mut reduced = Check::window(&self.raw[first.end..], n);
        let mut rates = None;
        let result = self.paired(n, first, pre, &mut reduced, &mut rates);
        self.fallback = Some(TailAudit {
            rates,
            step: (self.index + 1) as u8,
            original,
            reduced,
            outcome: result.err().unwrap_or(TailResult::Pose),
        });
        match result {
            Ok(candidate) => Some(candidate),
            Err(_) => {
                self.reject(Issue::Bias);
                None
            }
        }
    }
    fn paired(
        &self,
        n: usize,
        first: Witness,
        pre: Rest,
        check: &mut Check,
        rates: &mut Option<RestRates>,
    ) -> Result<Motion, TailResult> {
        use crate::arm::calibration::{MAX_ARC, MIN_ARC};
        let fail = TailResult::Inconsistent;
        // A rolling 7-packet suffix can shrink to 6 at the 499/500 ms
        // boundary and skip over the exact split. Take all intervening
        // samples and revalidate the full second window from the fixed seam.
        let split = first.through;
        if n != 10 || self.partial.is_some() {
            return Err(fail);
        }
        let rows = &self.raw[first.end..];
        let mid = split - first.end;
        // Both actual sample sets are disjoint, adjacent and independently
        // long enough by both clocks. No gap or intermediate row is skipped.
        for window in [&rows[..mid], &rows[mid..]] {
            if window.len() < 50 || Check::window(window, n).ms < 500 {
                return Err(fail);
            }
        }
        if spread(rows, n).ok_or(fail)? > MOVE / 2. {
            return Err(fail);
        }
        let samples: Vec<_> = rows.iter().map(|p| (p.acc, p.gyro)).collect();
        let right = Rest::from_counts(&samples[mid..]).ok_or(fail)?;
        if right.creep || !same_rest(first.pose, right, rows.len() - mid) {
            return Err(fail);
        }
        let post = Rest::from_counts(&samples)
            .filter(|r| r.compatible(pre))
            .ok_or(fail)?;
        let mut motion = self.reference(n, pre, post, first.end).ok_or(fail)?;
        if !(MIN_ARC..=MAX_ARC).contains(&motion.deg) {
            return Err(fail);
        }
        let gain = motion.deg.to_radians() / motion.support;
        let envelope = envelope(rows, mid, pre, post).ok_or(fail)?;
        let rate = envelope.rate();
        *rates = Some(envelope.summary(rows, mid, pre, post, gain).ok_or(fail)?);
        check.metric = Some(Criterion::Rate(rate * gain, LIMIT));
        if !rate.is_finite() || rate * gain > LIMIT {
            return Err(envelope.result(gain));
        }
        let shift = norm(sub(post.b, pre.b));
        let active = &self.raw[self.before * n..first.end];
        let duration = active.iter().map(|p| p.dt()).sum::<f64>();
        let drift = 50. * shift * duration / motion.support;
        if shift * gain > 0.04 || drift > 1. || active.iter().any(|r| r.paused) {
            if drift > 1. {
                check.metric = Some(Criterion::Percent(drift, 1.));
            }
            return Err(fail);
        }
        motion.post.verified_rate = rate;
        Ok(motion)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn signal(gyro: impl Fn(usize) -> i16) -> (Vec<Sample>, Rest) {
        let rows: Vec<_> = (0..100)
            .map(|i| {
                let dt = if i / 10 % 2 == 0 { 101 } else { 102 };
                Sample {
                    acc: [0, 0, 1024],
                    gyro: [gyro(i), 1, -1],
                    a_ms: dt,
                    g_ms: dt,
                    count: 10,
                    paused: false,
                }
            })
            .collect();
        let data: Vec<_> = rows.iter().map(|p| (p.acc, p.gyro)).collect();
        let rest = Rest::from_counts(&data).unwrap();
        (rows, rest)
    }
    #[test]
    fn exact_logged_peaks_are_insufficient_even_with_equal_mean_and_support() {
        // Identical peak, zero net rate and constant support. At the observed
        // amplitudes an isolated impulse is NOT half a second of rotation.
        let (one, a) = signal(|i| if i == 0 { 99 } else { -1 });
        let (swing, b) = signal(|i| if i < 50 { 99 } else { -99 });
        let (alias, c) = signal(|i| if i % 2 == 0 { 99 } else { -99 });
        assert_eq!(Check::window(&one, 10).ms, 914);
        for pose in [a, b, c] {
            assert_eq!(pose.b, [0., 1., -1.]);
            assert_eq!(pose.peak_rate, 99.);
        }
        for peak in [0.052629, 0.093114] {
            let gain = peak / 99.;
            let sparse = envelope(&one, one.len(), a, a).unwrap();
            let arc = envelope(&swing, swing.len(), b, b).unwrap();
            let oscillating = envelope(&alias, alias.len(), c, c).unwrap();
            assert!(sparse.rate() * gain < LIMIT);
            assert!(arc.excursion * gain > LIMIT);
            assert!(oscillating.rms * gain > LIMIT);
            println!(
                "input={peak} isolated={} excursion_deg={} sweep_deg={}",
                sparse.rate() * gain,
                (sparse.excursion * BIN * gain).to_degrees(),
                (arc.excursion * BIN * gain).to_degrees()
            );
        }
    }
    #[test]
    fn a_pair_straddling_a_packet_or_window_never_counts_as_two_isolated_points() {
        let (rows, pose) = signal(|i| match i {
            49 => 99,
            50 => -99,
            _ => 0,
        });
        let e = envelope(&rows, 50, pose, pose).unwrap();
        assert_eq!(e.repeated, 99.);
        assert!(e.rate() * (0.052629 / 99.) > LIMIT);
    }
    #[test]
    fn sub_sample_edges_match_independent_time_integral_even_on_mixed_batch_lengths() {
        for center in 0..100 {
            let (rows, pose) = signal(|i| {
                if i == center {
                    97
                } else if i == center + 2 {
                    -12
                } else {
                    1
                }
            });
            let actual = sliding(&rows, pose.b, false)
                .unwrap()
                .max(sliding(&rows, pose.b, true).unwrap());
            let mut pieces = Vec::new();
            for p in &rows {
                let x = norm(sub(signed(p.gyro).unwrap(), pose.b));
                pieces.extend(std::iter::repeat_n(x * x, p.a_ms as usize));
            }
            // Independent rectangular reference, 100 us cells.
            let mut sum: f64 = pieces[..500].iter().sum();
            let mut max = sum;
            for k in 500..pieces.len() {
                sum += pieces[k] - pieces[k - 500];
                max = max.max(sum)
            }
            assert!((actual - (max / 500.).sqrt()).abs() < 1e-8);
        }
    }
}
