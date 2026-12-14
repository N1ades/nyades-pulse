//! Private per-user enrollment and wire source. Never part of normal Pulse.
use super::{Frame, Pose6, Request, Side};
#[path = "../elbow_diagnostic/windows.rs"]
mod win;
use self::win::{Pipe, Qpc};
use std::ffi::c_void;
use std::fs::{File,OpenOptions};
use std::io::{Read,Write};
use std::os::windows::fs::{MetadataExt,OpenOptionsExt};
use std::path::Path;
use std::ptr;
use std::sync::atomic::{compiler_fence,Ordering};

const NS_MS:u64=1_000_000;
#[cfg(not(feature="forearm-bootstrap"))]
pub(crate) const DLL:&str="driver_nyades_pulse_ref_acceptance.dll";
#[cfg(feature="forearm-bootstrap")]
pub(crate) const DLL:&str="driver_nyades_pulse_forearm.dll";
const SERVER:&str=r"C:\Program Files (x86)\Steam\steamapps\common\SteamVR\bin\win64\vrserver.exe";
const SERVER_SHA:&str="509DBEA26305C9803A0D60F569A6CBD19794DC6304284623FCB3C128C59079FF";
const OWNER_VERSION:&[u8;8]=b"NYOWN1\0\0";
type H=*mut c_void;
#[repr(C)] struct Blob{len:u32,data:*mut u8}
#[link(name="crypt32")]
unsafe extern "system"{
    fn CryptProtectData(input:*const Blob,desc:*const u16,extra:*const Blob,
       reserved:H,prompt:H,flags:u32,out:*mut Blob)->i32;
    fn CryptUnprotectData(input:*const Blob,desc:*mut *mut u16,extra:*const Blob,
       reserved:H,prompt:H,flags:u32,out:*mut Blob)->i32;
}
#[link(name="kernel32")]
unsafe extern "system"{fn LocalFree(h:H)->H;}
#[link(name="bcrypt")]
unsafe extern "system"{
    fn BCryptOpenAlgorithmProvider(out:*mut H,id:*const u16,imp:*const u16,flags:u32)->i32;
    fn BCryptCloseAlgorithmProvider(alg:H,flags:u32)->i32;
    fn BCryptGenerateKeyPair(alg:H,out:*mut H,bits:u32,flags:u32)->i32;
    fn BCryptFinalizeKeyPair(key:H,flags:u32)->i32;
    fn BCryptExportKey(key:H,export:H,kind:*const u16,out:*mut u8,cap:u32,n:*mut u32,flags:u32)->i32;
    fn BCryptImportKeyPair(alg:H,import:H,kind:*const u16,out:*mut H,input:*const u8,n:u32,flags:u32)->i32;
    fn BCryptSignHash(key:H,padding:H,digest:*const u8,n:u32,sig:*mut u8,cap:u32,actual:*mut u32,flags:u32)->i32;
    fn BCryptDestroyKey(key:H)->i32;
}
fn wide(s:&str)->Vec<u16>{s.encode_utf16().chain([0]).collect()}
fn wipe(bytes:&mut[u8]){
    for b in bytes { unsafe{ptr::write_volatile(b,0)}; }
    compiler_fence(Ordering::SeqCst);
}
struct Secret([u8;104]);
impl Drop for Secret{fn drop(&mut self){wipe(&mut self.0);}}
struct Key{alg:H,key:H}
impl Drop for Key{
    fn drop(&mut self){unsafe{
        if !self.key.is_null(){BCryptDestroyKey(self.key);}
        if !self.alg.is_null(){BCryptCloseAlgorithmProvider(self.alg,0);}
    }}
}
impl Key {
    fn new(secret:Option<&Secret>)->Option<Self>{
        let mut result=Self{alg:ptr::null_mut(),key:ptr::null_mut()};
        if unsafe{BCryptOpenAlgorithmProvider(&raw mut result.alg,wide("ECDSA_P256").as_ptr(),ptr::null(),0)}!=0{return None;}
        let ok=if let Some(seed)=secret {
            unsafe{BCryptImportKeyPair(result.alg,ptr::null_mut(),wide("ECCPRIVATEBLOB").as_ptr(),&raw mut result.key,seed.0.as_ptr(),104,0)==0}
        }else{
            unsafe{BCryptGenerateKeyPair(result.alg,&raw mut result.key,256,0)==0 && BCryptFinalizeKeyPair(result.key,0)==0}
        };
        ok.then_some(result)
    }
    fn export(&self,which:&str,out:&mut[u8])->bool{
        let mut n=0;
        (unsafe{BCryptExportKey(self.key,ptr::null_mut(),wide(which).as_ptr(),out.as_mut_ptr(),out.len() as u32,&raw mut n,0)==0})
            && n as usize==out.len()
    }
    fn sign(&self,bytes:&mut[u8;320])->Option<()>{
        let digest=crate::crypto::sha256(bytes.get(..256)?).ok()?;
        let mut actual=0;
        (unsafe{BCryptSignHash(self.key,ptr::null_mut(),digest.as_ptr(),32,bytes.as_mut_ptr().add(256),64,&raw mut actual,0)}==0
            && actual==64).then_some(())
    }
}
fn dpapi(input:&[u8],context:&[u8],wrapping:bool)->Option<Vec<u8>> {
    let source=Blob{len:u32::try_from(input.len()).ok()?,data:input.as_ptr().cast_mut()};
    let binding=Blob{len:u32::try_from(context.len()).ok()?,data:context.as_ptr().cast_mut()};
    let mut out=Blob{len:0,data:ptr::null_mut()};
    // User-scope DPAPI defaults, UI forbidden. No system/machine-scope key store.
    let ok=unsafe{if wrapping {
        CryptProtectData(&source,ptr::null(),&binding,ptr::null_mut(),ptr::null_mut(),1,&raw mut out)
    }else{
        CryptUnprotectData(&source,ptr::null_mut(),&binding,ptr::null_mut(),ptr::null_mut(),1,&raw mut out)
    }};
    if ok==0 || out.data.is_null(){return None;}
    let content=if out.len<=8192 {
        let bytes=unsafe{std::slice::from_raw_parts_mut(out.data,out.len as usize)};
        let c=bytes.to_vec();wipe(bytes);Some(c)
    }else{None};
    unsafe{LocalFree(out.data.cast());}
    content
}
fn number(b:&[u8],offset:usize)->Option<u64>{
    Some(u64::from_le_bytes(b.get(offset..offset+8)?.try_into().ok()?))
}
fn put(b:&mut[u8],offset:usize,x:u64){b[offset..offset+8].copy_from_slice(&x.to_le_bytes());}
pub(crate) fn hex(b:&[u8])->String{b.iter().map(|n|format!("{n:02x}")).collect()}
pub(crate) fn digest(text:&str)->Option<[u8;32]>{
    if text.len()!=64 || !text.is_ascii(){return None;}
    let mut parsed=[0u8;32];
    for(i,p) in parsed.iter_mut().enumerate(){*p=u8::from_str_radix(text.get(i*2..i*2+2)?,16).ok()?;}
    parsed.iter().any(|b|*b!=0).then_some(parsed)
}
fn side(s:Side)->u8{if s.is_left(){1}else{2}}
fn reference(req:&Request)->Option<[u8;32]>{
    let mut key=b"nyades-reference-optical-serial/v1\0".to_vec();
    key.extend(req.serial.as_bytes());
    crate::crypto::sha256(&key).ok()
}
fn pub_array(bytes:&[u8])->String{bytes.iter().map(u8::to_string).collect::<Vec<_>>().join(",")}
fn cxx_wide(s:&str)->Option<String>{
    // Numeric UTF-16 literals avoid interpolating paths or embedded quotes as code.
    let chars:Vec<_>=s.encode_utf16().collect();
    if chars.len()>32000 || chars.contains(&0){return None;}
    Some(format!("std::wstring{{{}}}", chars.iter().map(|c|format!("wchar_t({c})")).collect::<Vec<_>>().join(",")))
}
fn normal(path:&Path,is_file:bool)->bool{
    path.is_absolute() && path.ancestors().all(|p|{
        std::fs::symlink_metadata(p).is_ok_and(|m|m.file_attributes()&0x400==0 &&
          if p==path && is_file {m.is_file()}else{m.is_dir()})
    })
}
pub(crate) fn pin(path:&Path,expected:Option<[u8;32]>)->Option<(File,[u8;32])>{
    if !normal(path,true){return None;}
    let mut f=OpenOptions::new().read(true).share_mode(1).custom_flags(0x20_0000).open(path).ok()?;
    let m=f.metadata().ok()?;
    if m.file_attributes()&0x400!=0 || !(1..=16_777_216).contains(&m.len()){return None;}
    let mut b=Vec::new();
    (&mut f).take(m.len()+1).read_to_end(&mut b).ok()?;
    if b.len() as u64!=m.len(){return None;}
    let sha=crate::crypto::sha256(&b).ok()?;
    if expected.is_some_and(|want|want!=sha){return None;}
    Some((f,sha))
}
fn save_new(base:&Path,name:&str,bytes:&[u8])->Option<()>{
    let mut f=OpenOptions::new().write(true).create_new(true).share_mode(0).open(base.join(name)).ok()?;
    f.write_all(bytes).ok()?; f.sync_all().ok()
}
fn pipe_name(owner:u32,trial:&[u8;16])->String{
    #[cfg(feature="forearm-bootstrap")]
    return format!(r"\\.\pipe\Nyades.Pulse.ForearmBootstrap.v3.Local.{owner}.{}",hex(trial));
    #[cfg(not(feature="forearm-bootstrap"))]
    format!(r"\\.\pipe\Nyades.Pulse.Reference.Probe.Local.{owner}.{}",hex(trial))
}
pub(super) fn prepare(req:&Request,base:&Path)->Option<serde_json::Value>{
    if !normal(base,false) || base.read_dir().ok()?.next().is_some(){return None;}
    let exe=std::env::current_exe().ok()?;
    let (_file,producer_hash)=pin(&exe,None)?;
    let owner=win::session_id(std::process::id()).filter(|n|*n!=0)?;
    let mut trial=[0;16];
    crate::crypto::random_bytes(&mut trial).ok()?;
    if trial==[0;16]{return None;}
    let ref_sha=reference(req)?;
    let key=Key::new(None)?;
    let mut secret=Secret([0;104]);let mut public=[0;72];
    if !key.export("ECCPRIVATEBLOB",&mut secret.0) || !key.export("ECCPUBLICBLOB",&mut public){return None;}
    let mut data=[0u8;133]; data[..8].copy_from_slice(OWNER_VERSION); data[8]=side(req.side);
    data[9..13].copy_from_slice(&owner.to_le_bytes()); data[13..29].copy_from_slice(&trial);
    data[29..61].copy_from_slice(&ref_sha);data[61..133].copy_from_slice(&public);
    let sealed=dpapi(&secret.0,&data,true)?;
    let policy=format!(concat!("// Private locally enrolled optical geometry only; never D3 or game authorizing.\n",
      "static auto nyades_reference_enrollment()->nyades::reference::authority::Enrollment {{\n",
      "    using namespace nyades::reference;\n    return {{{{{},{}}},{{{},{}}},{},{{{}}},static_cast<Hand>({}),{{{}}},",
      "{{{{0.,0.,0.}},{{0.,0.,0.,1.}}}}}};\n}}\n"),
      cxx_wide(exe.to_str()?)?,format!("{{{}}}",pub_array(&producer_hash)),
      cxx_wide(SERVER)?,format!("{{{}}}",pub_array(&digest(SERVER_SHA)?)),
      cxx_wide(&pipe_name(owner,&trial))?,pub_array(&public),side(req.side),pub_array(&ref_sha));
    // Both names only in a newly opened, empty directory. Unusable partial
    // preparation has no factory / ability to arm. Nothing gets installed.
    save_new(base,"private-reference.credential",&[data.as_slice(),sealed.as_slice()].concat())?;
    save_new(base,"local-policy.hpp",policy.as_bytes())?;
    let value=serde_json::json!({"state":"EnrolledPrivateGeometryOnly","producer_sha256":hex(&producer_hash),
        "public_key_sha256":hex(&crate::crypto::sha256(&public).ok()?),"ready_for_game":false,"d3":false,
        "installed":false,"initial_map":"identity_hypothesis_unverified","host_session_bound":true});
    save_new(base,"preparation-proof.json",serde_json::to_string_pretty(&value).ok()?.as_bytes())?;
    Some(value)
}

pub(crate) struct Credential {trial:[u8;16], owner:u32, reference:[u8;32],key:Key}
impl Credential{
    pub(crate) fn reference_identity(&self)->[u8;32]{self.reference}
    #[cfg(feature="forearm-bootstrap")]
    pub(crate) fn sign_mapping(&self,b:&[u8;crate::forearm_witness::BODY])->Option<[u8;64]>{
        let d=crate::crypto::sha256(b).ok()?;
        let mut signature=[0u8;64];let mut actual=0;
        (unsafe{BCryptSignHash(self.key.key,ptr::null_mut(),d.as_ptr(),32,signature.as_mut_ptr(),64,&raw mut actual,0)}==0
           && actual==64).then_some(signature)
    }
    pub(crate) fn capture_binding(&self,side_:Side,run:&[u8;16],basis:&[u8;32],universe:u64)->Option<[u8;32]>{
        let mut b=b"nyades-optical-geometry-capture/v3\0".to_vec();
        b.extend(run);b.extend(basis);b.extend(universe.to_le_bytes());b.push(side(side_));
        b.extend(self.reference);
        crate::crypto::sha256(&b).ok()
    }
    pub(crate) fn load(req:&Request,path:&Path)->Option<Self>{
        if path.file_name()?.to_str()? != "private-reference.credential" || !normal(path,true){return None;}
        let f=OpenOptions::new().read(true).share_mode(1).custom_flags(0x20_0000).open(path).ok()?;
        let mut b=Vec::new();f.take(8193).read_to_end(&mut b).ok()?;
        if b.len()>8192 || b.get(..8)?!=OWNER_VERSION || *b.get(8)?!=side(req.side){return None;}
        let owner=u32::from_le_bytes(b.get(9..13)?.try_into().ok()?);
        let reference=reference(req)?;
        if owner==0 || win::session_id(std::process::id())?!=owner || b.get(29..61)?!=reference{return None;}
        let mut secret=Secret([0;104]);
        let mut raw=dpapi(b.get(133..)?,b.get(..133)?,false)?;
        if raw.len()!=secret.0.len(){wipe(&mut raw);return None;}
        secret.0.copy_from_slice(&raw);wipe(&mut raw);
        let key=Key::new(Some(&secret))?;
        let mut public=[0;72];
        if !key.export("ECCPUBLICBLOB",&mut public) || public!=b.get(61..133)? {return None;}
        Some(Self{trial:b.get(13..29)?.try_into().ok()?,owner,reference,key})
    }
}

#[derive(serde::Serialize)]
pub(crate) struct Submitted {
    sequence:String,
    read_started_qpc_ns:String,
    submitted_qpc_ns:String,
    universe:String,
    origin_generation:String,
    arm_generation:String,
    capture_binding_sha256:String,
    phase:&'static str,
    virtual_serial:&'static str,
    pub(crate) writer_pose_6dof:Pose6,
}
pub(crate) struct Client<'a> {
    pipe:Pipe,
    id:&'a Credential,
    pid:u32,
    cfg:Qpc,
    challenge:[u8;40],
    accepted:u64,
    seq:u64,
    universe:u64,
    optical:u64,
    generation:u64,
    origin:u64,
    binding:[u8;32],
    side:u8,
}
impl<'a> Client<'a>{
    pub(crate) fn open(id:&'a Credential,pid:u32,s:Side,frame:&Frame,binding:[u8;32],guard:&impl Fn()->bool)->Option<Self>{
        if !frame.virtual_present || binding==[0;32] || !guard(){return None;}
        let pipe=Pipe::open_reference_probe(&pipe_name(id.owner,&id.trial))?;
        if pipe.server_pid()?!=pid || !guard(){return None;}
        let challenge=pipe.read::<40>(200)?;
        let row=side(s);
        if challenge[..8]!=[b'N',b'Y',b'H',b'3',3,row,1,0] || challenge[8..].iter().all(|n|*n==0){return None;}
        let cfg=Qpc::get()?;
        let generation=cfg.now()?;
        let mut c=Self{pipe,id,pid,cfg,challenge,accepted:0,seq:0,universe:frame.universe,
            optical:generation,origin:generation,binding,side:row,generation};
        c.send(1,None,guard)?;
        let ack=c.pipe.read::<64>(180)?;
        let t=number(&ack,48)?;
        let now=cfg.now()?;
        if !guard() || c.pipe.server_pid()?!=pid || ack[..8]!=[b'N',b'Y',b'K',b'3',3,row,1,0] ||
           ack[8..40]!=challenge[8..] || number(&ack,40)?!=generation ||
           number(&ack,56)?!=frame.universe || t<generation || now.checked_sub(t)?>=100*NS_MS{return None;}
        c.accepted=t;Some(c)
    }
    pub(crate) fn send(&mut self,kind:u8,f:Option<&Frame>,guard:&impl Fn()->bool)->Option<(u64,Option<Submitted>)>{
        if self.pipe.server_pid()?!=self.pid || !guard(){return None;}
        let emitted=self.cfg.now()?;
        let mut b=[0u8;320];
        b[..8].copy_from_slice(&[b'N',b'Y',b'R',b'3',3,kind,self.side,1]);
        b[216..248].copy_from_slice(&self.binding);
        b[8..40].copy_from_slice(&self.challenge[8..]);
        put(&mut b,40,self.generation);put(&mut b,48,self.universe);put(&mut b,56,self.optical);put(&mut b,64,self.origin);
        b[72..104].copy_from_slice(&self.id.reference);
        let seq=self.seq.checked_add(1)?;
        put(&mut b,104,seq);put(&mut b,112,emitted);
        let mut stamp=None;
        if let Some(f)=f {
            let start=f.read_started_qpc_ns;let end=f.read_finished_qpc_ns;
            if kind!=2 || f.universe!=self.universe || !f.virtual_present || !self.accepted.checked_sub(1).is_some_and(|earlier|start>earlier) ||
              end.checked_sub(start)?>5*NS_MS || emitted.checked_sub(start)?>=50*NS_MS {return None;}
            put(&mut b,120,start);put(&mut b,128,end);
            for (i,p) in f.physical_reference.position_m.iter().chain(&f.physical_reference.rotation_xyzw)
                        .chain(&f.head.position_m).enumerate() {
                if !p.is_finite(){return None;}
                put(&mut b,136+8*i,p.to_bits());
            }
            stamp=Some(start);
        }else if kind==2{return None;}
        self.id.key.sign(&mut b)?;
        if !guard() || self.pipe.server_pid()?!=self.pid{return None;}
        let now=self.cfg.now()?;
        if now.checked_sub(emitted)?>=100*NS_MS ||
          stamp.is_some_and(|s|now.checked_sub(s).is_none_or(|a|a>=50*NS_MS)) || !self.pipe.write(&b,20){return None;}
        let submission=if let Some(source)=stamp {
            let r=self.pipe.read::<176>(80)?;
            let submitted=number(&r,56)?;
            if r[..8]!=[b'N',b'Y',b'U',b'3',3,self.side,1,0] || r[8..40]!=self.challenge[8..] ||
               r[144..176]!=self.binding ||
               number(&r,40)?!=seq || number(&r,48)?!=source || number(&r,64)?!=self.universe ||
               number(&r,72)?!=self.origin || number(&r,136)?!=self.generation ||
               submitted<emitted || submitted.checked_sub(source)?>=50*NS_MS ||
               self.cfg.now()?.checked_sub(submitted)?>=100*NS_MS ||
               !guard() || self.pipe.server_pid()?!=self.pid {return None;}
            let mut p=[0f64;3];let mut q=[0f64;4];
            for (i,d) in p.iter_mut().chain(&mut q).enumerate(){
                *d=f64::from_bits(number(&r,80+i*8)?);
                if !d.is_finite(){return None;}
            }
            if p.iter().map(|n|n*n).sum::<f64>()>=35.*35. ||
               (q.iter().map(|n|n*n).sum::<f64>()-1.).abs()>1e-5{return None;}
            Some(Submitted{sequence:seq.to_string(),read_started_qpc_ns:source.to_string(),submitted_qpc_ns:submitted.to_string(),
              universe:self.universe.to_string(),origin_generation:self.origin.to_string(),arm_generation:self.generation.to_string(),
              capture_binding_sha256:hex(&self.binding),
              phase:"steamvr_only_geometry_probe",virtual_serial:if self.side==1{Side::Left}else{Side::Right}.virtual_serial(),
              writer_pose_6dof:Pose6{position_m:p,rotation_xyzw:q}})
        }else{None};
        self.seq=seq;Some((seq,submission))
    }
}
