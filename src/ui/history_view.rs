//! Window on already received rows. Filtering, paging and retrying talk only
//! to the asynchronous database reader. A page is frozen until Refresh.
use super::{Canvas, Font, InputState, Paint, Rect, UiAction, draw_btn, liquid};
use crate::history::{Browser, Cursor, Metric, Page, Row, Status};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const SIZE: usize = 10;
const PERIODS: [&str; 5] = ["1 h", "24 h", "7 days", "30 days", "All time"];
const HOURS: [i64; 5] = [1, 24, 168, 720, 0];

pub(super) fn epoch_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_millis()).ok())
        .unwrap_or_default()
}

fn bounds(period: usize, end: i64) -> (Option<i64>, Option<i64>) {
    let hours = HOURS[period];
    (
        (hours != 0).then(|| end.saturating_sub(hours * 3_600_000)),
        Some(end),
    )
}

#[derive(Default, Debug)]
pub(crate) struct HistoryView {
    reader: Browser,
    // Preserve filters when revisiting, but never silently move a page while
    // someone is reading a row (new inserts are advertised next to Refresh).
    metric: Option<Metric>,
    period: Option<usize>,
    pub(super) picker: bool,
    end: Option<i64>,
    cursor: Option<Cursor>,
    loading: bool,
    page: Page,
    error: Option<String>,
    last_status: Status,
    saved_at_query: u64,
}

impl HistoryView {
    pub(super) fn leave(&mut self) {
        self.end = None;
        self.picker = false;
        self.page = Page::default();
        self.error = None;
        self.loading = false;
        self.cursor = None;
    }

    pub(super) fn open_bpm(&mut self) {
        self.period = Some(4);
        self.metric = Some(Metric::Bpm);
        self.picker = false;
        self.latest();
    }

    fn latest(&mut self) {
        self.end = Some(epoch_ms().saturating_add(1));
        self.saved_at_query = self.reader.status().saved;
        self.query(None);
    }

    fn query(&mut self, cursor: Option<Cursor>) {
        let end = self.end.unwrap_or_else(epoch_ms);
        let (since, until) = bounds(self.period.unwrap_or(1), end);
        self.reader.request(self.metric, since, until, cursor, SIZE);
        self.cursor = cursor;
        self.loading = true;
        self.page = Page::default();
        self.error = None;
    }

    fn collect(&mut self) {
        if self.loading
            && let Some(result) = self.reader.poll()
        {
            self.loading = false;
            match result {
                Ok(page) => self.page = page,
                Err(message) => self.error = Some(message),
            }
        }
        self.last_status = self.reader.status();
    }

    /// The frame loop checks a tiny counter snapshot, not the database.
    pub(crate) fn dirty(&self, elapsed: Duration) -> bool {
        if self.end.is_none() || self.loading {
            return elapsed >= Duration::from_millis(40);
        }
        if elapsed < Duration::from_millis(750) {
            return false;
        }
        let a = &self.last_status;
        let b = self.reader.status();
        a.saved != b.saved
            || a.dropped != b.dropped
            || a.pending != b.pending
            || a.running != b.running
            || a.error != b.error
    }

    pub(super) fn render(
        &mut self,
        cv: &mut Canvas,
        p: Paint,
        inp: InputState,
        expanded: bool,
        lang: crate::i18n::Lang,
    ) -> UiAction {
        if self.end.is_none() {
            self.latest()
        }
        self.collect();
        let top = if expanded { 85. } else { 115. };
        let periods = [
            crate::i18n::tr(lang, PERIODS[0]),
            crate::i18n::tr(lang, PERIODS[1]),
            crate::i18n::tr(lang, PERIODS[2]),
            crate::i18n::tr(lang, PERIODS[3]),
            crate::i18n::tr(lang, PERIODS[4]),
        ];
        if let Some(i) = liquid::segment(
            cv,
            p,
            Rect::new(34., top, 443., 36.),
            &periods,
            self.period.unwrap_or(1),
            inp,
        ) {
            self.period = Some(i);
            self.picker = false;
            self.latest();
        }
        let label = self.metric.map_or(crate::i18n::tr(lang, "All readings"), Metric::label);
        let filter = if self.picker {
            crate::i18n::tr(lang, "Back to readings").to_owned()
        } else {
            format!("{label}   ›")
        };
        if draw_btn(
            cv,
            p,
            Rect::new(493., top, 241., 36.),
            &filter,
            self.metric.is_some(),
            false,
            inp,
        ) {
            self.picker = !self.picker;
        }
        let newer = self.last_status.saved > self.saved_at_query;
        if draw_btn(
            cv,
            p,
            Rect::new(750., top, 196., 36.),
            if self.error.is_some() {
                "Retry"
            } else if newer {
                "Refresh · new readings"
            } else {
                crate::i18n::tr(lang, "Refresh")
            },
            false,
            false,
            inp,
        ) {
            self.picker = false;
            if self.error.is_some() {
                self.query(self.cursor)
            } else {
                self.latest()
            }
        }
        self.collect();
        let y = top + 54.;
        let table = Rect::new(34., y, 912., 555. - y + 28.);
        cv.surface(table, p.panel, p.line);
        if self.picker {
            self.choose(cv, p, inp, y);
        } else if let Some(msg) = self.error.as_ref() {
            empty(cv, p, "Could not read the local database", msg, true);
        } else if self.loading {
            empty(cv, p, "Reading local history…", "", false);
        } else if self.page.rows.is_empty() {
            if let Some(msg) = self.last_status.error.as_ref() {
                empty(cv, p, "History is unavailable", msg, true);
            } else if self.metric.is_some() || self.period.unwrap_or(1) != 4 {
                empty(
                    cv,
                    p,
                    "No readings in this view",
                    "Try All time or select a different reading.",
                    false,
                );
            } else {
                empty(
                    cv,
                    p,
                    "No readings saved yet",
                    "History starts when this PC receives data from the watch.",
                    false,
                );
            }
        } else {
            self.rows(cv, p, y, expanded);
        }

        let (msg, ink) = self.summary(p);
        cv.text_clip(
            Font::Regular,
            13.,
            Rect::new(32., 590., 568., 29.),
            ink,
            &msg,
            false,
        );
        cv.text_clip(
            Font::Regular,
            12.5,
            Rect::new(32., 618., 568., 28.),
            p.muted,
            "Local database · No automatic deletion · Newest first",
            false,
        );
        let can_page = !self.picker && !self.loading && self.error.is_none();
        let mut requested = None;
        for (x, label, key) in [
            (618., "Newer", self.page.newer),
            (790., "Older", self.page.older),
        ] {
            let r = Rect::new(x, 600., 156., 38.);
            if can_page && let Some(cursor) = key {
                if draw_btn(cv, p, r, label, false, false, inp) {
                    requested = Some(cursor)
                }
            } else {
                liquid::muted_button(cv, p, r, label);
            }
        }
        if let Some(cursor) = requested {
            self.query(Some(cursor));
        }
        UiAction::None
    }

    fn choose(&mut self, cv: &mut Canvas, p: Paint, inp: InputState, y: f32) {
        cv.text(Font::Semibold, 17., 54., y + 21., p.fg, "Show readings for");
        for (i, key) in std::iter::once(None)
            .chain(Metric::ALL.into_iter().map(Some))
            .enumerate()
        {
            let col = (i % 3) as f32;
            let row = (i / 3) as f32;
            let r = Rect::new(54. + 296. * col, y + 63. + 78. * row, 280., 53.);
            if draw_btn(
                cv,
                p,
                r,
                key.map_or("All readings", Metric::label),
                key == self.metric,
                false,
                inp,
            ) {
                self.metric = key;
                self.picker = false;
                self.latest();
            }
        }
    }

    fn summary(&self, p: Paint) -> (String, u32) {
        let s = &self.last_status;
        if let Some(msg) = &s.error {
            return (format!("Local recording: {msg}"), p.err);
        }
        if s.dropped > 0 {
            return (
                format!("{} saved this session · {} not saved", s.saved, s.dropped),
                p.warn,
            );
        }
        if !s.running {
            let msg = if cfg!(feature = "study") {
                "Simulation · Recording disabled"
            } else {
                "Local recording is not running"
            };
            return (msg.to_string(), p.muted);
        }
        (
            format!("{} saved this session · {} pending", s.saved, s.pending),
            p.fg,
        )
    }

    fn rows(&self, cv: &mut Canvas, p: Paint, y: f32, expanded: bool) {
        let cols = [
            (50., 194.),
            (246., 110.),
            (358., 132.),
            (492., 124.),
            (618., 211.),
            (831., 108.),
        ];
        for ((x, w), label) in cols.into_iter().zip([
            "Local time",
            "Timestamp",
            "Reading",
            "Value",
            "Source",
            "Quality",
        ]) {
            cv.text_clip(
                Font::Semibold,
                12.5,
                Rect::new(x, y + 5., w, 30.),
                p.muted,
                label,
                false,
            );
        }
        let pitch = if expanded { 39.2 } else { 36. };
        for (i, r) in self.page.rows.iter().take(SIZE).enumerate() {
            let yy = y + 40. + i as f32 * pitch;
            cv.fill(
                Rect::new(52., yy, 876., 1.),
                p.fg,
                if i == 0 { 52 } else { 22 },
            );
            let (time, kind) = stamp(r);
            let q = match (r.metric, r.quality) {
                (Metric::Bpm, Some(q)) => format!("Cred. {q}"),
                (Metric::Rr, Some(q)) => format!("SQI {q}"),
                _ => "·".to_owned(),
            };
            let source = if r.source == crate::history::UNSOLICITED {
                "No request in that session"
            } else {
                r.source
            };
            let value = r.display_value();
            for (j, ((x, w), label)) in cols
                .into_iter()
                .zip([time.as_str(), kind, r.metric.label(), &value, source, &q])
                .enumerate()
            {
                cv.text_clip(
                    if j == 3 {
                        Font::Semibold
                    } else {
                        Font::Regular
                    },
                    if j == 4 { 12. } else { 13.5 },
                    Rect::new(x, yy, w, pitch),
                    if j == 1 || j == 5 { p.muted } else { p.fg },
                    label,
                    false,
                );
            }
        }
    }
}

fn empty(cv: &mut Canvas, p: Paint, title: &str, detail: &str, failed: bool) {
    cv.text_clip(
        Font::Semibold,
        19.,
        Rect::new(60., 307., 860., 38.),
        if failed { p.err } else { p.fg },
        title,
        true,
    );
    cv.text_clip(
        Font::Regular,
        14.,
        Rect::new(60., 347., 860., 33.),
        p.muted,
        detail,
        true,
    );
}

fn stamp(row: &Row) -> (String, &'static str) {
    let (ms, kind) = row
        .measured_ms
        .map_or((row.received_ms, "Received"), |ms| (ms, "Measured"));
    (
        local_time(ms).unwrap_or_else(|| "Time unavailable".into()),
        kind,
    )
}

// Windows converts the UTC instant with the local zone's historical rules,
// not today's offset. Neither timestamp is inferred from packet order.
pub(super) fn local_time(ms: i64) -> Option<String> {
    #[repr(C)]
    struct FileTime {
        low: u32,
        high: u32,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn FileTimeToSystemTime(ft: *const FileTime, utc: *mut [u16; 8]) -> i32;
        fn SystemTimeToTzSpecificLocalTimeEx(
            zone: *const std::ffi::c_void,
            utc: *const [u16; 8],
            local: *mut [u16; 8],
        ) -> i32;
    }
    let ticks = u64::try_from(ms.checked_add(11_644_473_600_000)?)
        .ok()?
        .checked_mul(10_000)?;
    let ft = FileTime {
        low: ticks as u32,
        high: (ticks >> 32) as u32,
    };
    let mut utc = [0u16; 8];
    let mut local = [0u16; 8];
    // SAFETY: FILETIME is two little-endian DWORDs. SYSTEMTIME contains
    // exactly eight adjacent WORDs. Null selects the machine's time zone.
    unsafe {
        if FileTimeToSystemTime(&raw const ft, &raw mut utc) == 0
            || SystemTimeToTzSpecificLocalTimeEx(std::ptr::null(), &raw const utc, &raw mut local)
                == 0
        {
            return None;
        }
    }
    let [year, month, _, day, h, m, s, millis] = local;
    Some(format!(
        "{year:04}-{month:02}-{day:02}  {h:02}:{m:02}:{s:02}.{millis:03}"
    ))
}

#[cfg(test)]
impl HistoryView {
    pub(crate) fn fixture(&mut self, case: &str) {
        use crate::history::Metric::*;
        let s = Status {
            running: true,
            saved: 314_159,
            pending: 2,
            ..Status::default()
        };
        let rows = [
            (Bpm, 77, "Live HR", Some(98)),
            (Rr, 814, "Live RR", Some(81)),
            (Bpm, 74, "Received without request in this session", None),
            (RestingHr, 58, "Watch history", None),
            (Steps, 10523, "Activity total", None),
            (Distance, 7260, "Activity total", None),
            (Bpm, 76, crate::history::PERIODIC, Some(99)),
            (Bpm, 82, "Watch history", None),
            (Wearing, 1, "Watch status", None),
            (Bpm, 72, "From RR", None),
        ]
        .into_iter()
        .enumerate()
        .map(|(i, (metric, value, source, quality))| Row {
            id: 314_159 - i as i64,
            link_group: 1,
            received_ms: 1_787_473_542_523 - i as i64 * 4_719,
            measured_ms: (source == "Watch history")
                .then_some(1_787_473_542_523 - i as i64 * 4_719 - 1000),
            metric,
            value,
            source,
            quality,
        })
        .collect();
        let data = Page {
            rows,
            older: Some(Cursor::fixture(8)),
            newer: None,
        };
        let item = match case {
            "empty" => Ok(Page::default()),
            "error" => Err("The local history file is not readable. Check folder access.".into()),
            _ => Ok(data),
        };
        self.reader.set_fixture(item, s);
        self.picker = case == "picker";
        self.period = Some(4);
        self.latest();
    }

    pub(crate) fn probe(&self) -> (usize, Option<Metric>, Option<Cursor>, bool, usize) {
        (
            self.period.unwrap_or(1),
            self.metric,
            self.cursor,
            self.error.is_some(),
            self.page.rows.len(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_panel_window_does_not_move_while_paging() {
        let mut v = HistoryView::default();
        let mut page = Page::default();
        page.older = Some(Cursor::fixture(73));
        v.reader.set_fixture(Ok(page), Status::default());
        v.latest();
        v.collect();
        let end = v.end.unwrap();
        v.query(v.page.older);
        assert_eq!(v.cursor, Some(Cursor::fixture(73)));
        assert_eq!(v.end, Some(end));
        assert_eq!(bounds(0, end), (Some(end - 3_600_000), Some(end)));
        assert_eq!(bounds(1, end), (Some(end - 86_400_000), Some(end)));
        assert_eq!(bounds(2, end), (Some(end - 7 * 86_400_000), Some(end)));
        assert_eq!(bounds(3, end), (Some(end - 30 * 86_400_000), Some(end)));
        assert_eq!(bounds(4, end), (None, Some(end)));
        v.reader
            .set_fixture(Err("Local file unavailable".into()), Status::default());
        v.collect();
        assert_eq!(v.error.as_deref(), Some("Local file unavailable"));
        assert!(!v.loading);
        v.leave();
        assert!(v.end.is_none() && v.cursor.is_none());
    }
    #[test]
    fn history_panel_never_labels_reception_as_measurement() {
        let mut row = Row {
            id: 2,
            link_group: 1,
            received_ms: 1_735_689_600_031,
            measured_ms: None,
            metric: Metric::Bpm,
            value: 77,
            quality: None,
            source: "Live HR",
        };
        assert_eq!(stamp(&row).1, "Received");
        assert!(stamp(&row).0.ends_with(".031"));
        row.measured_ms = Some(row.received_ms - 502);
        assert_eq!(stamp(&row).1, "Measured");
        assert!(stamp(&row).0.ends_with(".529"));
        assert!(local_time(i64::MAX).is_none());
        assert!(local_time(i64::MIN).is_none());
    }
}
