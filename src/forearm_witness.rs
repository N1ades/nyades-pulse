//! Scope, authenticate and independently re-fit a Forearm bootstrap result.
//! A witness is not consent. The activation call below must be invoked by the
//! explicit Start path using the current independently observed context.
use crate::forearm_space::{Context,Dwell,Mapping,Pose};
pub(crate) const BODY:usize=944;
const MAGIC:&[u8;8]=b"NYFMW1\0\0";


#[derive(Clone,Copy,PartialEq,Eq)]
pub(crate) struct Session {
    pub(crate) context:Context,
    pub(crate) server_creation:u64,
    pub(crate) origin:u64,
    pub(crate) serial:[u8;22],
}
pub(crate) const LEFT:[u8;22]=*b"NYADES-PULSE-FOREARM-L";
pub(crate) const RIGHT:[u8;22]=*b"NYADES-PULSE-FOREARM-R";
pub(crate) struct Witness {
    pub(crate) session:Session,
    pub(crate) run:[u8;16],
    pub(crate) completed_qpc:u64,
    pub(crate) windows:[Dwell;4],
}
fn put(b:&mut [u8],i:usize,n:u64){b[i..i+8].copy_from_slice(&n.to_le_bytes());}
fn get(b:&[u8],i:usize)->Option<u64>{Some(u64::from_le_bytes(b.get(i..i+8)?.try_into().ok()?))}
fn write_pose(b:&mut [u8],offset:usize,p:Pose){
    for (j,v) in p.point.into_iter().chain(p.basis.into_iter().flatten()).enumerate(){put(b,offset+j*8,v.to_bits());}
}
fn read_pose(b:&[u8],offset:usize)->Option<Pose>{
    let mut x=[0.;12];
    for (j,v) in x.iter_mut().enumerate(){*v=f64::from_bits(get(b,offset+j*8)?);}
    Some(Pose{point:x[..3].try_into().ok()?,basis:[x[3..6].try_into().ok()?,x[6..9].try_into().ok()?,x[9..].try_into().ok()?]})
}
fn valid(s:Session)->bool{
    s.server_creation!=0 && s.origin!=0 && match s.context.side {1=>s.serial==LEFT,2=>s.serial==RIGHT,_=>false}
}
impl Witness{
    pub(crate) fn seal(&self,sign:impl FnOnce(&[u8;BODY])->Option<[u8;64]>)->Option<Vec<u8>>{
        if !valid(self.session) || self.run==[0;16] || self.completed_qpc==0 ||
            self.windows.iter().any(|w| w.context!=self.session.context) ||
            Mapping::fit(&self.windows[0],&self.windows[1..]).is_none(){return None;}
        let mut b=[0;BODY];b[..8].copy_from_slice(MAGIC);
        b[8..24].copy_from_slice(&self.run);
        b[24..46].copy_from_slice(&self.session.serial);
        b[46]=self.session.context.side;
        put(&mut b,48,self.completed_qpc);put(&mut b,56,self.session.server_creation);
        put(&mut b,64,self.session.origin);put(&mut b,72,self.session.context.universe);
        b[80..112].copy_from_slice(&self.session.context.basis_digest);
        // Package/issuer authority pins the exact intended active Forearm addon.
        // Its restart identity is verified separately before actual Start.
        b[112..144].copy_from_slice(&self.session.context.driver_digest);
        // 4 rows: ordinal plus two full poses, 200 bytes each.
        let mut out=Vec::from(b);
        for(i,row) in self.windows.iter().enumerate(){
            let o=144+i*200;
            put(&mut out,o,row.sequence);
            write_pose(&mut out,o+8,row.writer);write_pose(&mut out,o+104,row.standing);
        }
        let sig=sign(out.get(..BODY)?.try_into().ok()?)?;
        out.extend(sig);Some(out)
    }
}
/// One accepted witness per target session, explicit user activation.
/// Verification uses the pinned bootstrap public key, not the file's key.
#[derive(Default)]
pub(crate) struct Activation{
    last:Option<([u8;16],u64)>,
    current:Option<Mapping>,
}
impl Activation{
    pub(crate) fn activate(&mut self,bytes:&[u8],expected:Session,now:u64,verify:impl FnOnce(&[u8;BODY], &[u8;64])->bool)->bool{
        self.current=None;
        let result=(||->Option<([u8;16],u64,Mapping)>{
            if bytes.len()!=BODY+64 || bytes.get(..8)?!=MAGIC || !valid(expected){return None;}
            let body:&[u8;BODY]=bytes.get(..BODY)?.try_into().ok()?;
            if !verify(body,bytes.get(BODY..)?.try_into().ok()?) || body[47]!=0{return None;}
            let run:[u8;16]=body[8..24].try_into().ok()?;
            let at=get(body,48)?;
            if run==[0;16] || self.last.is_some_and(|(old,t)|old==run || at<=t) || at==0 ||
                now.checked_sub(at)?>=900_000_000_000 ||
                body[24..46]!=expected.serial || body[46]!=expected.context.side ||
                get(body,56)?!=expected.server_creation || get(body,64)?!=expected.origin ||
                get(body,72)?!=expected.context.universe || body[80..112]!=expected.context.basis_digest ||
                body[112..144]!=expected.context.driver_digest{return None;}
            let mut dwells=Vec::new();
            for i in 0..4 {
                let o=144+i*200;let sequence=get(body,o)?;
                if sequence!=i as u64+1{return None;}
                dwells.push(Dwell{context:expected.context,sequence,writer:read_pose(body,o+8)?,standing:read_pose(body,o+104)?});
            }
            let (anchor,holdout)=dwells.split_first()?;
            Some((run,at,Mapping::fit(anchor,holdout)?))
        })();
        if let Some((run,at,map))=result{
            self.last=Some((run,at));self.current=Some(map);true
        }else{false}
    }
    pub(crate) fn take(&mut self)->Option<Mapping>{self.current.take()}
    pub(crate) fn stop(&mut self){self.current=None;}
}
#[cfg(test)]
mod tests{
    use super::*;
    fn sign(b:&[u8;BODY])->Option<[u8;64]>{
        let mut h=[0;64];for(i,x) in b.iter().enumerate(){h[i%64]^=x.rotate_left((i%8) as u32);}
        Some(h) // Test attestor only, never linked as live authority.
    }
    fn verify(b:&[u8;BODY],s:&[u8;64])->bool{sign(b)==Some(*s)}
    #[test] fn authenticated_complete_wrong_origin_serial_replay_and_stop(){
        let c=Context{universe:5,basis_digest:[1;32],side:1,driver_digest:[2;32]};
        let session=Session{context:c,server_creation:300,origin:77,serial:LEFT};
        let basis=[[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]];
        let rows=std::array::from_fn(|i| {
            let f=i as f64;
            Dwell{context:c,sequence:i as u64+1,writer:Pose{point:[f*0.2+0.3,1.,-0.1],basis},
                standing:Pose{point:[f*0.2,1.3,0.],basis}}
        });
        let Some(w)=(Witness{session,run:[7;16],completed_qpc:100,windows:rows}).seal(sign)else{unreachable!()};
        let mut a=Activation::default();
        for wrong in [Session{origin:78,..session},Session{server_creation:301,..session},Session{serial:RIGHT,..session}]{
            assert!(!a.activate(&w,wrong,101,verify));assert!(a.take().is_none());
        }
        let mut changed=w.clone();changed[201]^=1;
        assert!(!a.activate(&changed,session,101,verify));
        assert!(a.activate(&w,session,101,verify));
        a.stop();assert!(a.take().is_none());
        assert!(!a.activate(&w,session,102,verify));
        assert!(!Activation::default().activate(&w,session,900_000_000_100,verify));
    }
}
