//! Single owner, bounded admission. No SQLite work runs on the watch or UI thread.
use super::{Batch, Query, READER, Reader, Status, db::Store};
use crate::diagnostics::{Operation, Outcome, Subsystem, record as diagnose};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const QUEUE_LIMIT: usize = 1024;
const MAX_PENDING_ROWS: usize = 65_536;
const BATCH_ROWS: usize = 256;
const WRITE_DELAY: Duration = Duration::from_millis(250);
const RETRY_DELAY: Duration = Duration::from_secs(2);

enum Action {
    Record(Batch),
    Read(Query),
    Finish,
}

pub(crate) struct Recorder {
    sender: Mutex<Option<mpsc::SyncSender<Action>>>,
    worker: Mutex<Option<JoinHandle<()>>>,
    status: Arc<Mutex<Status>>,
}

impl Recorder {
    /// Tests and visual audits never resolve or open a personal folder.
    pub(crate) fn start() -> Self {
        if cfg!(test) || crate::config::AUDIT.load(std::sync::atomic::Ordering::Acquire) {
            return Self::disabled(None);
        }
        let result =
            crate::config::data_dir().and_then(|dir| Self::open(dir.join("history.sqlite3")));
        diagnose(Subsystem::History, Operation::Start,
            if result.is_ok() { Outcome::Started } else { Outcome::Unavailable });
        let recorder = result.unwrap_or_else(|error| Self::disabled(Some(error)));
        if let Ok(mut service) = READER.lock() {
            *service = Some(recorder.reader());
        }
        recorder
    }

    fn disabled(error: Option<String>) -> Self {
        Self {
            sender: Mutex::new(None),
            worker: Mutex::new(None),
            status: Arc::new(Mutex::new(Status {
                error,
                ..Status::default()
            })),
        }
    }

    pub(super) fn open(path: PathBuf) -> Result<Self, String> {
        let (sender, rx) = mpsc::sync_channel(QUEUE_LIMIT);
        let status = Arc::new(Mutex::new(Status {
            running: true,
            ..Status::default()
        }));
        let output = Arc::clone(&status);
        let worker = thread::Builder::new()
            .name("watch-history".into())
            .spawn(move || consume(path, rx, &output))
            .map_err(|_| "Could not start the history writer.".to_owned())?;
        Ok(Self {
            sender: Mutex::new(Some(sender)),
            worker: Mutex::new(Some(worker)),
            status,
        })
    }

    pub(super) fn reader(&self) -> Reader {
        let tx = self.sender.lock().ok().and_then(|s| s.clone());
        Reader {
            status: Arc::clone(&self.status),
            send: Arc::new(move |query| {
                let Some(tx) = tx.as_ref() else {
                    diagnose(Subsystem::History, Operation::Query, Outcome::Unavailable);
                    return Err("History is unavailable.".to_owned());
                };
                tx.try_send(Action::Read(query)).map_err(|e| match e {
                    mpsc::TrySendError::Full(_) => {
                        diagnose(Subsystem::History, Operation::Query, Outcome::Busy);
                        "History is busy. Try again.".to_owned()
                    }
                    mpsc::TrySendError::Disconnected(_) => {
                        diagnose(Subsystem::History, Operation::Query, Outcome::Disconnected);
                        "History is unavailable.".to_owned()
                    }
                })
            }),
        }
    }

    pub(crate) fn record(&self, batch: Batch) {
        let count = batch.rows.len();
        if count == 0 {
            return;
        }
        let Ok(sender) = self.sender.lock() else {
            return;
        };
        let Some(tx) = sender.as_ref() else { return };
        let Ok(mut status) = self.status.lock() else {
            return;
        };
        if status.pending.saturating_add(count) > MAX_PENDING_ROWS
            || tx.try_send(Action::Record(batch)).is_err()
        {
            if status.dropped == 0 {
                diagnose(Subsystem::History, Operation::Write, Outcome::Busy);
            }
            status.dropped = status.dropped.saturating_add(count as u64);
            status.error.get_or_insert_with(|| {
                "History queue is full. Some readings were not saved.".into()
            });
            return;
        }
        status.pending += count;
    }

    pub(crate) fn shutdown(&self) {
        if let Ok(mut slot) = READER.lock()
            && slot
                .as_ref()
                .is_some_and(|s| Arc::ptr_eq(&s.status, &self.status))
        {
            *slot = None;
        }
        if let Ok(mut sender) = self.sender.lock()
            && let Some(tx) = sender.take()
        {
            let _ = tx.send(Action::Finish);
        }
        if let Ok(mut worker) = self.worker.lock()
            && let Some(join) = worker.take()
        {
            let _ = join.join();
        }
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.shutdown();
    }
}

struct Writer<'a> {
    path: PathBuf,
    db: Option<Store>,
    status: &'a Mutex<Status>,
    pending: Vec<Batch>,
    rows: usize,
    retry: Option<Instant>,
    deadline: Option<Instant>,
    journaled_write: Option<bool>,
    journaled_query: Option<bool>,
}

impl Writer<'_> {
    fn flush(&mut self) -> Result<(), String> {
        if self.db.is_none() {
            let opened = Store::open(&self.path)
                .and_then(|db| db.first_new_id().map(|first| (db, first)));
            let outcome = match (&opened, self.retry.is_some()) {
                (Ok(_), true) => Some(Outcome::Recovered),
                (Ok(_), false) => Some(Outcome::Ok),
                (Err(_), false) => Some(Outcome::Unavailable),
                (Err(_), true) => None,
            };
            if let Some(outcome) = outcome {
                diagnose(Subsystem::History, Operation::Open, outcome);
            }
            let (db, first) = opened?;
            if let Ok(mut status) = self.status.lock() {
                status.first_new_id.get_or_insert(first);
            }
            self.db = Some(db);
        }
        let db = self.db.as_mut().ok_or("History storage is unavailable.")?;
        let count = if self.pending.is_empty() {
            0
        } else {
            let result = db.write(&self.pending);
            if let Some(outcome) = observe(&mut self.journaled_write, result.is_ok()) {
                diagnose(Subsystem::History, Operation::Write, outcome);
            }
            result?
        };
        if let Ok(mut status) = self.status.lock() {
            status.saved = status.saved.saturating_add(count);
            status.pending = status.pending.saturating_sub(self.rows);
            status.error = (status.dropped > 0).then(|| "Some readings could not be saved.".into());
        }
        self.rows = 0;
        self.pending.clear();
        self.retry = None;
        self.deadline = None;
        Ok(())
    }

    fn attempt(&mut self) {
        if let Err(message) = self.flush() {
            if let Ok(mut status) = self.status.lock() {
                status.error = Some(message);
            }
            self.retry = Some(Instant::now() + RETRY_DELAY);
        }
    }

    fn read(&mut self, q: Query) {
        if self.rows != 0 && self.retry.is_none() {
            self.attempt();
        }
        // If a write failed (for example a full disk), older history may
        // still be readable. Do not clear the writer error after a read.
        let result = match &self.db {
            Some(db) => db.page(&q),
            None => Err(self
                .status
                .lock()
                .ok()
                .and_then(|s| s.error.clone())
                .unwrap_or_else(|| "History database is unavailable.".into())),
        };
        if let Some(outcome) = observe(&mut self.journaled_query, result.is_ok()) {
            diagnose(Subsystem::History, Operation::Query, outcome);
        }
        let _ = q.reply.send(result);
    }
}

// High-rate reads and inserts only log initial outcome, failure, or recovery.
fn observe(previous: &mut Option<bool>, succeeded: bool) -> Option<Outcome> {
    let earlier = previous.replace(succeeded);
    match (earlier, succeeded) {
        (Some(false), true) => Some(Outcome::Recovered),
        (None, true) => Some(Outcome::Ok),
        (Some(true) | None, false) => Some(Outcome::Failed),
        _ => None,
    }
}

fn consume(path: PathBuf, rx: mpsc::Receiver<Action>, status: &Mutex<Status>) {
    let mut writer = Writer {
        path,
        db: None,
        status,
        pending: Vec::new(),
        rows: 0,
        retry: None,
        deadline: None,
        journaled_write: None,
        journaled_query: None,
    };
    writer.attempt();
    loop {
        let action = if let Some(deadline) = writer.retry.or(writer.deadline) {
            let delay = deadline.saturating_duration_since(Instant::now());
            if delay.is_zero() {
                writer.attempt();
                continue;
            }
            match rx.recv_timeout(delay) {
                Ok(a) => a,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    writer.attempt();
                    continue;
                }
            }
        } else if let Ok(a) = rx.recv() {
            a
        } else {
            break;
        };
        match action {
            Action::Record(batch) => {
                if writer.pending.is_empty() {
                    writer.deadline = Some(Instant::now() + WRITE_DELAY);
                }
                writer.rows += batch.rows.len();
                writer.pending.push(batch);
                if writer.rows >= BATCH_ROWS && writer.retry.is_none() {
                    writer.attempt();
                }
            }
            Action::Read(q) => writer.read(q),
            Action::Finish => break,
        }
    }
    if !writer.pending.is_empty() {
        writer.attempt();
    }
    diagnose(
        Subsystem::History, Operation::Stop,
        if writer.pending.is_empty() { Outcome::Ok } else { Outcome::Failed },
    );
    if let Ok(mut s) = status.lock() {
        s.running = false;
        s.dropped = s.dropped.saturating_add(s.pending as u64);
        s.pending = 0;
    }
}
