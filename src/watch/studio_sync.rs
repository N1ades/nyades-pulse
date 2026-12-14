//! Cosmetic changes only. This worker cannot push media, pair, activate a face,
//! or fall back to the full legacy layout rewrite if a check fails.
use super::*;
use crate::studio::layout_auto::{AutoRequest, layout_from_read};

impl WatchControl {
    pub fn try_layout(&self, request: AutoRequest) -> bool {
        !self.stop.load(Ordering::Acquire)
            && !self.cancel_connect.load(Ordering::Acquire)
            && self.tx.send(WatchCmd::AutoLayout(request)).is_ok()
    }
}

pub(super) fn observe(w: &mut ConnectedWatch, video: bool, t: &Tlv) {
    let ids: Vec<_> = if video {
        w.gallery_videos
            .iter()
            .filter(|v| v.kind == 2 && !v.hidden)
            .map(|v| v.mp4.clone())
            .collect()
    } else {
        w.gallery_photos.iter().map(|p| p.name.clone()).collect()
    };
    for name in ids.into_iter().take(32) {
        if let Some((id, l)) = layout_from_read(w, video, Some(&name), t) {
            w.layout_rows.push((video, id, l));
        }
    }
}

impl Session {
    pub(super) fn auto_cosmetic(
        &mut self,
        req: &AutoRequest,
        ctx: &mut Ctx<'_>,
    ) -> Result<String, String> {
        let Some(generation) = ctx
            .snap
            .link
            .connected()
            .filter(|w| req.validate(w))
            .map(|w| w.layout_session)
        else {
            return Err("Layout update canceled".into());
        };
        let mut wrote = false;
        let mut video = false;
        let reply = req.run(|cid, tlv, sliced| {
            if !matches!(cid, 2 | 8 | 9 | 0x0f | 0x10)
                || sliced != matches!(cid, 9 | 0x10)
                || ctx.cancel_connect.load(Ordering::Acquire)
                || ctx.stop.load(Ordering::Acquire)
                || self.reset_link
                || self.negotiating
                || !ctx.snap.link.connected().is_some_and(|w| req.validate(w))
            {
                return Err("Layout target changed".into());
            }
            if cid != 2 {
                video = matches!(cid, 0x0f | 0x10);
            }
            // Don't match a pre-existing, decrypted unsolicited/pending packet.
            self.inbox.retain(|p| p.sid != 0x27 || p.cid != cid);
            self.send(0x27, cid, tlv, true, sliced)?;
            wrote |= sliced;
            let deadline = Instant::now() + Duration::from_secs(if sliced { 8 } else { 6 });
            while Instant::now() < deadline {
                if ctx.cancel_connect.load(Ordering::Acquire)
                    || ctx.stop.load(Ordering::Acquire)
                    || !ctx.snap.link.connected().is_some_and(|w| req.validate(w))
                {
                    return Err("Layout update canceled".into());
                }
                let mut found = None;
                for raw in self.wire_packets()? {
                    let expected = (raw.sid, raw.cid) == (0x27, cid);
                    if expected && (!raw.is_encrypted() || found.is_some()) {
                        return Err("Unexpected layout response".into());
                    }
                    let p = proto::decrypt_packet(raw, self.key.as_deref(), self.link.uses_gcm());
                    if expected {
                        found = Some(p);
                    } else {
                        self.on_unsolicited(p, ctx);
                    }
                }
                if let Some(pkt) = found {
                    return Ok(pkt);
                }
            }
            Err("Watch did not verify layout".into())
        });
        if let Some(w) = ctx
            .snap
            .link
            .connected_mut()
            .filter(|w| w.layout_session == generation)
        {
            w.layout_reply = Some(reply);
            if let Some(rows) = req.readback_rows(reply) {
                // All editable neighbours come from this same verified read. Never
                // transplant a local draft or carry a stale clock across an ACK.
                w.layout_rows.retain(|(is_video, _, _)| *is_video != video);
                for (name, layout) in rows {
                    if video {
                        if let Some(v) = w.gallery_videos.iter_mut().find(|v| v.mp4 == name) {
                            v.style = layout.style;
                            v.pos = layout.pos;
                            v.color.clone_from(&layout.color);
                        }
                        if w.gallery_videos.first().is_some_and(|v| v.mp4 == name) {
                            w.video_layout = layout.clone();
                        }
                        w.video_layout.widgets = layout.widgets;
                    } else {
                        if let Some(p) = w.gallery_photos.iter_mut().find(|p| p.name == name) {
                            p.layout = layout.pos;
                            p.color.clone_from(&layout.color);
                        }
                        if w.gallery_photos.first().is_some_and(|p| p.name == name) {
                            w.gallery_layout = layout.clone();
                        }
                        w.gallery_layout.widgets = layout.widgets;
                    }
                    w.layout_rows.push((video, name, layout));
                }
            } else if wrote {
                w.layout_rows.retain(|(is_video, _, _)| *is_video != video);
            }
        }
        ctx.push();
        if reply.verified() {
            Ok(reply.status().into())
        } else {
            Err(reply.status().into())
        }
    }
}
