//! A message wake is not a request to repaint. Skip unchanged visible data;
//! never suppress an input, changed watch identity or a final animation tick.
use super::{Duration, InputState, Instant, UiState};
use crate::{
    runtime::AppSnapshot,
    ui::{Overlay, Page},
};

#[derive(Default)]
pub(super) struct Frames {
    last: Option<AppSnapshot>,
    page: Option<(Page, Overlay)>,
    size: (usize, usize),
    hover: Option<(i32, i32)>,
    motion_busy: bool,
    audio_busy: bool,
    updater_seq: u64,
    at: Option<Instant>,
}
impl Frames {
    pub(super) fn should_paint(
        &mut self,
        ui: &UiState,
        snap: &AppSnapshot,
        input: InputState,
        size: (usize, usize),
        dirty: bool,
    ) -> bool {
        let page = (ui.page, ui.overlay);
        let hit = ui.pointer_target(input);
        // A terminal transition can happen inside the previous paint, or
        // synchronously on blur. Settle once even over the same hover target.
        let motion_busy = ui.page == Page::Motion && ui.motion.dirty();
        let audio_busy = ui.audio_busy();
        let now = input.now;
        let before = self.at.unwrap_or(now);
        let elapsed = now.saturating_duration_since(before);
        let expired = ui
            .confirm
            .as_ref()
            .is_some_and(|(_, due)| before < *due && *due <= now);
        let changed = audio_busy
            || self.audio_busy
            || ui.updater.seq != self.updater_seq
            || self.last.as_ref().is_none_or(|old| {
            if old.watch != snap.watch || old.notice_seq != snap.notice_seq {
                return true;
            }
            match ui.page {
                Page::Contacts => {
                    let prev = &old.feedback;
                    let curr = &snap.feedback;
                    let stale = curr.observed.is_some_and(|(_, _, at)| {
                        let due = at + Duration::from_secs(8);
                        before < due && due <= now
                    });
                    stale
                        || prev.status != curr.status
                        || prev.observed != curr.observed
                        || prev.cooldown_ms.div_ceil(100) != curr.cooldown_ms.div_ceil(100)
                }
                Page::Studio => ui.studio_player.due.is_some_and(|due|now>=due)
                    ||ui.layout_auto.next_due().is_some_and(|due|now>=due),
                Page::Faces=>ui.face_tab==crate::ui::FaceTab::Video&&ui.thumbs.dirty(now),
                Page::Media => elapsed >= Duration::from_millis(180),
                Page::History => ui.history.dirty(elapsed),
                Page::Motion => old.tracker != snap.tracker || motion_busy || self.motion_busy,
                Page::Device => {
                    ui.connection_busy()
                        && !ui.settings.theme.reduce_motion
                        && elapsed >= Duration::from_millis(80)
                }
                Page::Pulse => old.hr != snap.hr || (ui.history_chart_active() && ui.timeline.dirty(now)),
                _ => {
                    old.hr != snap.hr
                        || old.vrchat_running != snap.vrchat_running
                        || old.legacy_error != snap.legacy_error
                        || old.pkt_per_sec != snap.pkt_per_sec
                        || old.channels != snap.channels
                }
            }
        });
        if !dirty
            && !input.pressed
            && !input.clicked
            && input.wheel == 0.
            && self.size == size
            && self.page == Some(page)
            && !changed
            && !expired
            && self.hover == hit
            && !ui.animating()
        {
            return false;
        }
        self.size = size;
        self.hover = hit;
        self.motion_busy = motion_busy;
        self.audio_busy = audio_busy;
        self.updater_seq = ui.updater.seq;
        self.last = Some(snap.clone());
        self.page = Some(page);
        self.at = Some(now);
        true
    }
    pub(super) fn wait_for(ui: &UiState) -> Duration {
        let regular=Duration::from_millis(if ui.animating() {
            8
        } else if ui.page == Page::Contacts {
            50
        } else {
            80
        });
        if ui.page==Page::Studio&&let Some(due)=ui.studio_player.due.into_iter().chain(ui.layout_auto.next_due()).min(){
            return regular.min(due.saturating_duration_since(Instant::now()));
        }
        regular
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn idle_stops_but_keyboard_sensor_and_hold_expiry_repaint() {
        let mut f = Frames::default();
        let mut ui = UiState::new(Default::default(), false);
        let mut snap = AppSnapshot::default();
        let t = Instant::now();
        let mut inp = InputState {
            mx: -10.,
            my: -10.,
            down: false,
            pressed: false,
            clicked: false,
            wheel: 0.,
            now: t,
        };
        let size = (1470, 1050);
        assert!(f.should_paint(&ui, &snap, inp, size, false));
        for n in 1..120 {
            inp.now = t + Duration::from_millis(n * 16);
            assert!(!f.should_paint(&ui, &snap, inp, size, false));
        }
        assert!(f.should_paint(&ui, &snap, inp, size, true));
        ui.page = Page::Contacts;
        assert!(f.should_paint(&ui, &snap, inp, size, false));
        snap.feedback.observed = Some((1, 1., inp.now));
        assert!(f.should_paint(&ui, &snap, inp, size, false));
        inp.now += Duration::from_secs(8);
        assert!(f.should_paint(&ui, &snap, inp, size, false));
        assert!(!f.should_paint(&ui, &snap, inp, size, false));
        snap.feedback.cooldown_ms = 1;
        assert!(f.should_paint(&ui, &snap, inp, size, false));
        snap.feedback.cooldown_ms = 0;
        assert!(f.should_paint(&ui, &snap, inp, size, false));
        assert!(f.should_paint(&ui, &snap, inp, (980, 700), false));
    }
}
