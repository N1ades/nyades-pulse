#![windows_subsystem = "windows"]

#![cfg_attr(feature="study",allow(dead_code,unused_imports))]
mod app;
#[cfg(feature="rust-glass-study")]mod rust_layer;
#[cfg(feature="study")]mod study;
#[cfg(feature="study")]#[path="study_audio.rs"]mod audio;
#[cfg(not(feature="study"))]
mod audio;
mod canvas;
mod config;
mod contact;
mod crypto;
mod osc;
mod proto;
mod rules;
#[cfg_attr(feature="study",path="study_runtime.rs")]
mod runtime;
mod studio;
mod theme;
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
fn main() {
    let mut args = std::env::args().skip(1);
    let res = match args.next().as_deref() {
        Some("--background") => app::run(true),
        Some("--audit") => ui::render_audit_bmps(),
        Some("--selftest") => {
            let vid = args.next().unwrap_or_default();
            let aud = args.next().unwrap_or_default();
            watch::run_live_selftest(&vid, &aud)
        }
        None => app::run(false),
        _ => Err("Usage: nyades-pulse [--background | --audit | --selftest <video> <audio>]".into()),
    };
    if let Err(msg) = res {
        app::log_error(&msg);
        std::process::exit(1);
    }
}
