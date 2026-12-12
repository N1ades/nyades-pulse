//! In-memory route model; production MMDevice code is not linked in study.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Speaker,
    Mic,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Route {
    #[default]
    Missing,
    Multiple,
    Unavailable,
    Ready {
        id: String,
        enabled: bool,
    },
}
impl Route {
    pub fn intent(&self) -> Option<bool> {
        if let Self::Ready { enabled, .. } = self {
            Some(!enabled)
        } else {
            None
        }
    }
    pub fn label(&self) -> &'static str {
        match self {
            Self::Missing => "Not present",
            Self::Multiple => "Multiple endpoints",
            Self::Unavailable => "Not available",
            Self::Ready { enabled: true, .. } => "On",
            Self::Ready { enabled: false, .. } => "Off",
        }
    }
}
#[derive(Default, Debug)]
pub struct Routes {
    speaker: Route,
    mic: Route,
}
impl Routes {
    pub fn get(&self, dir: Direction) -> &Route {
        match dir {
            Direction::Speaker => &self.speaker,
            Direction::Mic => &self.mic,
        }
    }
}
#[derive(Default)]
pub struct Panel {
    pub routes: Routes,
    pub note: String,
    pending: Option<(std::time::Instant, Option<Direction>)>,
    connected: bool,
}
impl Panel {
    pub fn sync(&mut self, connected: Option<&str>) {
        if connected.is_none() {
            *self = Self::default();
            return;
        }
        if !self.connected {
            self.connected = true;
            self.routes = Routes {
                speaker: Route::Ready {
                    id: "demo-out".into(),
                    enabled: true,
                },
                mic: Route::Ready {
                    id: "demo-in".into(),
                    enabled: false,
                },
            };
            self.note = "Simulation: no Windows audio endpoint changes.".into();
        }
        if self
            .pending
            .as_ref()
            .is_some_and(|(t, _)| t.elapsed().as_millis() > 250)
        {
            if let Some((_, Some(d))) = self.pending.take() {
                let r = match d {
                    Direction::Speaker => &mut self.routes.speaker,
                    Direction::Mic => &mut self.routes.mic,
                };
                if let Route::Ready { enabled, .. } = r {
                    *enabled = !*enabled;
                }
            }
            self.note = "Simulated audio routing only. PC devices unchanged.".into();
        }
    }
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }
    pub fn run(&mut self, d: Option<Direction>) {
        if self.connected && !self.busy() {
            self.pending = Some((std::time::Instant::now(), d));
        }
    }
}
