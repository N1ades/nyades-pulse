//! Last application error only. A fixed category, never data from a device,
//! notification, the file system, or a protocol payload.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Failure {
    Storage,
    Session,
    Window,
    Application,
}
impl Failure {
    fn classify(message: &str) -> Self {
        if message.starts_with("Settings not saved")
            || message.starts_with("Could not save settings")
        {
            Self::Storage
        } else if message.starts_with("Could not save Pulse session") {
            Self::Session
        } else if message.starts_with("Create UI thread") || message.starts_with("GPU compositor:")
        {
            Self::Window
        } else {
            Self::Application
        }
    }
    const fn record(self) -> &'static str {
        match self {
            Self::Storage => "E01 Settings could not be saved.",
            Self::Session => "E02 Pulse session could not be saved.",
            Self::Window => "E03 Window initialization failed.",
            Self::Application => "E04 Application operation failed.",
        }
    }
}

pub(super) fn write_to(dir: &std::path::Path, message: &str) -> std::io::Result<()> {
    let code = Failure::classify(message);
    std::fs::create_dir_all(dir)?;
    std::fs::write(dir.join("last-error.txt"), code.record())
}

#[cfg(test)]
mod tests {
    #[test]
    fn disk_contains_only_an_allowlisted_status() -> std::io::Result<()> {
        let dir = std::env::temp_dir().join(format!("pulse-safe-sink-{}", std::process::id()));
        std::fs::create_dir(&dir)?;
        let poison = "WIN NOTIF secret-title bpm=135 01:23:45:67:89:AB RAW[AA551122] acct=000000001 C:\\secret\\test HICHAIN-secret";
        for (stage, expected) in [
            ("Settings not saved", "E01 Settings could not be saved."),
            (
                "Could not save Pulse session",
                "E02 Pulse session could not be saved.",
            ),
            ("GPU compositor:", "E03 Window initialization failed."),
            ("Notice", "E04 Application operation failed."),
        ] {
            super::write_to(&dir, &format!("{stage} {poison}"))?;
            assert_eq!(
                std::fs::read_to_string(dir.join("last-error.txt"))?,
                expected
            );
            assert_eq!(std::fs::read_dir(&dir)?.count(), 1);
        }
        std::fs::remove_file(dir.join("last-error.txt"))?;
        std::fs::remove_dir(dir)
    }
}
