//! Native Forearm target input from the actual Pulse foreground estimator.
//! This does not authorize an OpenVR writer mapping or pose publication.
use crate::elbow::temporal::{Frame,SceneStatus};
use std::time::{Duration,Instant};
type V=[f64;3];
#[derive(Clone,Copy)]
pub(crate) struct Midpoint {
    pub(crate) point:V,
    pub(crate) axis:V,
    pub(crate) oldest_input:Instant,
    pub(crate) epoch:u64,
}
fn fresh(now:Instant,t:Instant,max:u64)->bool{
    now.checked_duration_since(t).is_some_and(|age|age<Duration::from_millis(max))
}
fn geometry(e:V,w:V,oldest_input:Instant,epoch:u64)->Option<Midpoint>{
    if epoch==0 || e.into_iter().chain(w).any(|x|!x.is_finite() || x.abs()>25.){return None;}
    let v:V=std::array::from_fn(|i|w[i]-e[i]);
    let len=v[0].hypot(v[1]).hypot(v[2]);
    if !(0.12..=0.48).contains(&len){return None;}
    Some(Midpoint{point:std::array::from_fn(|i|0.5*(e[i]+w[i])),
        axis:v.map(|x|x/len),oldest_input,epoch})
}
pub(crate) fn from_live(frame:&Frame,now:Instant)->Option<Midpoint>{
    let d=&frame.diagnostic;
    let pose=d.pose?;
    let d3=d.d3_at?;
    let model=frame.hybrid?;
    let oldest=frame.oldest()?.min(d3).min(pose.at);
    if frame.status!=SceneStatus::Identified ||
       !fresh(now,pose.at,50) || !fresh(now,d3,180) || !fresh(now,oldest,180) || d.epoch!=pose.epoch {
        return None;
    }
    // Always a PROXY: model.hand is the same-side controller-origin endpoint.
    // Never mark it anatomical, independent or a verified driver-space pose.
    geometry(d.views[2].point?,model.hand,oldest,d.epoch)
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test] fn exact_midpoint_and_endpoint_guard(){
        let t=Instant::now();
        let a=geometry([0.,1.2,-0.2],[0.2,1.2,-0.4],t,7);
        let b=geometry([0.1,1.2,-0.1],[0.2,1.2,-0.4],t,7);
        assert!(a.zip(b).is_some_and(|(x,y)| (x.point[0]-0.10).abs()<1e-8 &&
            (y.point[0]-0.15).abs()<1e-8 && x.oldest_input==t && y.epoch==7));
        assert!(geometry([0.;3],[0.;3],t,7).is_none());
    }
}
