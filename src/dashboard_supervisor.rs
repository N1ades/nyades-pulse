//! Single owned dashboard child. No knowledge of OpenVR or snapshots.
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Phase {
    Off,
    Enabled,
    Closing,
    Ended,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Intent {
    pub(super) serial: u64,
    pub(super) enabled: bool,
}

pub(super) trait ChildControl {
    fn exited(&mut self) -> bool;
    fn close_pipe(&mut self);
    fn kill_owned(&mut self);
}
struct Owned<T> {
    child: T,
    serial: u64,
    closing: Option<Instant>,
    killed: bool,
}
pub(super) struct Supervisor<T> {
    live: Option<Owned<T>>,
    attempted: Option<u64>,
}
impl<T> Default for Supervisor<T> {
    fn default() -> Self {
        Self {
            live: None,
            attempted: None,
        }
    }
}
impl<T: ChildControl> Supervisor<T> {
    pub(super) fn tick(
        &mut self,
        now: Instant,
        intent: Intent,
        start: impl FnOnce() -> Option<T>,
    ) -> Phase {
        if let Some(o) = &mut self.live {
            if o.child.exited() {
                self.live = None;
            } else {
                if (!intent.enabled || intent.serial != o.serial) && o.closing.is_none() {
                    o.closing = Some(now);
                    o.child.close_pipe();
                }
                if let Some(since) = o.closing {
                    if !o.killed
                        && now.saturating_duration_since(since) >= Duration::from_millis(1300)
                    {
                        o.killed = true;
                        o.child.kill_owned();
                    }
                    return Phase::Closing;
                }
                return Phase::Enabled;
            }
        }
        if !intent.enabled {
            return Phase::Off;
        }
        if self.attempted == Some(intent.serial) {
            return Phase::Ended;
        }
        self.attempted = Some(intent.serial);
        self.live = start().map(|child| Owned {
            child,
            serial: intent.serial,
            closing: None,
            killed: false,
        });
        if self.live.is_some() {
            Phase::Enabled
        } else {
            Phase::Ended
        }
    }
}

#[cfg(test)]
#[path = "dashboard_supervisor_tests.rs"]
mod tests;
