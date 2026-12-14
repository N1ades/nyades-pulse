//! DPAPI identity preparation only; cannot grant approval or start OpenVR.
use std::ffi::c_void;
use std::fs::OpenOptions;
use std::io::{Read,Write};
use std::os::windows::fs::{MetadataExt,OpenOptionsExt};
use std::path::Path;
use std::ptr;
use std::sync::atomic::{compiler_fence,Ordering};

const POLICY:&[u8;8]=b"NYFKEY1\0";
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
unsafe extern "system"{
    fn LocalFree(h:H)->H;
    fn MoveFileExW(from:*const u16,to:*const u16,flags:u32)->i32;
}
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
    fn BCryptVerifySignature(key:H,padding:H,digest:*const u8,n:u32,sig:*const u8,cap:u32,flags:u32)->i32;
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
    fn public(blob:&[u8;72])->Option<Self>{
        let mut result=Self{alg:ptr::null_mut(),key:ptr::null_mut()};
        if unsafe{BCryptOpenAlgorithmProvider(&raw mut result.alg,wide("ECDSA_P256").as_ptr(),ptr::null(),0)}!=0{return None;}
        (unsafe{BCryptImportKeyPair(result.alg,ptr::null_mut(),wide("ECCPUBLICBLOB").as_ptr(),&raw mut result.key,blob.as_ptr(),72,0)}==0).then_some(result)
    }
    fn sign_digest(&self,digest:&[u8;32])->Option<[u8;64]>{
        let mut actual=0;let mut out=[0;64];
        (unsafe{BCryptSignHash(self.key,ptr::null_mut(),digest.as_ptr(),32,out.as_mut_ptr(),64,&raw mut actual,0)}==0 && actual==64).then_some(out)
    }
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

/// The key is pinned in the private enrollment, never taken from the witness.
pub(crate) fn verify_witness(key:&[u8;72],b:&[u8;crate::forearm_witness::BODY],sig:&[u8;64])->bool{
    let Some(key)=Key::public(key) else{return false;};
    let Ok(dig)=crate::crypto::sha256(b) else{return false;};
    unsafe{BCryptVerifySignature(key.key,ptr::null_mut(),dig.as_ptr(),32,sig.as_ptr(),64,0)==0}
}

#[cfg(test)]
mod witness_auth_tests {
    use crate::forearm_witness::{Activation,Witness,Session,LEFT};
    use crate::forearm_space::{Context,Dwell,Pose};
    use super::*;
    #[test] fn signed_dwell_activation(){
        let key=Key::new(None);
        let Some(key)=key else{unreachable!()};
        let mut pin=[0;72];assert!(key.export("ECCPUBLICBLOB",&mut pin));
        let c=Context{universe:5,basis_digest:[1;32],side:1,driver_digest:[2;32]};
        let session=Session{context:c,server_creation:300,origin:77,serial:LEFT};
        let basis=[[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]];
        let rows=std::array::from_fn(|i| Dwell{context:c,sequence:i as u64+1,
            writer:Pose{point:[i as f64*0.2+0.3,1.,-0.1],basis},
            standing:Pose{point:[i as f64*0.2,1.3,0.],basis}});
        let signer=|b:&[u8;crate::forearm_witness::BODY]|key.sign_digest(&crate::crypto::sha256(b).ok()?);
        let verify=|b:&[u8;crate::forearm_witness::BODY],s:&[u8;64]|verify_witness(&pin,b,s);
        let Some(w)=(Witness{session,run:[7;16],completed_qpc:100,windows:rows}).seal(signer)else{unreachable!()};
        let mut bad=w.clone();bad[200]^=1;
        let mut a=Activation::default();
        assert!(!a.activate(&bad,session,101,verify));
        assert!(!a.activate(&w,Session{origin:78,..session},101,verify));
        assert!(a.activate(&w,session,101,verify)); assert!(a.take().is_some());
        a.stop();assert!(!a.activate(&w,session,102,verify));
    }
}
fn normal(path:&std::path::Path,file:bool)->bool{
    path.is_absolute() && path.ancestors().all(|p|std::fs::symlink_metadata(p).is_ok_and(|m|
      m.file_attributes()&0x400==0 && if file && p==path{m.is_file()}else{m.is_dir()}))
}
fn save(base:&std::path::Path,name:&str,data:&[u8])->Option<()>{
    let mut f=OpenOptions::new().write(true).create_new(true).share_mode(0).open(base.join(name)).ok()?;
    f.write_all(data).ok()?;f.sync_all().ok()
}
fn hex(data:&[u8])->String{data.iter().map(|b|format!("{b:02x}")).collect()}
fn app_digest()->Option<[u8;32]>{
    let exe=std::env::current_exe().ok()?;
    if !normal(&exe,true){return None;}
    let f=OpenOptions::new().read(true).share_mode(1).custom_flags(0x20_0000).open(exe).ok()?;
    let size=f.metadata().ok()?.len();
    if !(1..=16_777_216).contains(&size){return None;}
    let mut bytes=Vec::new();
    f.take(size+1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64!=size{return None;}
    crate::crypto::sha256(&bytes).ok()
}
fn restore(path:&Path)->Option<Key>{
    if path.file_name()?.to_str()? != "forearm-host.credential" || !normal(path,true){return None;}
    let f=OpenOptions::new().read(true).share_mode(1).custom_flags(0x20_0000).open(path).ok()?;
    let mut b=Vec::new();f.take(8193).read_to_end(&mut b).ok()?;
    if b.len()>8192 || b.get(..8)?!=POLICY || b.get(24..56)?!=app_digest()?{return None;}
    let mut buf=dpapi(b.get(128..)?,b.get(..128)?,false)?;
    let mut secret=Secret([0;104]);
    if buf.len()!=104{wipe(&mut buf);return None;}
    secret.0.copy_from_slice(&buf);wipe(&mut buf);
    let key=Key::new(Some(&secret))?;
    let mut public=[0;72];
    if !key.export("ECCPUBLICBLOB",&mut public) || public!=b.get(56..128)?{return None;}
    Some(key)
}
thread_local! { static SIGNER:std::cell::RefCell<Option<(std::path::PathBuf,Key)>>=const{std::cell::RefCell::new(None)}; }
pub(crate) fn sign_bound(path:&Path,body:&[u8;256])->Option<[u8;64]>{
    // Reject other signing domains even inside an enrolled executable.
    if body[..5]!=[b'N',b'F',b'R',b'3',3] || body[7]!=2{return None;}
    SIGNER.with(|slot|{
        let mut slot=slot.try_borrow_mut().ok()?;
        if slot.as_ref().is_none_or(|(p,_)|p!=path){*slot=Some((path.to_owned(),restore(path)?));}
        let mut packet=[0;320];packet[..256].copy_from_slice(body);
        slot.as_ref()?.1.sign(&mut packet)?;
        packet[256..].try_into().ok()
    })
}
pub(crate) fn prepare(base:&std::path::Path)->Option<serde_json::Value>{
    if !normal(base,false) || base.read_dir().ok()?.next().is_some(){return None;}
    let image=app_digest()?;
    let mut run=[0;16];
    crate::crypto::random_bytes(&mut run).ok()?;
    if run==[0;16]{return None;}
    let key=Key::new(None)?;
    let mut priv_blob=Secret([0;104]);let mut public=[0;72];
    if !key.export("ECCPRIVATEBLOB",&mut priv_blob.0)|| !key.export("ECCPUBLICBLOB",&mut public){return None;}
    let metadata=[POLICY.as_slice(),run.as_slice(),image.as_slice(),public.as_slice()].concat();
    let sealed=dpapi(&priv_blob.0,&metadata,true)?;
    save(base,"forearm-host.credential",&[metadata,sealed].concat())?;
    save(base,"forearm-host.public",&public)?;
    let proof=serde_json::json!({"state":"HostIdentityPreparedOnly","schema":"nyades-forearm-host-identity/v1",
        "scope":"steamvr_forearm","authorized_for_poses":false,"mapping_present":false,
        "installed":false,"app_sha256":hex(&image),"public_key_sha256":hex(&crate::crypto::sha256(&public).ok()?),
        "host_nonce":hex(&run)});
    save(base,"identity-proof.json",serde_json::to_string_pretty(&proof).ok()?.as_bytes())?;
    Some(proof)
}
#[derive(serde::Serialize,serde::Deserialize)]
pub(crate) struct LocalHost {
    pub(crate) exact_app:[u8;32],
    pub(crate) exact_driver:[u8;32],
    pub(crate) side:u8,
    exact_controller:String,
}
fn exact_file(path:&Path)->Option<[u8;32]>{
    if !normal(path,true){return None;}
    let f=OpenOptions::new().read(true).share_mode(1).custom_flags(0x20_0000).open(path).ok()?;
    let size=f.metadata().ok()?.len();
    if !(1..=16_777_216).contains(&size){return None;}
    let mut b=Vec::new();f.take(size+1).read_to_end(&mut b).ok()?;
    if b.len() as u64!=size{return None;}
    crate::crypto::sha256(&b).ok()
}
pub(crate) fn root()->Option<std::path::PathBuf>{
    let exe=std::env::current_exe().ok()?;
    normal(&exe,true).then(||exe.parent().map(Path::to_owned)).flatten()
}
pub(crate) fn driver_path(dir:&Path)->std::path::PathBuf{
    dir.join("nyades_pulse_forearm/bin/win64/driver_nyades_pulse_forearm.dll")
}
fn stage_local(side:u8,controller:&str)->Option<()>{
    let dir=root()?;
    let p=dir.join("private-policy");
    if !normal(&p,false) || restore(&p.join("forearm-key/forearm-host.credential")).is_none(){return None;}
    let b=std::fs::read(p.join("geometry-key/private-reference.credential")).ok()?;
    if b.len()>8192 || *b.get(8)?!=side{return None;}
    let key=std::fs::read(p.join("forearm-key/forearm-host.public")).ok()?;
    if key.len()!=72 || b.get(61..133)?==key{return None;}
    if controller.is_empty() || controller.len()>64 || !controller.bytes().all(|n|n.is_ascii_alphanumeric() || matches!(n,b'-'|b'_'|b'.'|b':')){return None;}
    let mut scoped=b"nyades-reference-optical-serial/v1\0".to_vec();
    scoped.extend_from_slice(controller.as_bytes());
    if b.get(29..61)?!=crate::crypto::sha256(&scoped).ok()?{return None;}
    let host=LocalHost{side,exact_controller:controller.into(),exact_app:app_digest()?,exact_driver:exact_file(&driver_path(&dir))?};
    let encoded=serde_json::to_vec(&host).ok()?;
    let sealed=dpapi(&encoded,&host.exact_app,true)?;
    save(&p,"unified.forearm-host",&sealed)?;
    Some(())
}
pub(crate) fn local_host()->Option<LocalHost>{
    let dir=root()?;
    let path=dir.join("private-policy/unified.forearm-host");
    if !normal(&path,true){return None;}
    let f=OpenOptions::new().read(true).share_mode(1).custom_flags(0x20_0000).open(path).ok()?;
    let mut b=Vec::new();f.take(8193).read_to_end(&mut b).ok()?;
    if b.len()>8192{return None;}
    let exe=app_digest()?;
    let decoded=dpapi(&b,&exe,false)?;
    let host:LocalHost=serde_json::from_slice(&decoded).ok()?;
    (host.exact_app==exe && exact_file(&driver_path(&dir))?==host.exact_driver && matches!(host.side,1|2)).then_some(host)
}
fn bounded_read(path:&Path,max:u64)->Option<Vec<u8>>{
    if !normal(path,true){return None;}
    let file=OpenOptions::new().read(true).share_mode(1).custom_flags(0x20_0000).open(path).ok()?;
    let mut b=Vec::new();file.take(max+1).read_to_end(&mut b).ok()?;
    ((b.len() as u64)<=max).then_some(b)
}
#[cfg(feature="forearm-bootstrap")]
fn host_peer(pid:u32)->bool{
    root().is_some_and(|p|crate::vr_source::exact_forearm_peer(pid,&driver_path(&p)))
}
#[cfg(not(feature="forearm-bootstrap"))]
fn host_peer(_pid:u32)->bool{false}
pub(crate) fn dynamic_enrollment()->Option<crate::forearm_output::HostEnrollment>{
    use crate::{forearm_space::Context,forearm_witness::BODY};
    let dir=root()?.join("private-policy");
    let dir=root()?.join("private-policy");
    let path=dir.join("forearm-live-witness.bin");
    let witness=bounded_read(&path,(BODY+64) as u64)?;
    let staged=local_host()?;
    let b:&[u8;BODY]=witness.get(..BODY)?.try_into().ok()?;
    let boot=bounded_read(&dir.join("geometry-key/private-reference.credential"),8192)?;
    let public:[u8;72]=boot.get(61..133)?.try_into().ok()?;
    if !verify_witness(&public,b,witness.get(BODY..)?.try_into().ok()?) ||
       b[112..144]!=staged.exact_driver || b[46]!=staged.side{return None;}
    let credential=dir.join("forearm-key/forearm-host.credential");
    let output=bounded_read(&credential,8192)?;

    // Name uses the numeric Windows logon session ID sealed in bootstrap metadata,
    // not the display session name. Existing verifier also checks current SID.

    let session=u32::from_le_bytes(boot.get(9..13)?.try_into().ok()?);
    if session==0{return None;}
    let pipe=format!(r"\\.\pipe\Nyades.Pulse.Forearm.v3.Local.{session}.{}",hex(output.get(8..24)?));
    let cursor=dir.join(format!("consumed-{}.marker",hex(&b[8..24])));
    let context=Context{universe:u64::from_le_bytes(b[72..80].try_into().ok()?),basis_digest:b[80..112].try_into().ok()?,
        side:staged.side,driver_digest:staged.exact_driver};
    Some(crate::forearm_output::HostEnrollment{context,bootstrap_key:public,
        witness:Box::leak(path.into_boxed_path()),cursor:Box::leak(cursor.into_boxed_path()),
        credential:Box::leak(credential.into_boxed_path()),pipe:Box::leak(pipe.into_boxed_str()),
        reference:boot.get(29..61)?.try_into().ok()?,
        endpoint_binding:crate::crypto::sha256(&witness).ok()?,peer:host_peer})
}
pub(crate) fn record_witness(value:&[u8])->Option<()>{
    let root=root()?;
    let host=local_host()?;
    if value.len()!=crate::forearm_witness::BODY+64 || value.get(112..144)?!=host.exact_driver ||
        *value.get(46)?!=host.side{return None;}
    let parent=root.join("private-policy");
    if !normal(&parent,false){return None;}
    let current=parent.join("forearm-live-witness.bin");
    if current.exists() && !normal(&current,true){return None;}
    let mut tag=[0;12];crate::crypto::random_bytes(&mut tag).ok()?;
    let name=format!("forearm-witness-pending-{}.bin",hex(&tag));
    save(&parent,&name,value)?;
    let temp=parent.join(&name);
    let from=wide(temp.to_str()?);
    let to=wide(current.to_str()?);
    // Exact sibling paths only, no SteamVR folders or settings are moved.
    if unsafe{MoveFileExW(from.as_ptr(),to.as_ptr(),1|8)}==0{return None;}
    crate::forearm_output::forget_mapping();
    Some(())
}
#[cfg(not(test))]
pub(crate) fn auto_check(left:bool)->&'static str {
    #[cfg(feature="forearm-bootstrap")]
    if let Some(host)=local_host(){
        if host.side!=if left{1}else{2}{return "This private Forearm package is for the other side.";}
        let Some(dir)=root() else{return "Private Forearm package moved.";};
        let staged=dir.join("private-policy");
        let req=crate::optical_acceptance::Request{
            side:if left{crate::optical_acceptance::Side::Left}else{crate::optical_acceptance::Side::Right},
            serial:host.exact_controller,local_motion:false};
        return match crate::vr_source::acceptance_probe(&req,
            &staged.join("geometry-key/private-reference.credential"),&driver_path(&dir),&hex(&host.exact_driver)){
            Ok(value) if value["signed_forearm_witness_staged"]==true => "Geometry checked. Forearm remains off until Start.",
            Ok(value)=>match value["bootstrap_auto_check"].as_str(){
                Some("PhysicalProbeWindowNotStill")=> "Could not verify still positions; Forearm stays off.",
                Some("SameSerialHeldOutGeometryMismatch")=> "Forearm coordinates did not match; output stays off.",
                Some("ProbeWithdrawalUnproven")=> "Probe withdrawal was not confirmed; output stays off.",
                _=>"No complete Forearm geometry evidence. Output stays off.",
            },
            Err(why)=>why,
        };
    }
    crate::vr_source::forearm_auto_check(left).unwrap_or_else(|e|e)
}
pub(crate) fn cli()->Option<i32>{
    let args:Vec<_>=std::env::args_os().skip(1).collect();
    #[cfg(not(test))]
    if args.first()?==std::ffi::OsStr::new("--forearm-auto-check"){
        if args.len()!=3{return Some(64);}
        let left=match args.get(1)?.to_str()?{"left"=>true,"right"=>false,_=>return Some(64)};
        let out=Path::new(args.get(2)?);
        if out.extension().and_then(|n|n.to_str())!=Some("json") ||
            !out.parent().is_some_and(|p|normal(p,false)){return Some(65);}
        let mut file=match OpenOptions::new().write(true).create_new(true).share_mode(0).open(out){
            Ok(f)=>f,Err(_)=>return Some(65),
        };
        let observed=crate::vr_source::forearm_auto_check(left);
        let value=serde_json::json!({"state":observed.unwrap_or_else(|e|e),"scope":"forearm_passive_auto_check",
          "authorized_for_poses":false,"starts_vr":false,"role_writes":false});
        if file.write_all(value.to_string().as_bytes()).is_err() || file.sync_all().is_err(){return Some(65);}
        return Some(if observed.is_ok(){0}else{69});
    }
    if args.first()?==std::ffi::OsStr::new("--stage-unified-forearm-host"){
        if args.len()!=3{return Some(64);}
        let side=match args.get(1)?.to_str()?{"left"=>1,"right"=>2,_=>return Some(64)};
        return Some(if stage_local(side,args.get(2)?.to_str()?).is_some(){0}else{65});
    }
    if args.first()?==std::ffi::OsStr::new("--check-forearm-host"){
        if args.len()!=2{return Some(64);}
        return Some(if restore(Path::new(args.get(1)?)).is_some(){0}else{65});
    }
    if args.first()?!=std::ffi::OsStr::new("--prepare-forearm-host"){return None;}
    if args.len()!=2{return Some(64);}
    let result=prepare(std::path::Path::new(args.get(1)?));
    match result {
        Some(value)=>{println!("{value}");Some(0)}
        None=>{println!("{}",serde_json::json!({"state":"HostIdentityRefused","installed":false,"authorized_for_poses":false}));Some(65)}
    }
}
