//! Existing on-disk format, with strict parsing and compare-before-replace.
//! Loading or rejecting a profile never creates or rewrites any file.
use super::{OpenOptions, Path, SessionStore, crypto, format_mac, fs, parse_mac, proto, sha256};
use std::fmt::Write as _;
use std::io::Write as _;

const INVALID: &str = "Saved Pulse session unreadable. Original file kept.";
const FAILED: &str = "Could not save Pulse session.";
const CHANGED: &str = "Saved Pulse session changed. Restart Pulse.";

fn serialize(s: &SessionStore) -> String {
    let mut out = format!(
        "{{\n  \"device_id\": \"{}\",\n  \"last_watch_addr\": \"{}\",\n  \"last_watch_name\": \"{}\",\n  \"tokens\": {{",
        proto::json_escape(&s.device_id),
        proto::json_escape(&s.last_addr),
        proto::json_escape(&s.last_name),
    );
    for (i, (k, v)) in s.tokens.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(
            out,
            "\n    \"{}\": \"{}\"",
            proto::json_escape(k),
            proto::json_escape(v)
        );
    }
    if !s.tokens.is_empty() {
        out.push_str("\n  ");
    }
    out.push_str("}\n}\n");
    out
}

// The old session contains exactly three strings and a flat string->string
// token object. Accept either order, BOM and CRLF, never silently omit a field.
struct Json<'a>(&'a str);
impl Json<'_> {
    fn take(&mut self, c: char) -> bool {
        if let Some(tail) = self.0.trim_start().strip_prefix(c) {
            self.0 = tail;
            true
        } else {
            false
        }
    }
    fn text(&mut self) -> Option<String> {
        if !self.take('"') {
            return None;
        }
        let mut output = String::new();
        let mut chars = self.0.chars();
        while let Some(c) = chars.next() {
            match c {
                '"' => {
                    self.0 = chars.as_str();
                    return Some(output);
                }
                '\\' => {
                    let escaped = match chars.next()? {
                        c @ ('"' | '\\' | '/') => c,
                        'u' => {
                            let mut code = 0;
                            for _ in 0..4 {
                                code = code * 16 + chars.next()?.to_digit(16)?;
                            }
                            char::from_u32(code)?
                        }
                        _ => return None,
                    };
                    if escaped.is_control() {
                        return None;
                    }
                    output.push(escaped)
                }
                _ if c.is_control() => return None,
                _ => output.push(c),
            }
        }
        None
    }
    fn object(&mut self, mut read: impl FnMut(&mut Self, String) -> Option<()>) -> Option<()> {
        if !self.take('{') {
            return None;
        }
        if self.take('}') {
            return Some(());
        }
        loop {
            let key = self.text()?;
            if !self.take(':') {
                return None;
            }
            read(self, key)?;
            if self.take('}') {
                return Some(());
            }
            if !self.take(',') {
                return None;
            }
        }
    }
}

fn parse(raw: &str) -> Option<SessionStore> {
    let mut p = Json(raw.trim_start_matches('\u{feff}'));
    let (mut device, mut address, mut name, mut tokens) = (None, None, None, None);
    p.object(|p, key| {
        match key.as_str() {
            "device_id" if device.is_none() => device = Some(p.text()?),
            "last_watch_addr" if address.is_none() => address = Some(p.text()?),
            "last_watch_name" if name.is_none() => name = Some(p.text()?),
            "tokens" if tokens.is_none() => {
                let mut entries: Vec<(String, String)> = Vec::new();
                p.object(|p, k| {
                    let addr = parse_mac(&k)?;
                    if addr == 0
                        || !format_mac(addr).eq_ignore_ascii_case(&k)
                        || entries.iter().any(|(a, _)| a.eq_ignore_ascii_case(&k))
                    {
                        return None;
                    }
                    let value = p.text()?;
                    if value.is_empty()
                        || value.len() > 256
                        || value.len() % 2 != 0
                        || !value.bytes().all(|b| b.is_ascii_hexdigit())
                    {
                        return None;
                    }
                    entries.push((k, value));
                    Some(())
                })?;
                tokens = Some(entries);
            }
            _ => return None,
        }
        Some(())
    })?;
    let device_id = device?;
    let last_addr = address.unwrap_or_default();
    if !p.0.trim().is_empty()
        || device_id.len() != 32
        || !device_id.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return None;
    }
    if !last_addr.is_empty() {
        let mac = parse_mac(&last_addr)?;
        if mac == 0 || !format_mac(mac).eq_ignore_ascii_case(&last_addr) {
            return None;
        }
    }
    Some(SessionStore {
        device_id,
        last_addr,
        last_name: name.unwrap_or_default(),
        tokens: tokens?,
        ..Default::default()
    })
}

pub(super) fn load(path: &Path) -> Result<SessionStore, String> {
    match fs::read_to_string(path) {
        Ok(raw) => {
            let mut store = parse(&raw).ok_or(INVALID)?;
            store.revision = Some(sha256(raw.as_bytes()).map_err(|_| INVALID)?);
            Ok(store)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let mut id = [0; 16];
            crypto::random_bytes(&mut id).map_err(|_| INVALID)?;
            Ok(SessionStore {
                device_id: crypto::hex_encode(&id).to_ascii_lowercase(),
                ..Default::default()
            })
        }
        Err(_) => Err(INVALID.into()),
    }
}

pub(super) fn save(store: &mut SessionStore, path: &Path) -> Result<(), String> {
    if store.blocked {
        return Err(INVALID.into());
    }
    let body = serialize(store);
    if parse(&body).is_none() {
        return Err(INVALID.into());
    }
    let next = sha256(body.as_bytes()).map_err(|_| FAILED)?;
    let dir = path.parent().ok_or(FAILED)?;
    fs::create_dir_all(dir).map_err(|_| FAILED)?;
    let pending = path.with_extension(format!("pending-{}", std::process::id()));
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&pending)
        .map_err(|_| FAILED)?;
    let flushed = file
        .write_all(body.as_bytes())
        .and_then(|_| file.sync_all());
    drop(file);
    let result = (|| -> Result<(), String> {
        flushed.map_err(|_| FAILED)?;
        let current = match fs::read(path) {
            Ok(bytes) => Some(sha256(&bytes).map_err(|_| FAILED)?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(_) => return Err(FAILED.into()),
        };
        if current != store.revision {
            return Err(CHANGED.into());
        }
        fs::rename(&pending, path).map_err(|_| FAILED)?;
        store.revision = Some(next);
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(pending);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_invalid_changed_failed_and_successful_session_write() -> Result<(), String> {
        let dir =
            std::env::temp_dir().join(format!("pulse-session-fixture-{}", std::process::id()));
        fs::create_dir(&dir).map_err(|_| FAILED)?;
        let path = dir.join("session.json");
        let mut store = load(&path)?;
        assert!(!path.exists());
        let addr = "02:03:04:05:06:07";
        store.set_token(addr, "Watch D3 test", &[1; 32]);
        save(&mut store, &path)?;
        assert_eq!(
            load(&path)?.get_token(addr).as_deref(),
            Some(&[1u8; 32][..])
        );
        let original = fs::read(&path).map_err(|_| FAILED)?;
        let pending = path.with_extension(format!("pending-{}", std::process::id()));
        fs::write(&pending, b"busy").map_err(|_| FAILED)?;
        store.set_token(addr, "Watch D3 test", &[2; 32]);
        assert!(save(&mut store, &path).is_err());
        assert_eq!(fs::read(&path).map_err(|_| FAILED)?, original);
        assert_eq!(fs::read(&pending).map_err(|_| FAILED)?, b"busy");
        fs::remove_file(pending).map_err(|_| FAILED)?;
        save(&mut store, &path)?;
        assert_eq!(
            load(&path)?.get_token(addr).as_deref(),
            Some(&[2u8; 32][..])
        );
        for bad in [
            vec![255],
            b"{}".to_vec(),
            b"{\"device_id\":\"short\",\"tokens\":{}}".to_vec(),
            original[..original.len() - 3].to_vec(),
            serialize(&store).replace("020202", "xx").into_bytes(),
        ] {
            fs::write(&path, &bad).map_err(|_| FAILED)?;
            assert!(load(&path).is_err());
            assert!(save(&mut store, &path).is_err());
            assert_eq!(fs::read(&path).map_err(|_| FAILED)?, bad);
        }
        fs::write(&path, &original).map_err(|_| FAILED)?;
        assert_eq!(save(&mut store, &path), Err(CHANGED.into()));
        assert_eq!(fs::read(&path).map_err(|_| FAILED)?, original);
        fs::remove_file(path).map_err(|_| FAILED)?;
        fs::remove_dir(dir).map_err(|_| FAILED)?;
        Ok(())
    }
}
