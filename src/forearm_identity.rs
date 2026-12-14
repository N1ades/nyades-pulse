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
