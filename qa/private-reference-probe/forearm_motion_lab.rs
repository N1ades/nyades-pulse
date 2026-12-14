use crate::{elbow::temporal::{Frame, Tracker},vr_source::Pose,watch::arm_api::Pair};
use std::time::{Duration,Instant};
type V=[f64;3];
fn inputs(i:u64, at:Instant, dx:i32, z:i32, a:i32)->(Pose,V) {
    let (direction,mut g,distance)=match i/7 {
        0=>([0.6,0.8,0.],[0.8,0.6,0.],0.638),
        1=>([-0.6,0.8,0.],[0.8,-0.6,0.],0.638),
        2=>([0.,-0.8,-0.6],[-0.8,0.,0.6],0.638),
        3=>([0.6,-0.8,0.],[-0.8,0.,-0.6],0.638),
        4=>([0.2,0.,-0.979795897],[0.,1.,0.],0.638),
        5=>([-0.2,0.,-0.979795897],[0.,0.,1.],0.638),
        _=>([0.,0.,-1.],[0.63,0.776595,0.],0.45),
    };
    let mut hand=std::array::from_fn(|j|[0.18,1.39,0.07][j]+direction[j]*distance);
    if i>=42{
        hand[0]+=f64::from(dx)*0.016;hand[2]=-0.10-f64::from(z)*0.016;
        let x=0.63+0.07*f64::from(a);g=[x,(1.-x*x).sqrt(),0.];
    }
    hand[0]=-hand[0]; // Same mirrored motion on the left controller.
    (Pose{at,head:[0.,1.62,0.],hand,right:[1.,0.,0.],up:[0.,1.,0.],forward:[0.,0.,-1.],epoch:1},g)
}
fn frames(start:Instant,dx:i32,z:i32,a:i32)->Option<(Vec<Frame>,Frame)> {
    let mut t=Tracker::default();
    let mut final_pose=inputs(0,start,dx,z,a).0;
    for i in 0..49{
        let d=i*203/2;let at=start+Duration::from_millis(d);
        let (p,g)=inputs(i,at,dx,z,a);
        let ts=1000+d;
        let rows:Vec<_>=(0..10u16).map(|k|Pair{
            session:7,stream:8,sequence:i*10+u64::from(k)+1, received:at,tick:ts*1000,
            utc_ms:ts,gyro_tick:ts*901,gyro_utc_ms:ts,batch_index:k,batch_count:10,
            acc:g.map(|v|(v*1024.).round() as i16),gyro:[13+if i%7==0{80}else{0},-5,9],
        }).collect();
        if t.ingest(at,p,true,(7,8),&rows)!=crate::elbow::Ingest::Good{return None;}
        t.advance(at,p,true,None);
        final_pose=p;
    }
    let frames=(0..8u64).map(|k|{
        let mut p=Pose{at:final_pose.at+Duration::from_millis(12*k),..final_pose};
        p.hand[0]-=0.0025*k as f64;p.hand[1]-=0.0012*k as f64;
        t.advance(p.at,p,true,None)
    }).collect();
    let at=final_pose.at+Duration::from_millis(201);
    Some((frames,t.advance(at,Pose{at,..final_pose},true,None)))
}

pub(crate) fn same_optical_fixture()->Option<(Vec<Frame>,Vec<Frame>,Frame)> {
    let t=Instant::now();
    for x in -7..=7 {
        for z in 0..31 {
            let (mut aa,stale)=frames(t,x,z,-1)?;
            let (mut bb,_)=frames(t,x,z,1)?;
            let mut a=crate::forearm_tracking::Approximation::default();
            let mut b=crate::forearm_tracking::Approximation::default();
            let strict_empty=aa.first().is_some_and(|f| f.diagnostic.pose.is_some_and(|p|
                crate::forearm_tracking::from_live(f,p.at).is_none()));
            let deltas:Option<Vec<_>>=aa.iter().zip(bb.iter()).map(|(f,g)|{
                let p=f.diagnostic.pose?;
                let q=g.diagnostic.pose?;
                if p.hand!=q.hand || p.head!=q.head || p.at!=q.at {return None;}
                let f=a.observe(f,p.at)?.midpoint.point;
                let g=b.observe(g,p.at)?.midpoint.point;
                Some((f[0]-g[0]).hypot(f[1]-g[1]).hypot(f[2]-g[2]))
            }).collect();
            if strict_empty && deltas.is_some_and(|d| d.iter().any(|&v|v>0.004)) {
                return Some((std::mem::take(&mut aa),std::mem::take(&mut bb),stale));
            }
        }
    }
    None
}
