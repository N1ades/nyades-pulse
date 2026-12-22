#![windows_subsystem = "windows"]
#![cfg_attr(feature="study",allow(dead_code,unused_imports))]
mod app;
#[cfg(feature="rust-glass-ui")]mod rust_layer;
#[cfg(feature="study")]mod study;
#[cfg(feature="study")]#[path="study_audio.rs"]mod audio;
#[cfg(not(feature="study"))]
mod audio;
mod ble_hr;
mod bt_health;
mod call;
mod canvas;
mod config;
mod contact;
mod crypto;
mod diagnostics;
mod ffmpeg_setup;
mod gesture;
mod history;
mod i18n;
mod mini_widget;
mod osc;
mod phone_bridge;
mod proto;
#[cfg_attr(feature="study",path="study_runtime.rs")]
mod runtime;
mod studio;
mod theme;
mod ui;
mod updater;
mod vrcfury;
#[cfg(not(feature="study"))]
mod vr_tracker;
mod wear_layout;
#[cfg_attr(feature="study",path="watch/api.rs")]mod watch;
#[cfg_attr(feature="study",path="study_win.rs")]mod win;

#[cfg(feature="study")]
fn main(){
    let mode=std::env::args().nth(1);
    let r=match mode.as_deref(){
        None=>app::run(false, None),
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
#[derive(Clone,Debug,Eq,PartialEq)]
struct Launch {
    background:bool, auto:bool, health_stage:Option<std::path::PathBuf>,
}

#[cfg(not(feature="study"))]
impl Launch {
    fn parse(flags:impl IntoIterator<Item=impl AsRef<str>>)->Result<Self,String>{
        let mut mode=Self{
            background:false,auto:true,health_stage:None,
        };
        let mut iter = flags.into_iter();
        while let Some(flag) = iter.next() {
            match flag.as_ref() {
                "--manual-connect"=>mode.auto=false,
                "--background"=>mode.background=true,
                "--pulse-update-health"=>{
                    if mode.health_stage.is_some() {
                        return Err("Duplicate --pulse-update-health argument".into());
                    }
                    let stage = iter
                        .next()
                        .ok_or_else(|| "Missing --pulse-update-health stage".to_string())?;
                    if stage.as_ref().is_empty() {
                        return Err("Empty --pulse-update-health stage".into());
                    }
                    mode.health_stage = Some(std::path::PathBuf::from(stage.as_ref()));
                }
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

#[cfg(not(feature="study"))]
fn main() {
    use diagnostics::{Operation as Op, Outcome as Out, Subsystem as Sub, record};
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--pulse-update-identity") {
        std::process::exit(i32::from(!updater::policy::identity(&args)));
    }
    if args.get(1).map(String::as_str) == Some("--apply-pulse-update") {
        if let Err(msg) = updater::install::apply_cli(&args) {
            app::log_error(&msg);
            std::process::exit(1);
        }
        return;
    }
    let launch=Launch::current();
    let failure=if launch.is_err(){Op::Launch}else{Op::Shutdown};
    let res=launch.and_then(|mode| {
        let stage = match mode.health_stage {
            Some(ref raw) => Some(updater::install::validate_health_stage(raw)?),
            None => None,
        };
        app::run(mode.background, stage)
    });
    if let Err(msg) = res {
        record(Sub::App, failure, Out::Failed);
        let _ = diagnostics::flush(std::time::Duration::from_millis(150));
        app::log_error(&msg);
        std::process::exit(1);
    }
}

#[cfg(all(test,not(feature="study")))] mod production_tests;
