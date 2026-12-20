//! No clock, Bluetooth, audio routing, UDP, OSCQuery or configuration services.
#[path = "runtime/view.rs"]
mod view;
use crate::{config::Settings, study::Study, watch::WatchCmd};
use std::sync::{Arc, Mutex, MutexGuard};
pub use view::*;

pub struct Runtime(Mutex<Study>);
impl Runtime {
    fn guard(&self) -> MutexGuard<'_, Study> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    pub fn start(settings: Settings, _: Arc<dyn Fn() + Send + Sync>) -> Arc<Self> {
        Arc::new(Self(Mutex::new(Study::new(settings))))
    }
    pub fn shutdown(&self) {}
    pub fn cycle(&self) {
        self.guard().cycle();
    }
    pub fn settings(&self) -> Settings {
        self.guard().settings()
    }
    pub fn update_settings(&self, s: Settings) {
        self.guard().update_settings(s);
    }
    pub fn snapshot(&self) -> AppSnapshot {
        self.guard().snapshot()
    }
    pub fn watch_cmd(&self, cmd: WatchCmd) {
        self.guard().watch_cmd(cmd);
    }
    pub fn ble_cmd(&self, _cmd: crate::ble_hr::BleCmd) {}
    pub fn reset_stats(&self) {
        self.guard().reset_stats();
    }
    pub fn test_touch(&self, zone: usize, _session: u64) -> Result<(), String> {
        self.guard().test_touch(zone)
    }
    pub fn zero_tracker_watch(&self) {}
    pub fn start_tracker_tpose(&self) {}
    pub fn install_vr_driver(&self) -> Result<String, String> {
        Ok("Simulation · driver not installed.".into())
    }
}
