//! Keyboard and pointer capture shared by the custom Windows controls.
use super::{Canvas, InputState, Paint, Rect};

#[derive(Default)]
pub(super) struct Focus {
    targets: Vec<Rect>,
    current: Option<Rect>,
    origin: Option<(f32, f32)>,
    pub(super) by_keyboard: bool,
    pub(super) activate: bool,
    pub(super) delta: i8,
    pub(super) nudge: i8,
    pub(super) endpoint:Option<bool>,
    pub(super) edit_rect: Option<Rect>,
    pub(super) selected: bool,
}

impl Focus {
    pub(super) fn blur(&mut self) {
        self.origin = None;
        self.activate = false;
        self.delta = 0;
        self.nudge = 0;
        self.endpoint=None;
    }
    pub(super) fn cancel(&mut self) {
        self.blur();
        self.current = None;
        self.targets.clear();
        self.edit_rect = None;
    }
    pub(super) fn hit(&self, x: f32, y: f32) -> Option<Rect> {
        self.targets
            .iter()
            .rev()
            .copied()
            .find(|r| r.contains(x, y))
    }
    pub(super) fn focused(&self, r: Rect) -> bool {
        self.by_keyboard && self.current == Some(r)
    }
    pub(super) fn start(&mut self, mut inp: InputState) -> InputState {
        if inp.pressed {
            self.by_keyboard = false;
            self.origin = Some((inp.mx, inp.my));
            self.current = self
                .targets
                .iter()
                .rev()
                .find(|r| r.contains(inp.mx, inp.my))
                .copied();
        }
        if inp.clicked {
            // A release alone, a drag from an adjacent control, or losing focus
            // can never activate an action. Legacy non-button rows need a tap.
            let origin = self.origin.take();
            inp.clicked = origin.is_some_and(|(x, y)| {
                let target = self
                    .targets
                    .iter()
                    .rev()
                    .find(|r| r.contains(inp.mx, inp.my));
                target.map_or_else(
                    || (inp.mx - x).abs() <= 3. && (inp.my - y).abs() <= 3.,
                    |r| r.contains(x, y),
                )
            });
        }
        if self.delta != 0 && !self.targets.is_empty() {
            let count = self.targets.len();
            let index = self.targets.iter().position(|r| Some(*r) == self.current);
            let next = if self.delta > 0 {
                index.map_or(0, |i| (i + 1) % count)
            } else {
                index.map_or(count - 1, |i| (i + count - 1) % count)
            };
            self.current = self.targets.get(next).copied();
            self.by_keyboard = true;
            self.origin = None;
        }
        self.delta = 0;
        if std::mem::take(&mut self.activate)
            && self.by_keyboard
            && let Some(r) = self.current
        {
            inp.mx = r.x + r.w * 0.5;
            inp.my = r.y + r.h * 0.5;
            inp.clicked = true;
            inp.pressed = false;
            inp.down = false;
        }
        inp
    }
    pub(super) fn end(&mut self, cv: &mut Canvas, p: Paint, changed: bool) {
        self.nudge = 0;
        self.endpoint=None;
        if changed {
            self.cancel();
            cv.controls.clear();
            return;
        }
        std::mem::swap(&mut self.targets, &mut cv.controls);
        cv.controls.clear();
        if let Some(r) = self.current {
            if !self.targets.contains(&r) {
                self.current = None;
            } else if self.by_keyboard {
                cv.ring(r.inflate(2.0), r.h.min(32.) * 0.45 + 2., 2., p.fg);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn drag_release_blur_and_bare_release_cannot_trigger_real_buttons() {
        let mut f = Focus::default();
        f.targets.push(Rect::new(220., 120., 160., 38.));
        let press = InputState {
            mx: 240.,
            my: 133.,
            pressed: true,
            clicked: false,
            down: true,
            wheel: 0.,
            now: std::time::Instant::now(),
        };
        let release = InputState {
            clicked: true,
            pressed: false,
            down: false,
            ..press
        };
        assert!(!f.start(release).clicked);
        f.start(InputState { mx: 99., ..press });
        assert!(!f.start(release).clicked);
        f.start(press);
        f.blur();
        assert!(!f.start(release).clicked);
        f.start(press);
        assert!(f.start(release).clicked);
    }
}
