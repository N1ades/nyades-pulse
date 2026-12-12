//! Save only committed UI appearance preferences, never drafts in other panels.
//! This code is not compiled into the simulation or screenshot harness.
use super::{Settings, WRITE_LOCK, appearance_key, data_dir};
use crate::theme::Theme;
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::Path;
use std::time::{Duration, Instant};

const QUIET: Duration = Duration::from_millis(170);

pub(crate) struct AppearanceSave {
    last_saved: Theme,
    observed: Theme,
    deadline: Option<Instant>,
    retry_on_release: bool,
}

impl AppearanceSave {
    pub(crate) fn new(theme: Theme) -> Self {
        Self {
            last_saved: theme,
            observed: theme,
            deadline: None,
            retry_on_release: false,
        }
    }

    pub(crate) fn remaining(&self, now: Instant) -> Duration {
        self.deadline
            .map_or(Duration::MAX, |t| t.saturating_duration_since(now))
    }

    /// The caller also runs this on idle polls; no animation or new input
    /// is needed to save a stationary drag. Release, Done, losing capture
    /// and keyboard commits end a drag and flush on that very frame.
    pub(crate) fn tick(&mut self, theme: Theme, held: bool, now: Instant) -> Result<bool, String> {
        if self.observed != theme {
            self.observed = theme;
            self.retry_on_release = false;
            self.deadline = (theme != self.last_saved).then_some(now + QUIET);
        }
        if let Some(deadline) = self.deadline {
            if held && now < deadline {
                return Ok(false);
            }
        } else if held || !self.retry_on_release {
            return Ok(false);
        }
        // If a write during a stationary drag is blocked, try once on
        // release, not on every idle tick and not after a later edit.
        self.deadline = None;
        self.retry_on_release = held;
        let _guard = WRITE_LOCK.lock().map_err(|_| "Settings locked.")?;
        let written = write_theme(&data_dir()?, theme)?;
        self.retry_on_release = false;
        self.last_saved = theme;
        Ok(written)
    }
}

fn read(path: &Path) -> Result<Option<String>, String> {
    match fs::read_to_string(path) {
        Ok(raw) if raw.contains('\0') || Settings::parse(&raw).rules.invalid_file => {
            Err("Existing settings need review.".into())
        }
        Ok(raw) => Ok(Some(raw)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(_) => Err("Existing settings not readable.".into()),
    }
}

fn write_theme(dir: &Path, theme: Theme) -> Result<bool, String> {
    let path = dir.join("settings.ini");
    let original = read(&path)?;
    let raw = original.as_deref().unwrap_or_default();
    let body = raw.trim_start_matches('\u{feff}');
    let newline = if body.contains("\r\n") { "\r\n" } else { "\n" };
    let is_theme = |row: &str| {
        row.split_once('=')
            .is_some_and(|(key, _)| appearance_key(key.trim()))
    };

    // Share the normal serializer's formatting. Only the seven allowlisted
    // values can originate from the UI; preserve all other bytes from disk.
    let mut next = raw[..raw.len() - body.len()].to_owned();
    for row in (Settings {
        theme,
        ..Settings::default()
    })
    .serialize()
    .lines()
    .filter(|s| is_theme(s))
    {
        next.push_str(row);
        next.push_str(newline);
    }
    for row in body.split_inclusive('\n').filter(|s| !is_theme(s)) {
        next.push_str(row);
    }
    if next == raw {
        return Ok(false);
    }
    if Settings::parse(&next).theme != theme {
        return Err("Invalid appearance values.".into());
    }

    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let tmp = dir.join(format!("settings.appearance-{}.tmp", std::process::id()));
    let mut file = fs::File::create_new(&tmp).map_err(|e| e.to_string())?;
    let commit = || -> Result<(), String> {
        let written = file
            .write_all(next.as_bytes())
            .and_then(|_| file.sync_all());
        drop(file);
        written.map_err(|e| e.to_string())?;
        if read(&path)? != original {
            return Err("Settings changed while saving. Try again.".into());
        }
        fs::rename(&tmp, &path).map_err(|e| e.to_string())
    };
    if let Err(e) = commit() {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(true)
}
