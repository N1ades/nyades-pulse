//! Controller-anchored wrist point. Raw D3 acceleration is not position.
#![allow(dead_code)]
pub(crate) const READINESS:&str="SteamVR wrist: no validated controller offset or D3 orientation.";
type V=[f64;3];
type Q=[f64;4]; // x,y,z,w
const MS:u64=1_000_000;
pub(crate) struct Pose{pub position:V,pub rotation:Q}
pub(crate) struct Controller{pub epoch:u64,pub at:u64,pub grip:Pose}
pub(crate) struct Offset{pub version:u32,pub grip_to_wrist:V}
/// Only a physical qualification path may construct this in a live build.
pub(crate) struct RelativeWatch{
    pub epoch:u64,pub start:u64,pub end:u64,pub watch_rad_s:V,pub wrist_from_watch:Q,
}
#[derive(Debug,PartialEq,Eq)]
pub(crate) enum Source{ControllerOffset, D3RelativeOrientation}
pub(crate) struct Wrist{pub pose:Pose,pub source:Source}
fn norm(v:V)->f64{v[0].hypot(v[1]).hypot(v[2])}
fn fresh(now:u64,t:u64,age:u64)->bool{t!=0 && now.checked_sub(t).is_some_and(|d|d<age)}
fn unit(q:Q)->bool{(q.iter().map(|d|d*d).sum::<f64>()-1.).abs()<1e-5}
fn mul(a:Q,b:Q)->Q{
    [a[3]*b[0]+a[0]*b[3]+a[1]*b[2]-a[2]*b[1],
     a[3]*b[1]-a[0]*b[2]+a[1]*b[3]+a[2]*b[0],
     a[3]*b[2]+a[0]*b[1]-a[1]*b[0]+a[2]*b[3],
     a[3]*b[3]-a[0]*b[0]-a[1]*b[1]-a[2]*b[2]]
}
fn rotate(q:Q,v:V)->V{
    let t=mul(mul(q,[v[0],v[1],v[2],0.]),[-q[0],-q[1],-q[2],q[3]]);
    [t[0],t[1],t[2]]
}
pub(crate) fn wrist(c:&Controller,p:&Offset,w:Option<&RelativeWatch>,now:u64)->Option<Wrist>{
    if c.epoch==0 || p.version!=1 || !fresh(now,c.at,50*MS) || !unit(c.grip.rotation)
        || !(norm(p.grip_to_wrist)<=0.25) || !(norm(c.grip.position)<25.){return None;}
    let v=rotate(c.grip.rotation,p.grip_to_wrist);
    let position=std::array::from_fn(|i|c.grip.position[i]+v[i]);
    let (rotation,source)=if let Some(w)=w {
        if w.epoch!=c.epoch || w.start!=c.at || !fresh(now,w.end,50*MS) ||
            !unit(w.wrist_from_watch) || !(norm(w.watch_rad_s)<=12.){return None;}
        let dt=w.end.checked_sub(w.start)?;
        if dt==0 || dt>25*MS{return None;}
        let omega=rotate(w.wrist_from_watch,w.watch_rad_s);
        let speed=norm(omega);let angle=speed*dt as f64*1e-9;
        let s=if speed<=1e-9{0.}else{(angle*0.5).sin()/speed};
        (mul(c.grip.rotation,[omega[0]*s,omega[1]*s,omega[2]*s,(angle*0.5).cos()]),Source::D3RelativeOrientation)
    }else{(c.grip.rotation,Source::ControllerOffset)};
    Some(Wrist{pose:Pose{position,rotation},source})
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test] fn controller_anchors_and_watch_rotates_only_when_referenced(){
        let c=Controller{epoch:7,at:1_000*MS,grip:Pose{position:[0.,1.4,-0.4],rotation:[0.,0.,1.,0.]}};
        let p=Offset{version:1,grip_to_wrist:[0.08,0.,0.]};
        let mut w=RelativeWatch{epoch:7,start:c.at,end:c.at+20*MS,
            watch_rad_s:[0.,0.,4.],wrist_from_watch:[0.,0.,0.,1.]};
        let now=c.at+20*MS;
        let Some(base)=wrist(&c,&p,None,now) else{unreachable!()};
        let Some(a)=wrist(&c,&p,Some(&w),now) else{unreachable!()};
        assert_eq!(base.source,Source::ControllerOffset);
        assert_eq!(a.source,Source::D3RelativeOrientation);
        assert_eq!(a.pose.position,[-0.08,1.4,-0.4]);
        assert_eq!(a.pose.position,base.pose.position);
        assert!((a.pose.rotation[3]+0.04_f64.sin()).abs()<1e-9);
        w.watch_rad_s[2]=-4.;
        assert!(wrist(&c,&p,Some(&w),now).is_some_and(|r|r.pose.rotation[3]>0.));
        w.epoch+=1;assert!(wrist(&c,&p,Some(&w),now).is_none());
        assert!(wrist(&c,&p,None,c.at+50*MS).is_none());
        assert!(wrist(&c,&Offset{version:0,..p},None,now).is_none());
    }
}
