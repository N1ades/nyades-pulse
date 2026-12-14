#![cfg_attr(not(feature="private-optical-acceptance"), windows_subsystem="windows")]
#![cfg_attr(feature="private-optical-acceptance",allow(dead_code,unused_variables))]

#![cfg_attr(feature="study",allow(dead_code,unused_imports))]
mod app;
#[cfg(feature="rust-glass-ui")]mod rust_layer;
#[cfg(feature="study")]mod study;
#[cfg(feature="study")]#[path="study_audio.rs"]mod audio;
#[cfg(not(feature="study"))]
mod audio;
mod call;
mod canvas;
mod config;
mod contact;
mod crypto;
mod diagnostics;
mod history;
mod osc;
#[cfg(all(windows,target_arch="x86_64",feature="private-optical-acceptance",not(feature="study")))]
mod optical_acceptance;
mod proto;
#[cfg_attr(feature="study",path="study_runtime.rs")]
mod runtime;
mod studio;
mod theme;
#[cfg(all(feature="arm-calibration",not(feature="study")))]
mod arm;
#[cfg(all(feature="arm-calibration",not(feature="study")))]
mod elbow;
#[cfg(all(windows,target_arch="x86_64",feature="elbow-diagnostic-transport",not(feature="study")))]
mod elbow_diagnostic;
#[cfg(all(windows,target_arch="x86_64",feature="elbow-pose-transport",not(feature="study")))]
mod elbow_pose;
#[cfg(feature="steamvr-forearm")]
mod wrist_tracking;
#[cfg(feature="steamvr-forearm")]
mod forearm_tracking;
#[cfg(feature="steamvr-forearm")]
mod forearm_space;
#[cfg(feature="steamvr-forearm")]
mod forearm_witness;
#[cfg(all(windows,target_arch="x86_64",feature="steamvr-forearm"))]
mod forearm_output;
#[cfg(all(windows,target_arch="x86_64",feature="steamvr-forearm"))]
mod forearm_identity;
#[cfg(all(windows,feature="vr-diagnostic-capture",not(any(test,feature="study"))))]
mod vr_diagnostic_proof;
#[cfg(all(feature="arm-calibration",not(feature="study")))]
mod vr_source;
#[cfg(all(feature="vr-dashboard", not(feature="study")))]
mod vr_dashboard;
mod ui;
mod wear_layout;
#[cfg_attr(feature="study",path="watch/api.rs")]mod watch;
#[cfg_attr(feature="study",path="study_win.rs")]mod win;

#[cfg(feature="study")]
fn main(){
    let mode=std::env::args().nth(1);
    let r=match mode.as_deref(){
        None=>app::run(false),
        Some("--audit")=>app::audit_study(),
        _=>Err("Dry run: only --audit or interactive UI is allowed.".into()),
    };
    if let Err(e)=r{
        if mode.as_deref()==Some("--audit"){
            let _=std::fs::create_dir_all("target/full-audit");
            let _=std::fs::write("target/full-audit/error.txt",e);
        }
        std::process::exit(1)
    }
}
#[cfg(not(feature="study"))]
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
struct Launch {
    background:bool, auto:bool,
    #[cfg(all(windows,target_arch="x86_64",feature="elbow-diagnostic-transport"))]
    elbow_diagnostic:bool,
}

#[cfg(not(feature="study"))]
impl Launch {
    fn parse(flags:impl IntoIterator<Item=impl AsRef<str>>)->Result<Self,String>{
        let mut mode=Self{
            background:false,auto:true,
            #[cfg(all(windows,target_arch="x86_64",feature="elbow-diagnostic-transport"))]
            elbow_diagnostic:false,
        };
        for flag in flags {
            match flag.as_ref() {
                "--manual-connect"=>mode.auto=false,
                "--background"=>mode.background=true,
                #[cfg(all(windows,target_arch="x86_64",feature="elbow-diagnostic-transport"))]
                "--elbow-diagnostic-transport"=>mode.elbow_diagnostic=true,
                _=>return Err("Usage: nyades-pulse [--background] [--manual-connect]".into())
            }
        }
        Ok(mode)
    }

    fn current()->Result<Self,String>{
        static MODE:std::sync::OnceLock<Result<Launch,String>>=std::sync::OnceLock::new();
        MODE.get_or_init(|| Self::parse(std::env::args().skip(1))).clone()
    }
}

#[cfg(all(windows,target_arch="x86_64",feature="private-optical-acceptance",not(any(test,feature="study",feature="forearm-bootstrap"))))]
fn main() { std::process::exit(optical_acceptance::entry()); }

#[cfg(all(not(feature="study"), not(all(windows,target_arch="x86_64",feature="private-optical-acceptance",not(feature="forearm-bootstrap")))))]
fn main() {
    use diagnostics::{Operation as Op, Outcome as Out, Subsystem as Sub, record};
    #[cfg(all(windows,target_arch="x86_64",feature="forearm-bootstrap",not(test)))]
    if std::env::args_os().nth(1).is_some_and(|x|x=="--prepare-local-reference-trial" || x=="--check-local-reference-credential" || x=="--run-steamvr-only-optical-probe" || x=="--preflight"){
        std::process::exit(optical_acceptance::entry());
    }
    #[cfg(all(windows,target_arch="x86_64",feature="steamvr-forearm"))]
    {
        if let Some(code)=forearm_identity::cli(){std::process::exit(code);}
        forearm_output::init();
    }
    #[cfg(all(windows,feature="vr-diagnostic-capture",not(test)))]
    if let Some(code)=vr_diagnostic_proof::early_entry(){std::process::exit(code);}
    #[cfg(all(feature="vr-dashboard",not(test)))]
    if let Some(code)=vr_dashboard::early_entry(){std::process::exit(code);}
    #[cfg(not(test))]
    if std::env::args_os().skip(1).eq([std::ffi::OsStr::new("--save-bug-report")]) {
        app::save_bug_report(0,false);
        return;
    }
    let launch=Launch::current();
    let failure=if launch.is_err(){Op::Launch}else{Op::Shutdown};
    let res=launch.and_then(|mode| app::run(mode.background));
    // A second instance that merely focuses the resident window must
    // never start a second file sink or rotate the resident process's log.
    if let Err(msg) = res {
        record(Sub::App, failure, Out::Failed);
        let _ = diagnostics::flush(std::time::Duration::from_millis(150));
        app::log_error(&msg);
        std::process::exit(1);
    }
}

#[cfg(all(test,not(feature="study")))] mod production_tests;
