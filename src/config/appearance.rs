//! Save only a committed preference group, never drafts in other panels.
//! This code is not compiled into the simulation or screenshot harness.
use super::{Settings, WRITE_LOCK, appearance_key, data_dir};
use crate::diagnostics::{Operation, Outcome, Subsystem, record as diagnose};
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
        let written = record_save(Operation::SaveAppearance, || {
            let _guard = WRITE_LOCK.lock().map_err(|_| "Settings locked.")?;
            write_theme(&data_dir()?, theme)
        })?;
        self.retry_on_release = false;
        self.last_saved = theme;
        Ok(written)
    }
}

fn read(path: &Path) -> Result<Option<String>, String> {
    match fs::read_to_string(path) {
        Ok(raw) if raw.contains('\0') => {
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

    commit(dir, &path, &original, &next, "appearance")
}

fn record_save(op: Operation, save: impl FnOnce() -> Result<bool, String>) -> Result<bool, String> {
    let saved = save();
    match saved {
        Ok(true) => diagnose(Subsystem::Settings, op, Outcome::Ok),
        Ok(false) => {}
        Err(_) => diagnose(Subsystem::Settings, op, Outcome::Failed),
    }
    saved
}

pub(crate) fn save_pattern(pattern: crate::call::Pattern) -> Result<(),String>{
    record_save(Operation::SaveCallPattern, || {
        let _guard=WRITE_LOCK.lock().map_err(|_|"Settings locked.")?;
        write_pattern(&data_dir()?,pattern)
    }).map(|_|())
}

fn write_pattern(dir:&Path, pattern:crate::call::Pattern)->Result<bool,String>{
    let path=dir.join("settings.ini");
    let original=read(&path)?;
    // Preserve the fresh-install output defaults, even if the first preference
    // the owner changes is a call duration.
    let initial=Settings::default().serialize();
    let raw=original.as_deref().filter(|s|!s.trim().is_empty()).unwrap_or(&initial);
    let body=raw.trim_start_matches('\u{feff}');
    let newline=if body.contains("\r\n"){"\r\n"}else{"\n"};
    let mut next=raw[..raw.len()-body.len()].to_owned();
    next.push_str("call_pattern=");
    next.push_str(&pattern.encode());
    next.push_str(newline);
    for line in body.split_inclusive('\n'){
        if line.split_once('=').is_none_or(|(key,_)|key.trim()!="call_pattern") {
            next.push_str(line);
        }
    }
    if original.as_deref()==Some(next.as_str()){return Ok(false);}
    if Settings::parse(&next).call!=pattern{return Err("Invalid call pattern.".into());}
    commit(dir,&path,&original,&next,"call-pattern")
}

#[cfg(test)]
#[test]
fn call_pattern_save_only_changes_its_own_setting()->Result<(),String>{
    let path=std::env::temp_dir().join(format!("pulse-pattern-{}-{:?}",std::process::id(),std::thread::current().id()));
    fs::create_dir(&path).map_err(|e|e.to_string())?;
    let file=path.join("settings.ini");
    let legacy="\u{feff}watch_live_hr=0\r\nrule=broken\r\ncontact_cooldown_ms=0\r\ncall_pattern=20,5,1\r\n# extra";
    fs::write(&file,legacy).map_err(|e|e.to_string())?;
    let p=crate::call::Pattern{on_ms:12,gap_ms:0,repeats:4};
    assert!(write_pattern(&path,p)?);
    let next=fs::read_to_string(&file).map_err(|e|e.to_string())?;
    assert_eq!(next,"\u{feff}call_pattern=12,0,4\r\nwatch_live_hr=0\r\nrule=broken\r\ncontact_cooldown_ms=0\r\n# extra");
    assert_eq!(Settings::parse(&next).call,p);
    assert!(!write_pattern(&path,p)?);
    fs::remove_file(file).map_err(|e|e.to_string())?;
    fs::remove_dir(path).map_err(|e|e.to_string())
}

pub(crate) fn save_language(lang: crate::i18n::Lang) -> Result<(), String> {
    record_save(Operation::SaveLanguage, || {
        let _guard = WRITE_LOCK.lock().map_err(|_| "Settings locked.")?;
        write_language(&data_dir()?, lang)
    })
    .map(|_| ())
}

fn write_language(dir: &Path, lang: crate::i18n::Lang) -> Result<bool, String> {
    let path = dir.join("settings.ini");
    let original = read(&path)?;
    let raw = original.as_deref().unwrap_or_default();
    let body = raw.trim_start_matches('\u{feff}');
    let newline = if body.contains("\r\n") { "\r\n" } else { "\n" };
    let mut next = raw[..raw.len() - body.len()].to_owned();
    next.push_str("language=");
    next.push_str(lang.code());
    next.push_str(newline);
    for line in body.split_inclusive('\n') {
        if line
            .split_once('=')
            .is_none_or(|(key, _)| key.trim() != "language")
        {
            next.push_str(line);
        }
    }
    if next == raw {
        return Ok(false);
    }
    if Settings::parse(&next).language != lang {
        return Err("Invalid language setting.".into());
    }
    commit(dir, &path, &original, &next, "language")
}

pub(crate) fn save_live_hr(enabled: bool) -> Result<(), String> {
    record_save(Operation::SaveLiveHr, || {
        let _guard = WRITE_LOCK.lock().map_err(|_| "Settings locked.")?;
        write_live_hr(&data_dir()?, enabled)
    }).map(|_| ())
}

fn write_live_hr(dir: &Path, enabled: bool) -> Result<bool, String> {
    let path = dir.join("settings.ini");
    let original = read(&path)?;
    let raw = original.as_deref().unwrap_or_default();
    let body = raw.trim_start_matches('\u{feff}');
    let newline = if body.contains("\r\n") { "\r\n" } else { "\n" };
    let mut next = raw[..raw.len() - body.len()].to_owned();
    next.push_str(if enabled {
        "watch_live_hr=1"
    } else {
        "watch_live_hr=0"
    });
    next.push_str(newline);
    for line in body.split_inclusive('\n') {
        if line
            .split_once('=')
            .is_none_or(|(key, _)| key.trim() != "watch_live_hr")
        {
            next.push_str(line);
        }
    }
    if next == raw {
        return Ok(false);
    }
    if Settings::parse(&next).watch.live_hr != enabled {
        return Err("Invalid live heart rate setting.".into());
    }
    commit(dir, &path, &original, &next, "live-hr")
}

pub(crate) fn save_audio_prefs(speaker: Option<bool>, mic: Option<bool>) -> Result<(), String> {
    record_save(Operation::SaveAudioPrefs, || {
        let _guard = WRITE_LOCK.lock().map_err(|_| "Settings locked.")?;
        write_audio_prefs(&data_dir()?, speaker, mic)
    })
    .map(|_| ())
}

fn write_audio_prefs(dir: &Path, speaker: Option<bool>, mic: Option<bool>) -> Result<bool, String> {
    let path = dir.join("settings.ini");
    let original = read(&path)?;
    let raw = original.as_deref().unwrap_or_default();
    let body = raw.trim_start_matches('\u{feff}');
    let newline = if body.contains("\r\n") { "\r\n" } else { "\n" };
    let mut next = raw[..raw.len() - body.len()].to_owned();
    if let Some(enabled) = speaker {
        next.push_str(if enabled {
            "watch_audio_speaker=1"
        } else {
            "watch_audio_speaker=0"
        });
        next.push_str(newline);
    }
    if let Some(enabled) = mic {
        next.push_str(if enabled {
            "watch_audio_mic=1"
        } else {
            "watch_audio_mic=0"
        });
        next.push_str(newline);
    }
    for line in body.split_inclusive('\n') {
        if line.split_once('=').is_none_or(|(key, _)| {
            !matches!(key.trim(), "watch_audio_speaker" | "watch_audio_mic")
        }) {
            next.push_str(line);
        }
    }
    if next == raw {
        return Ok(false);
    }
    let parsed = Settings::parse(&next);
    if parsed.watch.audio_speaker != speaker || parsed.watch.audio_mic != mic {
        return Err("Invalid watch audio preference.".into());
    }
    commit(dir, &path, &original, &next, "audio-prefs")
}

fn commit(
    dir: &Path,
    path: &Path,
    original: &Option<String>,
    next: &str,
    group: &str,
) -> Result<bool, String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let tmp = dir.join(format!("settings.{group}-{}.tmp", std::process::id()));
    let mut file = fs::File::create_new(&tmp).map_err(|e| e.to_string())?;
    let commit = || -> Result<(), String> {
        let written = file
            .write_all(next.as_bytes())
            .and_then(|_| file.sync_all());
        drop(file);
        written.map_err(|e| e.to_string())?;
        if &read(path)? != original {
            return Err("Settings changed while saving. Try again.".into());
        }
        fs::rename(&tmp, path).map_err(|e| e.to_string())
    };
    if let Err(e) = commit() {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(true)
}

#[test]
fn live_hr_autosave_changes_one_key_and_preserves_a_bad_file() -> Result<(), String> {
    let root = std::env::current_dir()
        .map_err(|e| e.to_string())?
        .join("target");
    fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let dir = root.join(format!(
        "pulse-live-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    fs::create_dir(&dir).map_err(|e| e.to_string())?;
    let path = dir.join("settings.ini");
    let tail = "# user setting\r\nwatch_flags=528\r\nosc_flags=25\r\nopaque=kept\r\nstep_goal=3800";
    let original = format!("\u{feff}watch_live_hr=0\r\nwatch_live_hr=1\r\n{tail}");
    fs::write(&path, &original).map_err(|e| e.to_string())?;
    for enabled in [false, true, false] {
        assert!(write_live_hr(&dir, enabled)?);
        assert!(!write_live_hr(&dir, enabled)?);
        let saved = read(&path)?.unwrap_or_default();
        assert_eq!(
            saved,
            format!("\u{feff}watch_live_hr={}\r\n{tail}", u8::from(enabled))
        );
        assert_eq!(Settings::parse(&saved).watch.live_hr, enabled);
    }
    fs::write(&path, "rule=broken\n").map_err(|e| e.to_string())?;
    write_live_hr(&dir, true)?;
    assert!(fs::read_to_string(&path).map_err(|e| e.to_string())?.contains("rule=broken\n"));
    let _ = fs::remove_file(&path);
    let _ = fs::remove_dir(&dir);
    Ok(())
}

#[test]
fn audio_prefs_autosave_only_updates_its_keys_and_preserves_rest() -> Result<(), String> {
    let dir = std::env::temp_dir().join(format!(
        "pulse-audio-prefs-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    fs::create_dir(&dir).map_err(|e| e.to_string())?;
    let path = dir.join("settings.ini");
    let tail = "watch_live_hr=0\r\nrule=broken\r\nstep_goal=3800";
    fs::write(&path, format!("\u{feff}{tail}")).map_err(|e| e.to_string())?;
    assert!(write_audio_prefs(&dir, Some(false), Some(false))?);
    assert!(!write_audio_prefs(&dir, Some(false), Some(false))?);
    let saved = read(&path)?.unwrap_or_default();
    assert_eq!(
        saved,
        format!("\u{feff}watch_audio_speaker=0\r\nwatch_audio_mic=0\r\n{tail}")
    );
    let parsed = Settings::parse(&saved);
    assert_eq!(parsed.watch.audio_speaker, Some(false));
    assert_eq!(parsed.watch.audio_mic, Some(false));
    assert!(write_audio_prefs(&dir, Some(true), Some(false))?);
    let parsed2 = Settings::parse(&read(&path)?.unwrap_or_default());
    assert_eq!(parsed2.watch.audio_speaker, Some(true));
    assert_eq!(parsed2.watch.audio_mic, Some(false));
    let _ = fs::remove_file(&path);
    let _ = fs::remove_dir(&dir);
    Ok(())
}
