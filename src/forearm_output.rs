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
pub(crate) fn enrolled()->bool {
    if local_host().is_some(){return true;}
    ENROLLMENT.get().is_some()
}
static CONTEXT:std::sync::OnceLock<Option<Context>>=std::sync::OnceLock::new();
pub(crate) fn context()->Option<Context>{
    if let Some(host)=local_host(){return Some(host.context);}
    *CONTEXT.get_or_init(|| ENROLLMENT.get().and_then(|make|make()).map(|g|g.context))
}
#[cfg(forearm_enrolled)]
mod host_enrollment {
    use super::*;
    include!(env!("NYADES_FOREARM_ENROLLMENT_RS"));
}
pub(crate) struct HostEnrollment {
    pub(crate) context:Context,
    pub(crate) bootstrap_key:[u8;72],
    pub(crate) witness:&'static std::path::Path,
    pub(crate) cursor:&'static std::path::Path,
    pub(crate) credential:&'static std::path::Path,
    pub(crate) pipe:&'static str,
    pub(crate) reference:[u8;32],
    pub(crate) endpoint_binding:[u8;32],
    /// Implementation pins this exact vrserver incarnation and Forearm DLL.
    pub(crate) peer:fn(u32)->bool,
}
static HOST:std::sync::Mutex<Option<std::sync::Arc<HostEnrollment>>>=std::sync::Mutex::new(None);
pub(crate) fn forget_mapping(){if let Ok(mut h)=HOST.lock(){*h=None;}}
fn local_host()->Option<std::sync::Arc<HostEnrollment>>{
    let mut h=HOST.lock().ok()?;
    #[cfg(not(forearm_sender_lab))]
    if h.is_none(){
        *h=Some(std::sync::Arc::new(crate::forearm_identity::dynamic_enrollment()?));
    }
    h.clone()
}
#[cfg(not(forearm_sender_lab))]
pub(crate) fn host_sign(body:&[u8;256])->Option<[u8;64]>{
    crate::forearm_identity::sign_bound(local_host()?.credential,body)
}
#[cfg(forearm_sender_lab)]
fn approved_host()->Option<Approval>{None}
#[cfg(not(forearm_sender_lab))]
fn approved_host()->Option<Approval>{
    use crate::forearm_witness::{Activation,Session,LEFT,RIGHT,BODY};
    use std::{fs::OpenOptions,io::{Read,Write},os::windows::fs::OpenOptionsExt};
    let enrolled=local_host()?;
    let (pid,server_creation)=crate::vr_source::current_forearm_runtime()?;
    if !(enrolled.peer)(pid){return None;}
    let c=enrolled.context;
    let session=Session{context:c,server_creation,origin:u64::from_le_bytes(c.basis_digest[..8].try_into().ok()?),
        serial:if c.side==1{LEFT}else{RIGHT}};
    let mut bytes=Vec::new();
    OpenOptions::new().read(true).share_mode(1).custom_flags(0x20_0000).open(enrolled.witness).ok()?
        .take((BODY+65) as u64).read_to_end(&mut bytes).ok()?;
    if bytes.len()!=BODY+64{return None;}
    let mut a=Activation::default();
    let now=Qpc::get()?.now()?;
    if !a.activate(&bytes,session,now,|b,s|crate::forearm_identity::verify_witness(&enrolled.bootstrap_key,b,s)){return None;}
    let map=a.take()?;
    // Consume this exact captured witness once, without touching SteamVR.
    // Crash/permission failure refuses; restarting Pulse cannot replay it.
    let mut cursor=OpenOptions::new().create_new(true).write(true).share_mode(0).open(enrolled.cursor).ok()?;
    cursor.write_all(bytes.get(8..24)?).ok()?;cursor.sync_all().ok()?;
    Some(Approval{context:c,map,name:enrolled.pipe.into(),reference:enrolled.reference,
        binding:enrolled.endpoint_binding,peer:enrolled.peer,sign:host_sign})
}
pub(crate) fn init(){
    #[cfg(forearm_enrolled)]
    if let Some(host)=host_enrollment::configured() && let Ok(mut slot)=HOST.lock(){
        *slot=Some(std::sync::Arc::new(host));
    }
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
/// Shared desktop writer entry. Binding, app authorization and hardware scope
/// are established by the caller before entering; the signed Worker still
/// validates them and maps this Standing pose exactly once.
pub(crate) fn estimated_sample(
    estimate: &mut crate::forearm_tracking::Approximation,
    frame: &crate::elbow::temporal::Frame,
    now: std::time::Instant,
    optical: crate::vr_source::Pose,
    context: Context,
    origin: u64,
    (start,end): (u64,u64),
) -> Option<Frame> {
    let source=frame.diagnostic.pose?;
    if source.at!=optical.at || source.epoch!=optical.epoch ||
        frame.diagnostic.side!=(context.side==1) || origin==0 || start==0 || start>end {
        return None;
    }
    let trial=estimate.observe(frame,now)?;
    let basis=crate::forearm_tracking::visual_basis(trial.midpoint.axis,optical.up)?;
    Some(Frame{context,epoch:trial.midpoint.epoch,origin,start,end,
        pose:Pose{point:trial.midpoint.point,basis},head:optical.head})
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
            // Unified native serial's bootstrap poses used provisional
            // writer space. Map Standing exactly once here after re-fit.
            let mapped=self.grant.map.apply(f.context,f.pose)?;
            let head=self.grant.map.apply(f.context,Pose{point:f.head,basis:f.pose.basis})?;
            put(&mut b,120,f.start);put(&mut b,128,f.end);
            put_vec(&mut b,136,&mapped.point);put_vec(&mut b,160,&q(mapped.basis)?);put_vec(&mut b,192,&head.point);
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
        let g=ENROLLMENT.get().and_then(|make|make()).or_else(approved_host);
        let Some(g)=g else{return false;};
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
    fn bootstrap_lab(received:*mut f64)->i32;
    fn attest_lab(body:*const u8,n:usize,sig:*mut u8)->i32;
    fn check_lab(body:*const u8,n:usize,sig:*const u8)->i32;
}
#[cfg(forearm_sender_lab)]
pub(crate) fn offline_sender_lab()->bool{
    use crate::forearm_space::Dwell;
    use std::{sync::OnceLock,time::{Duration,Instant}};
    static NAME:OnceLock<String>=OnceLock::new();
    static APPROVED:OnceLock<std::sync::Mutex<Option<Mapping>>>=OnceLock::new();
    const C:Context=Context{universe:9,basis_digest:[2;32],side:1,driver_digest:[3;32]};
    const I:[[f64;3];3]=[[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]];
    fn approval()->Option<Approval>{
        let map=APPROVED.get()?.lock().ok()?.take()?;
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
        use crate::forearm_witness::{Activation,Witness,Session,LEFT};
        let mut boot=[0.;12];
        if unsafe{bootstrap_lab(boot.as_mut_ptr())}!=1 {
            eprintln!("same-module physical mode did not complete and withdraw");return None;
        }
        let session=Session{context:C,server_creation:98,origin:1,serial:LEFT};
        let rows=std::array::from_fn(|i|{
            let p=[boot[3*i],boot[3*i+1],boot[3*i+2]];
            Dwell{context:C,sequence:i as u64+1,writer:Pose{point:p,basis:I},
                standing:Pose{point:[0.2-p[0],0.3-p[1],p[2]+0.1],
                    basis:[[-1.,0.,0.],[0.,-1.,0.],[0.,0.,1.]]}}
        });
        let witness=Witness{session,run:[17;16],completed_qpc:now.now()?,windows:rows}.seal(|b|{
            let mut sig=[0;64];
            (unsafe{attest_lab(b.as_ptr(),b.len(),sig.as_mut_ptr())}==1).then_some(sig)
        })?;
        let verify=|b:&[u8;crate::forearm_witness::BODY],s:&[u8;64]|unsafe{check_lab(b.as_ptr(),b.len(),s.as_ptr())}==1;
        let mut auth=Activation::default();
        let mut forged=witness.clone();forged[511]^=1;
        if auth.activate(&forged,session,now.now()?,verify) ||
            auth.activate(&witness,Session{origin:99,..session},now.now()?,verify) ||
            !auth.activate(&witness,session,now.now()?,verify){return None;}
        APPROVED.set(std::sync::Mutex::new(auth.take())).ok()?;
        auth.stop();
        if auth.activate(&witness,session,now.now()?,verify){return None;}
        unsafe{step_lab();}
        use crate::forearm_tracking::Approximation;
        let (left,right,stale)=crate::forearm_motion_lab::same_optical_fixture()
            .or_else(|| {eprintln!("no controlled ambiguous watch A/B fixture");None})?;
        let mut estimate=Approximation::default();
        let compose=|estimate:&mut Approximation, f:&crate::elbow::temporal::Frame|{
            let p=f.diagnostic.pose?;
            let at=now.now()?;
            estimated_sample(estimate,f,p.at,p,C,1,(at,at))
        };
        let mut work=Worker::default();
        std::thread::sleep(Duration::from_millis(12));
        if !work.arm(compose(&mut Approximation::default(),left.first()?)?){return None;}
        let tick=||{unsafe{step_lab();} std::thread::yield_now();};
        let until=Instant::now()+Duration::from_millis(120);
        while Instant::now()<until && work.receipts()<1{tick();}
        if work.receipts()!=1 {eprintln!("Forearm arm acknowledgment did not arrive");return None;}
        let mut alternate=Approximation::default();
        let mut delta=0.0_f64;
        for (j,(real,other)) in left.iter().zip(&right).enumerate() {
            let a=compose(&mut estimate,real)?;
            let b=compose(&mut alternate,other)?;
            let p=a.pose.point;
            let q=b.pose.point;
            delta=delta.max((p[0]-q[0]).hypot(p[1]-q[1]).hypot(p[2]-q[2]));
            work.submit(Some(a));
            let until=Instant::now()+Duration::from_millis(48);
            let mut ok=false;
            while Instant::now()<until{
                tick();
                let mut pos=[0.;3];
                if unsafe{last_lab(pos.as_mut_ptr())}==1 && (pos[0]-(0.2-p[0])).abs()<1e-8 && (pos[1]-(0.3-p[1])).abs()<1e-8 && (pos[2]-(p[2]-0.1)).abs()<1e-8 && work.receipts()==j as u64+2 {ok=true;break;}
            }
            if !ok{eprintln!("no Forearm writer receipt for sample {j}; writer sequence {}",work.receipts());return None;}
            // The submitting thread must read and validate its exact receipt
            // before a new source sample may enter the single-slot queue.
            let until=Instant::now()+Duration::from_millis(4);
            while Instant::now()<until{tick();}
        }
        if delta<0.004 || compose(&mut estimate,&stale).is_some(){return None;}
        work.submit(None);
        let until=Instant::now()+Duration::from_millis(120);
        while Instant::now()<until{
            tick();let mut pos=[0.;3];
            if unsafe{last_lab(pos.as_mut_ptr())}==0 {
                println!("PASS same DLL bootstrap withdrew; CNG witness activates exact Rust sender; 8 Estimated Forearm midpoint receipts using paired Watch input; A/B >4 mm; stale withdrawn");
                return Some(());
            }
        }
        None
    }
    let r=run();unsafe{close_lab()};r.is_some()
}
