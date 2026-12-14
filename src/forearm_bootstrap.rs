//! Private registration witness; never grants a production pose permit.
use crate::forearm_space::{Context,Dwell,Mapping,Pose};
use crate::optical_acceptance::Pose6;
const SLOT:u64=2_800_000_000;
const PAD:u64=500_000_000;
fn diff(a:[f64;3],b:[f64;3])->f64{
    (a[0]-b[0]).hypot(a[1]-b[1]).hypot(a[2]-b[2])
}
fn stable(a:Pose6,b:Pose6)->bool{
    diff(a.position_m,b.position_m)<=0.005 &&
      a.rotation_xyzw.into_iter().zip(b.rotation_xyzw).map(|(x,y)|x*y).sum::<f64>().abs()>=0.99996
}
fn rigid(p:Pose6)->Pose{
    let [x,y,z,w]=p.rotation_xyzw;
    Pose{point:p.position_m,basis:[
      [1.-2.*(y*y+z*z),2.*(x*y+z*w),2.*(x*z-y*w)],
      [2.*(x*y-z*w),1.-2.*(x*x+z*z),2.*(y*z+x*w)],
      [2.*(x*z+y*w),2.*(y*z-x*w),1.-2.*(x*x+y*y)]]}
}
pub(crate) fn windows(checks:&[(u64,Option<Pose6>,Pose6)],c:Context,withdrawn:bool)->Result<[Dwell;4],&'static str>{
    if !withdrawn{return Err("ProbeWithdrawalUnproven");}
    if checks.windows(2).any(|p|p[1].0<=p[0].0 || p[1].0-p[0].0>=50_000_000){return Err("ProbeObservationGap");}
    let mut fitted=Vec::new();
    for i in 0..4 {
        let start=i*SLOT+PAD;
        let end=(i+1)*SLOT-PAD;
        let mut slot=checks.iter().filter(|x|x.0>=start && x.0<end);
        let Some((at,Some(echo),writer))=slot.next() else{return Err("MissingSameSerialEchoWindow");};
        let (mut last,mut count)=(*at,1usize);
        for (t,e,w) in slot {
            let Some(e)=e else{return Err("SameSerialEchoLost");};
            if !stable(*echo,*e) || !stable(*writer,*w){return Err("PhysicalProbeWindowNotStill");}
            last=*t;count+=1;
        }
        if count<12 || last-at<1_000_000_000{return Err("PhysicalProbeWindowTooShort");}
        fitted.push(Dwell{context:c,sequence:i+1,writer:rigid(*writer),standing:rigid(*echo)});
    }
    let Some((anchor,holdout))=fitted.split_first() else{return Err("NoPhysicalDwellEvidence");};
    if Mapping::fit(anchor,holdout).is_some() {fitted.try_into().map_err(|_|"NoPhysicalDwellEvidence")}
    else {Err("SameSerialHeldOutGeometryMismatch")}
}
pub(crate) fn evaluate(checks:&[(u64,Option<Pose6>,Pose6)],c:Context,withdrawn:bool)->&'static str{
    windows(checks,c,withdrawn).map(|_|"SameSerialWriterGeometryWitnessOnly").unwrap_or_else(|e|e)
}
#[cfg(test)]
mod tests{
    use super::*;
    fn p(x:f64,y:f64,z:f64)->Pose6{Pose6{position_m:[x,y,z],rotation_xyzw:[0.,0.,0.,1.]}}
    #[test] fn distinct_held_out_and_duplicate_echo(){
        let c=Context{universe:9,basis_digest:[1;32],side:1,driver_digest:[2;32]};
        let v:Vec<_>=(0..4).flat_map(|j|(0..112).map(move |k|{
            let f=j as f64;
            (j*SLOT+k*25_000_000,Some(p(0.1*f,1.,-0.2)),p(0.1*f+0.2,0.7,-0.1))
        })).collect();
        assert_eq!(evaluate(&v,c,true),"SameSerialWriterGeometryWitnessOnly");
        let mut duplicate=v.clone();
        for row in &mut duplicate{row.1=Some(p(0.,1.,-0.2));}
        assert_eq!(evaluate(&duplicate,c,true),"SameSerialHeldOutGeometryMismatch");
        assert_eq!(evaluate(&v,c,false),"ProbeWithdrawalUnproven");
    }
}
