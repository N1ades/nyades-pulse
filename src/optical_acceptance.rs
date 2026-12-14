
//! Dedicated private acceptance tooling, never normal Pulse startup.
//! Physical identity is checked before motion can enter the local proof.
#[cfg(all(windows,feature="private-reference-probe",not(test)))]
pub(crate) mod probe;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Side { Left, Right }
impl Side {
    pub(crate) fn is_left(self) -> bool { self == Self::Left }
    pub(crate) fn virtual_serial(self) -> &'static str {
        #[cfg(feature="forearm-bootstrap")]
        return match self { Self::Left => "NYADES-PULSE-FOREARM-L", Self::Right => "NYADES-PULSE-FOREARM-R" };
        #[cfg(not(feature="forearm-bootstrap"))]
        match self { Self::Left => "NYADES-PULSE-REFERENCE-ACCEPT-L", Self::Right => "NYADES-PULSE-REFERENCE-ACCEPT-R" }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Request { pub side: Side, pub serial: String, pub local_motion: bool }
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Command {
    Help, Preflight, Observe(Request),
    #[cfg(feature="private-reference-probe")]
    Prepare(Request,String),
    #[cfg(feature="private-reference-probe")]
    CheckCredential(Request,String),
    #[cfg(feature="private-reference-probe")]
    Probe(Request,String,String,String),
}
pub(crate) fn parse(argv: &[String]) -> Result<Command, ()> {
    let a: Vec<_> = argv.iter().map(String::as_str).collect();
    match a.as_slice() {
        [] | ["--help"] => Ok(Command::Help),
        ["--preflight"] => Ok(Command::Preflight),
        ["--observe", side, serial] | ["--observe", side, serial, "--include-local-motion"] => {
            let side = match *side { "left" => Side::Left, "right" => Side::Right, _ => return Err(()) };
            if serial.is_empty() || serial.len() > 64 || !serial.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b,b'-'|b'_'|b'.'|b':'))
                || serial.to_ascii_uppercase().starts_with("NYADES-PULSE-") { return Err(()); }
            Ok(Command::Observe(Request{side,serial:(*serial).to_owned(),local_motion:a.len()==4}))
        }
        #[cfg(feature="private-reference-probe")]
        ["--prepare-local-reference-trial", side, serial, directory] => {
            let Ok(Command::Observe(r))=parse(&["--observe".into(),(*side).into(),(*serial).into()]) else{return Err(());};
            Ok(Command::Prepare(r,(*directory).into()))
        }
        #[cfg(feature="private-reference-probe")]
        ["--check-local-reference-credential", side, serial, credential] => {
            let Ok(Command::Observe(r))=parse(&["--observe".into(),(*side).into(),(*serial).into()]) else{return Err(());};
            Ok(Command::CheckCredential(r,(*credential).into()))
        }
        #[cfg(feature="private-reference-probe")]
        ["--run-steamvr-only-optical-probe", side, serial, credential, dll, sha]
        | ["--run-steamvr-only-optical-probe", side, serial, credential, dll, sha, "--include-local-motion"] => {
            let Ok(Command::Observe(mut r))=parse(&["--observe".into(),(*side).into(),(*serial).into()]) else{return Err(());};
            r.local_motion=a.len()==7;
            Ok(Command::Probe(r,(*credential).into(),(*dll).into(),(*sha).into()))
        }
        _ => Err(())
    }
}

pub(crate) const CONTROLLER: i32 = 2;
pub(crate) const TRACKER: i32 = 3;
#[derive(Clone, Debug)]
pub(crate) struct Identity {
    pub index: u32,
    pub class: i32,
    pub serial: String,
    pub system: String,
    pub registered_type: String,
    pub connected: bool,
}
impl Identity {
    pub(crate) fn same_device(&self, b: &Self) -> bool {
        self.index == b.index && self.class == b.class && self.serial == b.serial &&
            self.system == b.system && self.registered_type == b.registered_type && self.connected == b.connected
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Issue { RoleUnavailable, ReferenceMissing, ReferenceIdentity, VirtualIdentity }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Selected { pub reference: u32, pub same_hand: u32, pub echo: Option<u32> }
pub(crate) fn select(request: &Request, devices: &[Identity], left: u32, right: u32)
    -> Result<Selected, Issue> {
    if left == right || !(1..64).contains(&left) || !(1..64).contains(&right) {
        return Err(Issue::RoleUnavailable);
    }
    let (other, same) = if request.side.is_left() { (right, left) } else { (left, right) };
    let choose = |serial: &str| {
        let mut rows = devices.iter().filter(|d| d.serial == serial);
        let first = rows.next();
        if rows.next().is_some() { Err(()) } else { Ok(first) }
    };
    let reference = choose(&request.serial).map_err(|()| Issue::ReferenceIdentity)?
        .ok_or(Issue::ReferenceMissing)?;
    let expected=if cfg!(feature="forearm-bootstrap"){same}else{other};
    if reference.index != expected || reference.class != CONTROLLER || reference.system != "lighthouse" ||
        reference.registered_type.is_empty() || reference.registered_type.starts_with("nyades_") ||
        !reference.connected {
        return Err(Issue::ReferenceIdentity);
    }
    if !devices.iter().any(|d| d.index == same && d.class == CONTROLLER && d.connected) {
        return Err(Issue::RoleUnavailable);
    }
    let echo = choose(request.side.virtual_serial()).map_err(|()| Issue::VirtualIdentity)?;
    if echo.is_some_and(|e| e.index == same || e.index == other || e.index == 0 || e.class != TRACKER || e.system != "nyades" ||
        e.registered_type.strip_prefix(if cfg!(feature="forearm-bootstrap"){"nyades_pulse_forearm/"}else{"nyades_pulse_ref_acceptance/"}) != Some(request.side.virtual_serial())) {
        return Err(Issue::VirtualIdentity);
    }
    Ok(Selected { reference:expected,same_hand:same,echo:echo.map(|e|e.index) })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum FrameFault { NoTracking, Identity(Issue), Basis, Origin, Timing }
impl FrameFault {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::NoTracking => "ReferenceOrControllerPoseInvalid",
            Self::Identity(Issue::RoleUnavailable) => "ControllerRolesUnavailable",
            Self::Identity(Issue::ReferenceMissing) => "ReferenceSerialNotFound",
            Self::Identity(Issue::ReferenceIdentity) => "ReferenceWrongPhysicalIdentity",
            Self::Identity(Issue::VirtualIdentity) => "UnexpectedVirtualIdentity",
            Self::Basis => "OriginNotProven",
            Self::Origin => "OriginOrRuntimeChanged",
            Self::Timing => "SnapshotNotBounded",
        }
    }
}

#[derive(Clone, Copy)]
#[cfg_attr(not(test), derive(serde::Serialize))]
pub(crate) struct Pose6 { pub position_m: [f64;3], pub rotation_xyzw: [f64;4] }

#[derive(Clone, Copy)]
#[cfg_attr(not(test), derive(serde::Serialize))]
pub(crate) struct Frame {
    #[cfg_attr(not(test), serde(serialize_with="decimal"))]
    pub read_started_qpc_ns: u64,
    #[cfg_attr(not(test), serde(serialize_with="decimal"))]
    pub read_finished_qpc_ns: u64,
    pub requested_prediction_s: f32,
    pub source_hardware_qpc_ns: Option<u64>,
    #[cfg_attr(not(test), serde(serialize_with="decimal"))]
    pub universe: u64,
    #[cfg_attr(not(test), serde(skip))]
    pub basis_identity: [u32;12],
    pub physical_reference: Pose6,
    pub same_side_controller: Pose6,
    pub head: Pose6,
    pub virtual_echo: Option<Pose6>,
    pub virtual_present: bool,
}
#[cfg(not(test))]
fn decimal<S:serde::Serializer>(x:&u64,s:S)->Result<S::Ok,S::Error>{s.serialize_str(&x.to_string())}
impl Frame {
    pub(crate) fn echo_status(self) -> &'static str {
        if self.virtual_echo.is_some() { "EchoObservedNotPaired" }
        else if self.virtual_present { "VirtualPresentInvalid" }
        else { "VirtualAbsent" }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn args(s:&[&str])->Vec<String>{s.iter().map(|s|(*s).to_string()).collect()}
    fn trial()->Request{Request{side:Side::Right,serial:"LHR-REF".into(),local_motion:false}}
    fn device(i:u32,c:i32,s:&str,t:&str,r:&str)->Identity{
        Identity{index:i,class:c,serial:s.into(),system:t.into(),registered_type:r.into(),connected:true}
    }
    fn rows()->Vec<Identity>{
        vec![device(1,CONTROLLER,"LHR-REF","lighthouse","valve/controller_l"),
             device(2,CONTROLLER,"LHR-GRIP","lighthouse","valve/controller_r"),
             device(5,TRACKER,"LHR-WAIST","lighthouse","htc/vive_tracker"),
             device(9,TRACKER,"NYADES-PULSE-REFERENCE-ACCEPT-R","nyades","nyades_pulse_ref_acceptance/NYADES-PULSE-REFERENCE-ACCEPT-R")]
    }
    #[test] fn no_accidental_or_synthetic_cli() {
        assert_eq!(parse(&[]),Ok(Command::Help));
        assert_eq!(parse(&args(&["--preflight"])),Ok(Command::Preflight));
        assert!(parse(&args(&["--observe","right","LHR-REF"])).is_ok());
        assert_eq!(parse(&args(&["--observe","right","LHR-REF","--include-local-motion"])),
          Ok(Command::Observe(Request{local_motion:true,..trial()})));
        for a in [&["--publish"][..], &["--manual-connect"], &["--observe","right","nyades-pulse-elbow-r"],
                  &["--observe","right","C:\\temp"],&["--observe","right","A","--fake-origin"],
                  &["--preflight","--extra"],&["--observe","RIGHT","A"]] {
            assert!(parse(&args(a)).is_err());
        }
    }
    #[test] fn select_exact_opposite_controller_and_only_owned_echo() {
        let v=rows();
        assert_eq!(select(&trial(),&v,1,2),Ok(Selected{reference:1,same_hand:2,echo:Some(9)}));
        assert_eq!(select(&trial(),&v[..3],1,2),Ok(Selected{reference:1,same_hand:2,echo:None}));
        let left=Request{side:Side::Left,serial:"LHR-GRIP".into(),local_motion:false};
        assert_eq!(select(&left,&v,1,2),Ok(Selected{reference:2,same_hand:1,echo:None}));
    }
    #[test] fn refuse_role_alias_wrong_driver_identity_and_existing_vive() {
        let mut v=rows();
        assert_eq!(select(&trial(),&v,1,1),Err(Issue::RoleUnavailable));
        assert_eq!(select(&trial(),&v,2,1),Err(Issue::ReferenceIdentity));
        for forbidden in ["LHR-GRIP","LHR-WAIST"] {
            let r=Request{serial:forbidden.into(),..trial()};
            assert_eq!(select(&r,&v,1,2),Err(Issue::ReferenceIdentity));
        }
        v[3].registered_type="random_driver/NYADES-PULSE-REFERENCE-ACCEPT-R".into();
        assert_eq!(select(&trial(),&v,1,2),Err(Issue::VirtualIdentity));
        v[3]=rows().remove(3);
        v[0].system="simulated".into();
        assert_eq!(select(&trial(),&v,1,2),Err(Issue::ReferenceIdentity));
        v[0]=rows().remove(0);
        v.push(device(11,CONTROLLER,"LHR-REF","lighthouse","other/alias"));
        assert_eq!(select(&trial(),&v,1,2),Err(Issue::ReferenceIdentity));
    }
}


#[cfg(all(windows,not(test)))]
pub(crate) fn entry() -> i32 {
    use serde_json::json;
    let argv: Vec<_> = std::env::args_os().skip(1).map(|a|a.into_string()).collect::<Result<_,_>>()
        .unwrap_or_else(|_|vec!["--invalid-unicode".into()]);
    let schema="nyades-private-optical-acceptance/v1";
    let safe=|status:&str|json!({
        "schema":schema,"status":status,"source":"physical_reference_only","qualified":false,
        "enrolled":false,"role_writes":false,"start_vr":false,"d3_opened":false,"calibrate_fbt":false,
        "hardware_sample_time_proven":false
    });
    let (result, code)=match parse(&argv) {
        Ok(Command::Help) => (json!({
            "schema":schema,"status":"Help","usage":["--preflight","--observe <left|right> <exact-opposite-controller-serial> [--include-local-motion]"],
            "scope":"read-only; no normal Pulse startup, no motion output"
        }),0),
        Err(()) => (safe("InvalidCommand"),64),
        Ok(Command::Preflight) => {
            let mut r=safe(crate::vr_source::acceptance_preflight());
            r["loaded_openvr"]=json!(false);
            (r,0)
        }
        #[cfg(feature="private-reference-probe")]
        Ok(Command::Prepare(request, directory)) =>
            match probe::prepare(&request,std::path::Path::new(&directory)) {
                Some(value)=>(value,0),
                None=>(safe("PrivateEnrollmentRefused"),65),
            },
        #[cfg(feature="private-reference-probe")]
        Ok(Command::CheckCredential(request,path)) => {
            let ok=probe::Credential::load(&request,std::path::Path::new(&path)).is_some();
            (safe(if ok{"LocalCredentialVerifiedNoMotion"}else{"PrivateCredentialInvalid"}),if ok{0}else{65})
        },
        #[cfg(feature="private-reference-probe")]
        Ok(Command::Probe(request, credential, dll, sha)) => {
            match crate::vr_source::acceptance_probe(&request,std::path::Path::new(&credential),
                std::path::Path::new(&dll),&sha) {
                Ok(value)=>(value,0),
                Err(why)=>(safe(why),69),
            }
        },
        Ok(Command::Observe(request)) => match crate::vr_source::acceptance_observe(&request) {
            Err(why)=>(safe(why),69),
            Ok(samples)=>{
                let mut status=std::collections::BTreeMap::new();
                let mut recorded=Vec::new();
                for s in &samples {
                    match s {
                        Ok(f)=>{
                            *status.entry(f.echo_status()).or_insert(0_u32)+=1;
                            if request.local_motion { recorded.push(*f); }
                        }
                        Err(e)=>{*status.entry(e.label()).or_insert(0_u32)+=1;}
                    }
                }
                let mut r=safe("ObserverOnly");
                r["loaded_openvr"]=json!(true);
                r["counts"]=json!(status);
                r["local_motion_included"]=json!(request.local_motion);
                if request.local_motion {r["local_motion"]=json!(recorded);}
                (r,0)
            }
        },
    };
    println!("{result}");
    code
}
