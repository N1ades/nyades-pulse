//! Private signed Forearm writer, separated from D3 upper-arm and optical probe domains.
use crate::forearm_space::{Context,Mapping,Pose};
#[path="elbow_diagnostic/windows.rs"] mod windows;
use self::windows::{Pipe,Qpc};
type Packet=[u8;320];
pub(crate) type Sign=fn(&[u8;256])->Option<[u8;64]>;
pub(crate) struct Approval {
    pub(crate) context:Context,
    pub(crate) map:Mapping,
    pub(crate) name:String,
    pub(crate) reference:[u8;32],
    pub(crate) binding:[u8;32],
    pub(crate) peer:fn(u32)->bool,
    pub(crate) sign:Sign,
}
/// Supplied only by an exact machine enrollment, not editable UI prefs.
/// No persisted authorization, credential lookup, or app autostart.
static ENROLLMENT:std::sync::OnceLock<fn()->Option<Approval>>=std::sync::OnceLock::new();
pub(crate) fn set_enrolled_source(factory:fn()->Option<Approval>)->bool { ENROLLMENT.set(factory).is_ok() }
pub(crate) fn enrolled()->bool {ENROLLMENT.get().is_some()}
static CONTEXT:std::sync::OnceLock<Option<Context>>=std::sync::OnceLock::new();
pub(crate) fn context()->Option<Context>{*CONTEXT.get_or_init(|| ENROLLMENT.get().and_then(|make|make()).map(|g|g.context))}
#[cfg(forearm_enrolled)]
mod host_enrollment {
    use super::*;
    include!(env!("NYADES_FOREARM_ENROLLMENT_RS"));
}
pub(crate) fn init(){
    #[cfg(forearm_enrolled)]
    let _=set_enrolled_source(host_enrollment::approved);
}
fn u64_at(b:&[u8],i:usize)->Option<u64>{Some(u64::from_le_bytes(b.get(i..i+8)?.try_into().ok()?))}
fn put(b:&mut [u8],i:usize,x:u64){b[i..i+8].copy_from_slice(&x.to_le_bytes());}
fn put_vec(b:&mut [u8],i:usize,v:&[f64]){for (j,f) in v.iter().enumerate(){put(b,i+8*j,f.to_bits());}}
fn q([a,b,c]:[[f64;3];3])->Option<[f64;4]>{
    let t=a[0]+b[1]+c[2];
    let (x,y,z,w)=if t>0.{
        let d=(t+1.).sqrt()*2.;
        ((b[2]-c[1])/d,(c[0]-a[2])/d,(a[1]-b[0])/d,0.25*d)
    }else if a[0]>b[1] && a[0]>c[2]{
        let d=(1.+a[0]-b[1]-c[2]).sqrt()*2.;
        (0.25*d,(a[1]+b[0])/d,(a[2]+c[0])/d,(b[2]-c[1])/d)
    }else if b[1]>c[2]{
        let d=(1.+b[1]-a[0]-c[2]).sqrt()*2.;
        ((a[1]+b[0])/d,0.25*d,(b[2]+c[1])/d,(c[0]-a[2])/d)
    }else{
        let d=(1.+c[2]-a[0]-b[1]).sqrt()*2.;
        ((a[2]+c[0])/d,(b[2]+c[1])/d,0.25*d,(a[1]-b[0])/d)
    };
    let len=f64::sqrt(x*x+y*y+z*z+w*w);
    (len.is_finite() && len>0.5).then(||[x/len,y/len,z/len,w/len])
}
#[derive(Clone,Copy)]
pub(crate) struct Frame {
    pub(crate) context:Context, pub(crate) epoch:u64, pub(crate) origin:u64,
    pub(crate) start:u64,pub(crate) end:u64,pub(crate) pose:Pose,pub(crate) head:[f64;3],
}
struct Stream { p:Pipe, grant:Approval, pid:u32, now:Qpc, nonce:[u8;32], era:u64, optical:u64, origin:u64, seq:u64, armed:u64 }
impl Stream{
    fn connect(g:Approval,f:Frame)->Option<Self>{
        if g.context!=f.context || g.map.apply(f.context,f.pose).is_none() || g.reference==[0;32] || g.binding==[0;32]{return None;}
        let p=Pipe::open_forearm(&g.name)?;
        let pid=p.server_pid()?;
        if !(g.peer)(pid){return None;}
        let h=p.read::<40>(100)?;
        if h[..8]!=[b'N',b'F',b'H',b'3',3,g.context.side,2,0] {return None;}
        let now=Qpc::get()?;
        let era=now.now()?;
        let mut s=Self{p,grant:g,pid,now,nonce:h[8..].try_into().ok()?,era,optical:f.epoch,origin:f.origin,seq:0,armed:0};
        if s.nonce==[0;32]{return None;}
        s.write(1,None)?;
        let ack=s.p.read::<64>(120)?;
        let at=u64_at(&ack,48)?;
        if ack[..8]!=[b'N',b'F',b'K',b'3',3,s.grant.context.side,2,0] || ack[8..40]!=s.nonce ||
            u64_at(&ack,40)?!=era || u64_at(&ack,56)?!=s.grant.context.universe ||
            at<era || s.now.now()?.checked_sub(at)?>=100_000_000 || !s.peer(){return None;}
        s.armed=at;
        Some(s)
    }
    fn peer(&self)->bool { self.p.server_pid()==Some(self.pid) && (self.grant.peer)(self.pid) }
    fn write(&mut self,kind:u8,f:Option<Frame>)->Option<()>{
        if !self.peer(){return None;}
        let now=self.now.now()?;
        let seq=self.seq.checked_add(1)?;
        let mut b:Packet=[0;320];
        b[..8].copy_from_slice(&[b'N',b'F',b'R',b'3',3,kind,self.grant.context.side,2]);
        b[8..40].copy_from_slice(&self.nonce);
        for (off,v) in [(40,self.era),(48,self.grant.context.universe),(56,self.optical),(64,self.origin),(104,seq),(112,now)]{put(&mut b,off,v);}
        b[72..104].copy_from_slice(&self.grant.reference);b[216..248].copy_from_slice(&self.grant.binding);
        if let Some(f)=f{
            if kind!=2 || f.epoch!=self.optical || f.origin!=self.origin ||
                f.start<self.armed || f.end.checked_sub(f.start)?>5_000_000 ||
                now.checked_sub(f.start)?>=50_000_000 || now<f.end{return None;}
            // Both the paired writer map and current context must agree;
            // sender gives the Standing proxy, receiver applies its independent
            // enrollment's same map. It is not the HMD raw transform.
            self.grant.map.apply(f.context,f.pose)?;
            put(&mut b,120,f.start);put(&mut b,128,f.end);
            put_vec(&mut b,136,&f.pose.point);put_vec(&mut b,160,&q(f.pose.basis)?);put_vec(&mut b,192,&f.head);
        }else if kind==2{return None;}
        let sig=(self.grant.sign)(b[..256].try_into().ok()?)?;
        b[256..].copy_from_slice(&sig);
        if !self.peer() || self.now.now()?.checked_sub(now)?>=50_000_000 || !self.p.write(&b,20){return None;}
        if let Some(f)=f{
            let r=self.p.read::<176>(70)?;
            if r[..8]!=[b'N',b'F',b'U',b'3',3,self.grant.context.side,2,0] || r[8..40]!=self.nonce ||
                u64_at(&r,40)?!=seq || u64_at(&r,48)?!=f.start || u64_at(&r,56)?.checked_sub(f.start)?>=50_000_000 ||
                u64_at(&r,64)?!=f.context.universe || u64_at(&r,72)?!=f.origin || u64_at(&r,136)?!=self.era ||
                r[144..176]!=self.grant.binding || !self.peer(){return None;}
            let world=self.grant.map.apply(f.context,f.pose)?;
            let expected=q(world.basis)?;
            let mut projected=0.;
            for (i,p) in world.point.iter().enumerate(){
                let actual=f64::from_bits(u64_at(&r,80+i*8)?);
                if !actual.is_finite() || (actual-p).abs()>1e-5{return None;}
            }
            for (i,p) in expected.iter().enumerate(){projected+=p*f64::from_bits(u64_at(&r,104+i*8)?);}
            if !(projected.abs()>=0.99999 && projected.abs()<=1.00001){return None;}
        }
        self.seq=seq;Some(())
    }
}
enum Msg{Sample(Frame),Stop}
type Ticket=(std::sync::mpsc::SyncSender<Msg>,std::sync::Arc<std::sync::atomic::AtomicBool>,std::sync::Arc<std::sync::atomic::AtomicU64>);
#[derive(Default)]
pub(crate) struct Worker(Option<Ticket>);
impl Worker{
    /// Call only from an explicit user action, not UI draw/init.
    pub(crate) fn arm(&mut self,f:Frame)->bool{
        if self.0.is_some(){return false;}
        let Some(g)=ENROLLMENT.get().and_then(|make|make()) else{return false;};
        use std::sync::{Arc,atomic::{AtomicBool,AtomicU64,Ordering}};
        let canceled=Arc::new(AtomicBool::new(false));
        let check=canceled.clone();
        let receipt=Arc::new(AtomicU64::new(0));
        let out_receipt=receipt.clone();
        let (s,r)=std::sync::mpsc::sync_channel(1);
        let task=std::thread::Builder::new().name("pulse-forearm-writer".into()).spawn(move||{
            let Some(mut out)=Stream::connect(g,f) else {out_receipt.store(u64::MAX,Ordering::Release);return;};
            out_receipt.store(1,Ordering::Release);
            while let Ok(Msg::Sample(f))=r.recv_timeout(std::time::Duration::from_millis(55)){
                if check.load(Ordering::Acquire){break;}
                if f.start<out.armed {continue;}
                if out.write(2,Some(f)).is_none(){break;}
                out_receipt.store(out.seq,Ordering::Release);
            }
            let _=out.write(3,None);
            out_receipt.store(u64::MAX,Ordering::Release);
        });
        if task.is_err(){return false;}
        self.0=Some((s,canceled,receipt));true
    }
    pub(crate) fn submit(&mut self,f:Option<Frame>){
        if let Some((s,_,ready))=self.0.as_ref() {
            let state=ready.load(std::sync::atomic::Ordering::Acquire);
            if let Some(f)=f {
                // A GUI repaint cannot race the driver arm ACK. Do not retain
                // pre-arm data, and never permit auto re-arm on failure.
                if state==0{return;}
                if state!=u64::MAX && s.try_send(Msg::Sample(f)).is_ok(){return;}
            }
            self.stop();
        }
    }
    pub(crate) fn receipts(&self)->u64{self.0.as_ref().map_or(0,|(_,_,r)|r.load(std::sync::atomic::Ordering::Acquire))}
    pub(crate) fn stop(&mut self){
        if let Some((s,cancel,_))=self.0.take(){
            cancel.store(true,std::sync::atomic::Ordering::Release);
            let _=s.try_send(Msg::Stop);
        }
    }
}
impl Drop for Worker {fn drop(&mut self){self.stop();}}


#[cfg(forearm_sender_lab)]
#[link(name="forearm_lab")]
unsafe extern "C"{
    fn start_lab(name:*const u16)->i32;
    fn sign_lab(body:*const u8,sig:*mut u8)->i32;
    fn step_lab()->u32;
    fn last_lab(pos:*mut f64)->i32;
    fn close_lab();
}
#[cfg(forearm_sender_lab)]
pub(crate) fn offline_sender_lab()->bool{
    use crate::forearm_space::Dwell;
    use std::{sync::OnceLock,time::{Duration,Instant}};
    static NAME:OnceLock<String>=OnceLock::new();
    const C:Context=Context{universe:9,basis_digest:[2;32],side:1,driver_digest:[3;32]};
    const I:[[f64;3];3]=[[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]];
    fn approval()->Option<Approval>{
        let row=|sequence,point:[f64;3]| Dwell{
            context:C,sequence,standing:Pose{point,basis:I},
            writer:Pose{point:[0.2-point[0],0.3-point[1],point[2]-0.1],
                basis:[[-1.,0.,0.],[0.,-1.,0.],[0.,0.,1.]]}};
        let map=Mapping::fit(&row(1,[0.,1.,0.]),&[row(2,[0.2,1.,0.]),row(3,[0.,1.2,0.]),row(4,[0.,1.,-0.2])])?;
        fn sign(body:&[u8;256])->Option<[u8;64]>{
            let mut out=[0;64];
            (unsafe{sign_lab(body.as_ptr(),out.as_mut_ptr())}==1).then_some(out)
        }
        Some(Approval{context:C,map,name:NAME.get()?.clone(),reference:[15;32],binding:[16;32],
            peer:|pid|pid==std::process::id(),sign})
    }
    fn run()->Option<()>{
        let now=Qpc::get()?;
        let name=format!(r"\\.\pipe\Nyades.Pulse.Forearm.v3.Offline.{:016x}{:016x}",now.now()?,std::process::id());
        NAME.set(name.clone()).ok()?;
        let wide:Vec<_>=name.encode_utf16().chain([0]).collect();
        if unsafe{start_lab(wide.as_ptr())}!=1 || !set_enrolled_source(approval){return None;}
        unsafe{step_lab();}
        let frame=|x: f64|->Option<Frame>{
            let at=now.now()?;
            Some(Frame{context:C,epoch:1,origin:1,start:at,end:at,pose:Pose{point:[x,1.21,-0.28],basis:I},head:[0.,1.6,0.]})
        };
        let mut work=Worker::default();
        std::thread::sleep(Duration::from_millis(12));
        if !work.arm(frame(0.20)?){return None;}
        let tick=||{unsafe{step_lab();} std::thread::yield_now();};
        let until=Instant::now()+Duration::from_millis(120);
        while Instant::now()<until && work.receipts()<1{tick();}
        if work.receipts()!=1 {eprintln!("Forearm arm acknowledgment did not arrive");return None;}
        for j in 0..8 {
            let x=0.20+0.002*f64::from(j);
            work.submit(Some(frame(x)?));
            let until=Instant::now()+Duration::from_millis(48);
            let mut ok=false;
            while Instant::now()<until{
                tick();
                let mut pos=[0.;3];
                if unsafe{last_lab(pos.as_mut_ptr())}==1 && (pos[0]-(0.2-x)).abs()<1e-8 && (pos[1]+0.91).abs()<1e-8 && work.receipts()==u64::from(j as u32)+2 {ok=true;break;}
            }
            if !ok{eprintln!("no Forearm writer receipt for sample {j}");return None;}
            // The submitting thread must read and validate its exact receipt
            // before a new source sample may enter the single-slot queue.
            let until=Instant::now()+Duration::from_millis(4);
            while Instant::now()<until{tick();}
        }
        work.submit(None);
        let until=Instant::now()+Duration::from_millis(120);
        while Instant::now()<until{
            tick();let mut pos=[0.;3];
            if unsafe{last_lab(pos.as_mut_ptr())}==0 {
                println!("PASS exact Rust desktop sender, signed ACL pipe, 8 moving Valve host midpoint submissions, invalidated on source loss");
                return Some(());
            }
        }
        None
    }
    let r=run();unsafe{close_lab()};r.is_some()
}
