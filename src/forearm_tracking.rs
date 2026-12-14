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
/// Encode a stable visual frame, not anatomical roll. Up parallel to the
/// forearm has no defined frame, so the caller must withdraw rather than flip.
pub(crate) fn visual_basis(axis:V,up_hint:V)->Option<[V;3]> {
    fn unit(x:V)->Option<V>{
        let d=x[0].hypot(x[1]).hypot(x[2]);
        (d.is_finite() && d>0.15).then(||x.map(|v|v/d))
    }
    fn cross(a:V,b:V)->V{
        [a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]
    }
    let z=unit(axis)?;
    let hint=unit(up_hint)?;
    let x=unit(cross(hint,z))?;
    let y=unit(cross(z,x))?;
    Some([x,y,z])
}
pub(crate) fn from_live(frame:&Frame,now:Instant)->Option<Midpoint>{
    let d=&frame.diagnostic;
    let pose=d.pose?;
    let d3=d.d3_at?;
    let model=frame.hybrid?;
    let oldest=frame.oldest()?.min(d3).min(pose.at);
    // Permit a bounded proxy estimate as well as an identified one. The
    // temporal fit reports no point when separated hypotheses remain possible.
    let supported=frame.status==SceneStatus::Identified ||
        (frame.status==SceneStatus::Range &&
         matches!(d.views[2].state,crate::elbow::temporal::ViewState::Constrained) &&
         d.views[2].spread_m.is_some_and(|s|s.is_finite() && (0. ..=0.15).contains(&s)));
    if !supported ||
       !fresh(now,pose.at,50) || !fresh(now,d3,180) || !fresh(now,oldest,180) || d.epoch!=pose.epoch {
        return None;
    }
    // Always a PROXY: model.hand is the same-side controller-origin endpoint.
    // Never mark it anatomical, independent or a verified driver-space pose.
    let mid=geometry(d.views[2].point?,model.hand,oldest,d.epoch)?;
    visual_basis(mid.axis, pose.up)?;
    Some(mid)
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test] fn actual_estimator_adapter_refuses_loss_and_tracks_changed_solution(){
        use crate::{elbow::{Preview,temporal::{Diagnostic,View, ViewState}},vr_source::Pose};
        let now=Instant::now();
        let pose=Pose{at:now,head:[0.,1.6,0.],hand:[0.2,1.2,-0.4],
           right:[1.,0.,0.],up:[0.,1.,0.],forward:[0.,0.,-1.],epoch:4};
        let view=View{state:ViewState::Constrained,point:Some([0.,1.2,-0.2]),shoulder:None,
            choices:Default::default(),n:0,spread_m:Some(0.03),oldest:Some(now)};
        let prev=Preview{shoulder:[0.,1.4,0.],hand:pose.hand,right:pose.right,
            estimate:[0.,1.2,-0.2],hypotheses:None,accepted:3,tilt:None};
        let mut f=Frame{baseline:None,torso:None,hybrid:Some(prev),status:SceneStatus::Identified,
            diagnostic:Diagnostic{side:true,epoch:4,pose:Some(pose),waist:None,d3_at:Some(now),views:[view;3]}};
        let a=from_live(&f,now);
        f.diagnostic.views[2].point=Some([0.1,1.2,-0.1]);
        let b=from_live(&f,now);
        assert!(a.zip(b).is_some_and(|(x,y)| (x.point[0]-0.10).abs()<1e-8 && (y.point[0]-0.15).abs()<1e-8));
        f.status=SceneStatus::Range;
        assert!(from_live(&f,now).is_some());
        f.diagnostic.views[2].spread_m=Some(0.25);
        assert!(from_live(&f,now).is_none());
        f.status=SceneStatus::Identified;assert!(from_live(&f,now+Duration::from_millis(50)).is_none());
        f.diagnostic.d3_at=None;assert!(from_live(&f,now).is_none());
    }
    #[test] fn exact_midpoint_and_endpoint_guard(){
        let t=Instant::now();
        let a=geometry([0.,1.2,-0.2],[0.2,1.2,-0.4],t,7);
        let b=geometry([0.1,1.2,-0.1],[0.2,1.2,-0.4],t,7);
        assert!(a.zip(b).is_some_and(|(x,y)| (x.point[0]-0.10).abs()<1e-8 &&
            (y.point[0]-0.15).abs()<1e-8 && x.oldest_input==t && y.epoch==7));
        assert!(geometry([0.;3],[0.;3],t,7).is_none());
    }
}
#[path = "forearm_approximation.rs"]
pub(crate) mod experimental;
pub(crate) use experimental::Approximation;
