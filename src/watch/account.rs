use super::{OpenOptions, Path, Write, fs};
#[cfg(test)]
use super::{PathBuf, unix_millis};
/// Distinct intents: an empty or malformed save never means "delete".
pub(super) enum AccountEdit<'a> {
    Save(&'a str),
    Clear,
}

pub(super) fn persist_account_id(dir: &Path, edit: AccountEdit<'_>) -> Result<bool, String> {
    let path = dir.join("huawei_account.txt");
    let AccountEdit::Save(raw) = edit else {
        return match fs::remove_file(path) {
            Ok(()) => Ok(false),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(_) => Err("Could not clear the Huawei ID on this PC.".into()),
        };
    };
    let clean = raw.trim();
    if !(6..=32).contains(&clean.len()) || !clean.bytes().all(|b| b.is_ascii_digit()) {
        return Err("Use 6 to 32 digits for the Huawei ID.".into());
    }
    // Preserve the last saved value even if writing a replacement fails.
    let failed = "Could not save your Huawei ID. The previous setting was kept.";
    fs::create_dir_all(dir).map_err(|_| failed.to_owned())?;
    let temp = path.with_extension(format!("pending-{}", std::process::id()));
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&temp)
        .map_err(|_| failed.to_owned())?;
    let written = file
        .write_all(clean.as_bytes())
        .and_then(|_| file.sync_all());
    drop(file);
    if written.and_then(|_| fs::rename(&temp, &path)).is_err() {
        let _ = fs::remove_file(&temp);
        return Err(failed.into());
    }
    Ok(true)
}

pub(super) fn format_account_hint(id: &str) -> (bool, String) {
    // No fragments of a saved identifier belong in UI snapshots.
    // Report existence, not account validity or acceptance by the D3.
    let saved = !id.trim().is_empty();
    (saved, if saved { "Saved" } else { "Not set" }.into())
}

#[cfg(test)]
mod account_storage_tests {
    use super::*;
    #[test]
    fn only_a_clear_intent_removes_a_synthetic_id() -> Result<(), String> {
        let dir = PathBuf::from("target").join(format!(
            "mock-id-{}-{}",
            std::process::id(),
            unix_millis()
        ));
        fs::create_dir(&dir).map_err(|e| e.to_string())?;
        let file = dir.join("huawei_account.txt");
        assert!(persist_account_id(&dir, AccountEdit::Save("000123456"))?);
        for bad in [
            "",
            "  ",
            "99999",
            "123456x",
            "123456789012345678901234567890123",
        ] {
            assert!(persist_account_id(&dir, AccountEdit::Save(bad)).is_err());
            assert!(
                fs::read_to_string(&file)
                    .as_deref()
                    .is_ok_and(|s| s == "000123456")
            );
        }
        // A preexisting temporary path is never overwritten or removed.
        let locked = file.with_extension(format!("pending-{}", std::process::id()));
        fs::write(&locked, "occupied").map_err(|e| e.to_string())?;
        assert!(persist_account_id(&dir, AccountEdit::Save("888888")).is_err());
        assert!(
            fs::read_to_string(&file)
                .as_deref()
                .is_ok_and(|s| s == "000123456")
        );
        assert!(
            fs::read_to_string(&locked)
                .as_deref()
                .is_ok_and(|s| s == "occupied")
        );
        fs::remove_file(locked).map_err(|e| e.to_string())?;
        assert!(persist_account_id(&dir, AccountEdit::Save("0000007"))?);
        assert!(
            fs::read_to_string(&file)
                .as_deref()
                .is_ok_and(|s| s == "0000007")
        );
        assert_eq!(
            format_account_hint("0000007"),
            format_account_hint("889999555")
        );
        assert!(!persist_account_id(&dir, AccountEdit::Clear)?);
        assert!(!persist_account_id(&dir, AccountEdit::Clear)?);
        assert!(!file.exists());
        fs::remove_dir(dir).map_err(|e| e.to_string())?;
        Ok(())
    }
}
