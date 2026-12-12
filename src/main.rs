#![windows_subsystem = "windows"]

mod app;
mod audio;
mod canvas;
mod config;
mod contact;
mod crypto;
mod osc;
mod proto;
mod rules;
mod runtime;
mod studio;
mod theme;
mod ui;
mod wear_layout;
mod watch;
mod win;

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
