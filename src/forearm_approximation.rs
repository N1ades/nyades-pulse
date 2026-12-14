//! Approximate, continuous midpoint for the opt-in Forearm beta.
use super::{fresh, geometry, visual_basis, Midpoint, V};
use crate::elbow::temporal::{Frame, SceneStatus, ViewState};
use std::time::{Duration, Instant};

/// This is the size of the model's feasible envelope, NOT estimated error.
pub(crate) struct ApproximateMidpoint {
    pub(crate) midpoint: Midpoint,
    pub(crate) elbow_support_diameter_m: f64,
}

#[derive(Default)]
pub(crate) struct Approximation {
    previous: Option<(u64, bool, Instant, V, V)>,
}

pub(crate) fn cue_fresh(frame:&Frame, now:Instant)->bool {
    let d=&frame.diagnostic;
    d.pose.is_some_and(|p| p.epoch==d.epoch && fresh(now,p.at,50)) &&
    d.d3_at.is_some_and(|at| fresh(now,at,180)) &&
    frame.oldest().is_some_and(|at| fresh(now,at,180)) &&
    matches!(frame.status,SceneStatus::Range | SceneStatus::Identified) &&
    matches!(d.views[2].state,ViewState::Ambiguous | ViewState::Constrained)
}
impl Approximation {
    pub(crate) fn observe(&mut self, frame: &Frame, now: Instant) -> Option<ApproximateMidpoint> {
        let d = &frame.diagnostic;
        let v = d.views[2];
        let context = (d.epoch, d.side);
        let sample = d.pose.filter(|p| p.epoch == context.0 && fresh(now,p.at,50));
        let next = (|| {
            let pose = sample?;
            let d3 = d.d3_at.filter(|at| fresh(now,*at,180))?;
            let oldest = frame.oldest()?.min(d3).min(pose.at);
            if !fresh(now,oldest,180) || !matches!(frame.status,SceneStatus::Range | SceneStatus::Identified) {
                return None;
            }
            if !matches!(v.state, ViewState::Ambiguous | ViewState::Constrained) {
                return None;
            }
            let support=v.spread_m.filter(|s| s.is_finite() && (0. ..=0.70).contains(s))?;
            let optical=frame.optical()?;
            let band=frame.hybrid?.hypotheses?;
            if optical.hand!=pose.hand { return None; }
            let prior=optical.estimate;
            let previous = self.previous.filter(|(ep,side,at,_,_)|
                (*ep,*side)==context &&
                pose.at.checked_duration_since(*at).is_some_and(|dt| dt<Duration::from_millis(150)));
            let target = previous.map_or(prior, |(_,_,_,elbow,_)|
                std::array::from_fn(|i| 0.80*elbow[i]+0.20*prior[i]));
            let elbow = band.closest_proxy(target)?;
            // This study is only a local correction of the optical heuristic,
            // not a license to pick a remote branch or clamp off the valid arc.
            let distance = |a:V,b:V| (a[0]-b[0]).hypot(a[1]-b[1]).hypot(a[2]-b[2]);
            if distance(elbow,prior)>0.12 {return None;}
            let midpoint=geometry(elbow,optical.hand,oldest,context.0)?;
            visual_basis(midpoint.axis,pose.up)?;
            if previous.is_some_and(|(_,_,at,_,p)| {
                let dt=pose.at.saturating_duration_since(at).as_secs_f64();
                distance(p,midpoint.point) > if dt==0. {1e-9} else {(0.004+2.0*dt).min(0.055)}
            }) {return None;}
            Some((ApproximateMidpoint{midpoint,elbow_support_diameter_m:support},elbow,pose.at))
        })();
        if let Some((result,elbow,at))=next {
            self.previous=Some((context.0,context.1,at,elbow,result.midpoint.point));
            Some(result)
        } else {
            // Never publish the remembered value. Retain its transition guard
            // only within a still-fresh same-context observation.
            if sample.is_none() || d.d3_at.is_none_or(|at| !fresh(now,at,180)) ||
                self.previous.is_some_and(|(ep,side,_,_,_)|(ep,side)!=context) ||
                matches!(frame.status, SceneStatus::Stale | SceneStatus::Unavailable) {
                self.previous=None;
            }
            None
        }
    }
}
