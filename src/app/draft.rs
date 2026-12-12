//! Single local design, independent of watch sync and the profile INI.
//! Idle startup/close are read-only. Collapse drag bursts and surface a failed
//! save without busy-looping or making a watch operation retry it.
use crate::studio::ScreenDesign;
use std::time::{Duration, Instant};

pub(super) struct Draft {
    last: ScreenDesign,
    changed: Option<Instant>,
    failed: bool,
}

impl Draft {
    pub(super) fn new(current: &ScreenDesign) -> Self {
        Self {
            last: current.clone(),
            changed: None,
            failed: false,
        }
    }

    pub(super) fn tick(
        &mut self,
        current: &ScreenDesign,
        now: Instant,
        dragging: bool,
        flush: bool,
        persist: impl FnOnce(&ScreenDesign) -> Result<(), String>,
    ) -> Result<(), String> {
        if self.last != *current {
            self.last.clone_from(current);
            self.changed = Some(now);
            self.failed = false;
        }
        let Some(t) = self.changed else { return Ok(()) };
        if !flush
            && (self.failed
                || dragging
                || now.saturating_duration_since(t) < Duration::from_millis(320))
        {
            return Ok(());
        }
        self.failed = true;
        persist(current).map_err(|_| "Could not save your local Studio draft.".to_owned())?;
        self.failed = false;
        self.changed = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn studio_draft_coalesces_drag_and_never_recreates_an_untouched_profile() -> Result<(), String>
    {
        let start = Instant::now();
        let mut d = ScreenDesign::default();
        let mut dirty = Draft::new(&d);
        let mut writes = Vec::new();
        for ms in 0..300u64 {
            dirty.tick(
                &d,
                start + Duration::from_millis(ms),
                false,
                ms == 299,
                |x| {
                    writes.push(x.clone());
                    Ok(())
                },
            )?;
        }
        for i in 1..=99u8 {
            d.bg_dim = i;
            dirty.tick(
                &d,
                start + Duration::from_millis(300 + u64::from(i)),
                true,
                false,
                |x| {
                    writes.push(x.clone());
                    Ok(())
                },
            )?;
        }
        assert!(writes.is_empty());
        for ms in 400..900u64 {
            dirty.tick(&d, start + Duration::from_millis(ms), false, false, |x| {
                writes.push(x.clone());
                Ok(())
            })?;
        }
        assert_eq!(writes.len(), 1);
        assert!(writes[0] == d);
        d.text.text = "Кадр 2".into();
        dirty.tick(&d, start + Duration::from_secs(1), true, true, |x| {
            writes.push(x.clone());
            Ok(())
        })?;
        assert_eq!(writes.len(), 2);
        assert!(writes[1] == d);
        Ok(())
    }
    #[test]
    fn studio_draft_failure_is_not_an_idle_write_loop() {
        let start = Instant::now();
        let mut d = ScreenDesign::default();
        let mut dirty = Draft::new(&d);
        d.text.text = "Only on this PC".to_owned();
        assert!(
            dirty
                .tick(&d, start, false, true, |_| Err("private file name".into()))
                .is_err()
        );
        assert!(
            dirty
                .tick(
                    &d,
                    start + Duration::from_secs(2),
                    false,
                    false,
                    |_| unreachable!()
                )
                .is_ok()
        );
        let mut saved = false;
        assert!(
            dirty
                .tick(&d, start + Duration::from_secs(3), false, true, |_| {
                    saved = true;
                    Ok(())
                })
                .is_ok()
        );
        assert!(saved);
    }
}
