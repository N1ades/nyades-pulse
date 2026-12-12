//! Studio event bridge. Rendering, loading and switching drafts are not edits.
use super::*;
use crate::watch::ConnectedWatch;

impl UiState {
    /// An old draft cannot arm a write or carry a confirmation into a new target.
    pub(super) fn observe_layout_scope(&mut self, cw: Option<&ConnectedWatch>) {
        use std::hash::{Hash, Hasher};
        let scope = (self.page == Page::Studio).then(|| {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            self.slot_target.hash(&mut h);
            (self.studio.mode == ScreenMode::Video).hash(&mut h);
            if let Some(w) = cw {
                w.layout_session.hash(&mut h);
                matches!(w.transfer, TransferState::Idle).hash(&mut h);
                for f in w.faces.iter().filter(|f| f.is_current()) {
                    (&f.name, &f.version, f.face_type, f.expand_type).hash(&mut h);
                }
                if self.studio.mode == ScreenMode::Video {
                    for v in &w.gallery_videos {
                        (&v.mp4, v.index, v.kind, v.hidden).hash(&mut h);
                    }
                } else {
                    for p in &w.gallery_photos {
                        (&p.name, p.index).hash(&mut h);
                    }
                }
            }
            h.finish()
        });
        if self.layout_scope != scope {
            self.layout_scope = scope;
            self.cancel_layout();
            if self
                .confirm
                .as_ref()
                .is_some_and(|(key, _)| key.starts_with("sync-all:"))
            {
                self.confirm = None;
            }
            if self.active_edit == Some(EditField::ClockHex) {
                self.active_edit = None;
                self.edit_buf.clear();
                self.focus.selected = false;
            }
        }
    }

    pub(crate) fn cancel_layout(&mut self) {
        if self.layout_auto.next_due().is_some() {
            self.layout_auto.cancel();
        }
    }
    pub(super) fn some_slot(&mut self, cw: Option<&ConnectedWatch>, video: bool, name: &str) {
        self.cancel_layout();
        self.slot_target = cw.map(|w| (w.layout_session, video, name.to_owned()));
        self.studio.mode = if video {
            ScreenMode::Video
        } else {
            ScreenMode::Photo
        };
        self.studio_tab = StudioTab::Clock;
        self.page = Page::Studio;
        if let Some(layout) = self.exact_layout(cw) {
            self.studio.layout = layout;
            self.set_info("Editing this slot. Background preview stays local until a new push.");
        } else {
            self.set_info("Local draft. Auto sync checks the selected slot before each change.");
        }
    }

    pub(super) fn bind_layout(&mut self, w: Option<&ConnectedWatch>) {
        let video = self.studio.mode == ScreenMode::Video;
        if let Some((session, v, id)) = &self.slot_target {
            let target = w.filter(|w| *v == video && w.layout_session == *session);
            self.layout_auto.bind_target(target, video, Some(id));
        } else {
            self.layout_auto.bind(w, video);
        }
    }
    fn exact_layout(&self, w: Option<&ConnectedWatch>) -> Option<WatchFaceLayout> {
        let w = w?;
        let video = self.studio.mode == ScreenMode::Video;
        let slot = if let Some((session, v, id)) = &self.slot_target {
            if *session != w.layout_session || *v != video {
                return None;
            }
            Some(id.as_str())
        } else {
            if if video {
                w.gallery_videos.iter().filter(|v| !v.hidden).count() != 1
            } else {
                w.gallery_photos.len() != 1
            } {
                return None;
            }
            None
        };
        let mut rows = w
            .layout_rows
            .iter()
            .filter(|(v, id, _)| *v == video && slot.is_none_or(|s| s == id));
        let layout = rows.next()?.2.clone();
        rows.next().is_none().then_some(layout)
    }

    pub(super) fn target_number(&self, w: Option<&ConnectedWatch>) -> Option<usize> {
        let id=self.layout_auto.target_name()?;
        let w=w?;
        if self.studio.mode==ScreenMode::Video{
            w.gallery_videos.iter().filter(|v|v.is_custom()).position(|v|v.mp4==id)
        }else{
            w.gallery_photos.iter().position(|v|v.name==id)
        }
    }

    pub(super) fn sync_row(
        &mut self,
        cv: &mut Canvas,
        p: Paint,
        c1: Rect,
        cw: Option<&ConnectedWatch>,
        inp: InputState,
    ) -> UiAction {
        let x = c1.x + 18.;
        let y = c1.y + 449.;
        let on = self.layout_auto.enabled();
        if liquid::selection(
            cv,
            p,
            Rect::new(x, y, 122., 30.),
            if on {
                "Auto sync · On"
            } else {
                "Auto sync · Off"
            },
            on,
            inp,
        ) {
            self.layout_auto.set_enabled(!on);
        }
        let key = format!("sync-all:{:?}:{:?}", self.layout_scope, self.studio.layout);
        if self
            .confirm
            .as_ref()
            .is_some_and(|(k, _)| k.starts_with("sync-all:") && k != &key)
        {
            self.confirm = None;
        }
        let confirm = self.armed(&key, inp.now);
        if draw_btn(
            cv,
            p,
            Rect::new(x + 130., y, 94., 30.),
            if confirm { "Confirm all" } else { "Sync all" },
            false,
            confirm,
            inp,
        ) {
            self.commit_edit();
            self.cancel_layout();
            if cw.is_none_or(|w| !matches!(w.transfer, TransferState::Idle)) {
                self.set_err("Connect an idle watch first.");
            } else if self.arm(
                &key,
                "Sync all slots and activate this face? Click Confirm all within 4 seconds.",
                inp.now,
            ) {
                return UiAction::Watch(WatchCmd::ApplyStudioLayout {
                    is_video: self.studio.mode == ScreenMode::Video,
                    layout: Box::new(self.studio.layout.normalized()),
                });
            }
        }
        if draw_btn(cv,p,Rect::new(x+232.,y,c1.w-268.,30.),
            if self.target_number(cw).is_some(){"Slots"}else{"Choose slot"},self.target_number(cw).is_none(),false,inp){
            self.cancel_layout();
            self.face_tab=if self.studio.mode==ScreenMode::Video{FaceTab::Video}else{FaceTab::Photo};
            self.gallery_scroll=0;
            self.page=Page::Faces;
            return UiAction::None;
        }
        if draw_btn(
            cv,
            p,
            Rect::new(x + 232., c1.y+494., c1.w - 268., 30.),
            "Load",
            false,
            false,
            inp,
        ) {
            self.cancel_layout();
            if let Some(layout) = self.exact_layout(cw) {
                self.studio.layout = layout;
                self.set_ok("Loaded clock and widgets from the last verified gallery read.");
            } else if cfg!(feature = "study") && cw.is_some() {
                if let Some(w) = cw {
                    self.studio.layout = if self.studio.mode == ScreenMode::Video {
                        w.video_layout.clone()
                    } else {
                        w.gallery_layout.clone()
                    };
                }
                self.set_info("Simulation only. Loaded the sample layout.");
            } else {
                self.set_info(
                    "Select a slot on the active watch face with a complete gallery read.",
                );
            }
        }
        let waiting = self.layout_auto.next_due().is_some();
        let message = if waiting {
            format!("{} · Esc to cancel", self.layout_auto.status())
        } else {
            self.layout_auto.status().to_owned()
        };
        cv.text_clip(
            Font::Regular,
            12.,
            Rect::new(x, y + 31., c1.w - 36., 18.),
            p.muted,
            &message,
            false,
        );
        UiAction::None
    }
}
