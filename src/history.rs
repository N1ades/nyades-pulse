//! Local watch history. Opening the view never starts a device operation.
use std::sync::{Arc, Mutex, mpsc};

/// These IDs are part of the on-disk format. Do not renumber or reuse them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i64)]
pub enum Metric {
    Bpm = 1,
    Rr = 2,
    RestingHr = 3,
    Spo2 = 4,
    Steps = 5,
    Calories = 6,
    Distance = 7,
    Battery = 8,
    Charging = 9,
    Wearing = 10,
}

impl Metric {
    pub const ALL: [Self; 10] = [
        Self::Bpm,
        Self::Rr,
        Self::RestingHr,
        Self::Spo2,
        Self::Steps,
        Self::Calories,
        Self::Distance,
        Self::Battery,
        Self::Charging,
        Self::Wearing,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Bpm => "Heart rate",
            Self::Rr => "RR interval",
            Self::RestingHr => "Resting HR",
            Self::Spo2 => "SpO2",
            Self::Steps => "Steps",
            Self::Calories => "Calories",
            Self::Distance => "Distance",
            Self::Battery => "Battery",
            Self::Charging => "Charging",
            Self::Wearing => "On wrist",
        }
    }

    pub fn unit(self) -> &'static str {
        match self {
            Self::Bpm | Self::RestingHr => "bpm",
            Self::Rr => "ms",
            Self::Spo2 | Self::Battery => "%",
            Self::Steps => "steps",
            Self::Calories => "kcal",
            Self::Distance => "m",
            Self::Charging | Self::Wearing => "",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cursor {
    time_ms: i64,
    id: i64,
    newer: bool,
}

#[cfg(test)]
impl Cursor {
    pub fn fixture(id: i64) -> Self {
        Self {
            time_ms: 0,
            id,
            newer: false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Row {
    /// Ephemeral grouping key. Only compare within the same result page.
    pub link_group: u32,
    pub id: i64,
    pub received_ms: i64,
    /// Only a timestamp that the watch supplied and Pulse can decode.
    pub measured_ms: Option<i64>,
    pub metric: Metric,
    pub value: i64,
    pub source: &'static str,
    pub quality: Option<u8>,
}

impl Row {
    pub fn display_value(&self) -> String {
        match self.metric {
            Metric::Charging | Metric::Wearing => match self.value {
                1 => "Yes".into(),
                0 => "No".into(),
                _ => "Unknown".into(),
            },
            Metric::Spo2 | Metric::Battery => format!("{}%", self.value),
            _ => format!("{} {}", self.value, self.metric.unit()),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Page {
    /// Newest first. For equal times the later insert comes first.
    pub rows: Vec<Row>,
    pub older: Option<Cursor>,
    pub newer: Option<Cursor>,
}

#[derive(Clone, Debug, Default)]
pub struct Status {
    /// Lower bound for inserts by this process, not the date of the reading.
    pub first_new_id: Option<i64>,
    pub error: Option<String>,
    /// Inserted rows since this process started. Excludes duplicates.
    pub saved: u64,
    pub pending: usize,
    pub dropped: u64,
    pub running: bool,
}

type Reply = Result<Page, String>;

struct Query {
    metric: Option<Metric>,
    since_ms: Option<i64>,
    until_ms: Option<i64>,
    cursor: Option<Cursor>,
    size: usize,
    reply: mpsc::Sender<Reply>,
}

#[derive(Clone)]
struct Reader {
    send: Arc<dyn Fn(Query) -> Result<(), String> + Send + Sync>,
    status: Arc<Mutex<Status>>,
}

// The runtime owns the only writer. A browser can never open a database.
static READER: Mutex<Option<Reader>> = Mutex::new(None);

fn reader() -> Option<Reader> {
    if cfg!(any(test, feature = "study"))
        || crate::config::AUDIT.load(std::sync::atomic::Ordering::Acquire)
    {
        return None;
    }
    READER.lock().ok()?.clone()
}

#[derive(Debug, Default)]
pub struct Browser {
    waiting: Option<mpsc::Receiver<Reply>>,
    ready: Option<Reply>,
    #[cfg(test)]
    fixture: Option<(Reply, Status)>,
}

impl Browser {
    /// A new request supersedes the last request. The range is [since, until)
    /// in UTC epoch milliseconds, by measurement time or else receipt time.
    pub fn request(
        &mut self,
        metric: Option<Metric>,
        since_ms: Option<i64>,
        until_ms: Option<i64>,
        cursor: Option<Cursor>,
        size: usize,
    ) {
        self.waiting = None;
        self.ready = None;
        #[cfg(test)]
        if let Some((result, _)) = &self.fixture {
            self.ready = Some(result.clone());
            return;
        }
        let Some(reader) = reader() else {
            self.ready = Some(Ok(Page::default()));
            return;
        };
        let (reply, result) = mpsc::channel();
        let query = Query {
            metric,
            since_ms,
            until_ms,
            cursor,
            size: size.clamp(1, 200),
            reply,
        };
        match (reader.send)(query) {
            Ok(()) => self.waiting = Some(result),
            Err(error) => self.ready = Some(Err(error)),
        }
    }

    pub fn poll(&mut self) -> Option<Reply> {
        if self.ready.is_some() {
            return self.ready.take();
        }
        let reply = match self.waiting.as_ref()?.try_recv() {
            Ok(reply) => reply,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => Err("History is unavailable.".into()),
        };
        self.waiting = None;
        Some(reply)
    }

    pub fn status(&self) -> Status {
        #[cfg(test)]
        if let Some((_, status)) = &self.fixture {
            return status.clone();
        }
        reader()
            .and_then(|r| r.status.lock().ok().map(|s| s.clone()))
            .unwrap_or_default()
    }

    #[cfg(test)]
    pub fn set_fixture(&mut self, page: Reply, status: Status) {
        self.fixture = Some((page.clone(), status));
        self.waiting = None;
        self.ready = Some(page);
    }
}

#[cfg(all(test, not(feature = "study")))]
mod tests;

pub const ARCHIVE: &str = "Watch history";
pub const PERIODIC: &str = "Interval request";
pub const UNSOLICITED: &str = "Received without request in this session";

#[cfg(not(feature = "study"))]
mod capture;
#[cfg(not(feature = "study"))]
mod db;
#[cfg(not(feature = "study"))]
mod worker;
#[cfg(not(feature = "study"))]
pub(crate) use capture::{Batch, Source};
#[cfg(not(feature = "study"))]
pub(crate) use worker::Recorder;

#[cfg(not(feature = "study"))]
pub fn export_csv(out_path: &std::path::Path) -> Result<usize, String> {
    let db_path = crate::config::data_dir()?.join("history.sqlite3");
    if !db_path.exists() {
        return Err("No local health history database exists yet.".into());
    }
    db::export_history_csv(&db_path, out_path)
}
