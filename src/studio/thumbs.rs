//! Best-effort local video-slot thumbnails. No watch, network or preview-file lookup.
//! A record is created only after upload and matching remote-name readback.
use crate::{
    config,
    crypto::{hex_encode, sha256},
};
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        OnceLock,
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Receiver, SyncSender, TryRecvError},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
pub const W: u32 = 68;
pub const H: u32 = 80;
const PIXELS: usize = W as usize * H as usize * 4;
const TTL: u64 = 30 * 24 * 3600;
const LIMIT: usize = 24;
const MAGIC: &[u8; 8] = b"NPTHMB01";
type Key = [u8; 32];
type Images = BTreeMap<Key, Vec<u8>>;
type Batch = (Images, u64);
static GENERATION: AtomicU64 = AtomicU64::new(1);

fn key(device: &str, slot: &str) -> Option<Key> {
    let id = slot.strip_suffix(".mp4")?;
    if device.trim().is_empty() || id.len() != 14 || !id.bytes().all(|ch| ch.is_ascii_digit()) {
        return None;
    }
    sha256(format!("D3-thumb-v1:{}:{id}", device.trim().to_ascii_lowercase()).as_bytes()).ok()
}
pub fn confirmed(id: &str, remote: &str, matching: usize) -> bool {
    matching == 1 && remote.rsplit(['/', '\\']).next() == Some(id)
}
fn now_secs() -> Option<u64> {
    Some(SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs())
}
fn cache_path(root: &Path, k: Key) -> PathBuf {
    root.join(format!("{}.d3thumb", hex_encode(&k)))
}
fn forget(root: &Path, k: Key) {
    let _ = fs::remove_file(cache_path(root, k));
}
fn load(root: &Path, k: Key, now: u64) -> Option<(Vec<u8>, u64)> {
    let p = cache_path(root, k);
    let meta = fs::symlink_metadata(&p).ok()?;
    const LEN: usize = 8 + 8 + 32 + 32 + PIXELS + 32;
    if !meta.is_file() || meta.len() != LEN as u64 {
        return None;
    }
    let mut bytes = vec![0; LEN];
    fs::File::open(p).ok()?.read_exact(&mut bytes).ok()?;
    let created = u64::from_le_bytes(bytes[8..16].try_into().ok()?);
    if &bytes[..8] != MAGIC
        || bytes[16..48] != k
        || now.checked_sub(created)? >= TTL
        || sha256(&bytes[..LEN - 32]).ok()? != bytes[LEN - 32..]
    {
        return None;
    }
    Some((bytes[80..80 + PIXELS].to_vec(), created + TTL))
}
fn store(root: &Path, k: Key, content: &[u8], image: &[u8], now: u64) -> Option<()> {
    if image.len() != PIXELS || content.is_empty() {
        return None;
    }
    fs::create_dir_all(root).ok()?;
    if fs::symlink_metadata(root).ok()?.is_symlink() {
        return None;
    }
    let mut buf = Vec::with_capacity(112 + PIXELS);
    buf.extend_from_slice(MAGIC);
    buf.extend_from_slice(&now.to_le_bytes());
    buf.extend_from_slice(&k);
    buf.extend_from_slice(&sha256(content).ok()?);
    buf.extend_from_slice(image);
    let hash = sha256(&buf).ok()?;
    buf.extend_from_slice(&hash);
    let dest = cache_path(root, k);
    let staging = dest.with_extension(format!("{}.new", std::process::id()));
    let mut f = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&staging)
        .ok()?;
    let ok = f.write_all(&buf).and_then(|_| f.sync_all()).is_ok();
    drop(f);
    if !ok || fs::rename(&staging, &dest).is_err() {
        let _ = fs::remove_file(&staging);
        return None;
    }
    // Only files with our exact hash extension. Neither neighbouring files nor
    // subdirectories or links are traversed. Cap is 24 × 21,872 B, under 513 KiB.
    let mut cached = Vec::new();
    for entry in fs::read_dir(root).ok()?.flatten() {
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("d3thumb")
            || !path
                .file_stem()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.len() == 64 && s.bytes().all(|x| x.is_ascii_hexdigit()))
            || !entry.file_type().is_ok_and(|f| f.is_file())
        {
            continue;
        }
        let Some(time) = entry.metadata().ok().and_then(|m| m.modified().ok()) else {
            continue;
        };
        if time.elapsed().is_ok_and(|v| v.as_secs() >= TTL) {
            let _ = fs::remove_file(path);
        } else {
            cached.push((time, path));
        }
    }
    cached.sort_unstable_by_key(|e| std::cmp::Reverse(e.0));
    for (_, p) in cached.into_iter().skip(LIMIT) {
        let _ = fs::remove_file(p);
    }
    Some(())
}
fn poster(content: &[u8]) -> Option<Vec<u8>> {
    use std::{
        os::windows::process::CommandExt,
        process::{Command, Stdio},
    };
    // The source is our own faststart H.264 output, never a remote URL or file.
    let mut proc = Command::new(crate::ffmpeg_setup::resolve_ffmpeg_bin())
        .creation_flags(0x0800_0000)
        .args([
            "-hide_banner",
            "-nostdin",
            "-loglevel",
            "error",
            "-protocol_whitelist",
            "pipe",
            "-threads",
            "1",
            "-i",
            "pipe:0",
            "-vf",
            "scale=68:80:flags=lanczos",
            "-frames:v",
            "1",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "bgra",
            "pipe:1",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stream = proc.stdin.take()?;
    let r = std::thread::scope(|s| {
        s.spawn(move || {
            let _ = stream.write_all(content);
        });
        proc.wait_with_output()
    })
    .ok()?;
    (r.status.success() && r.stdout.len() == PIXELS).then_some(r.stdout)
}
enum Job {
    Add(Key, Vec<u8>),
    Forget(Key),
    Read(Vec<Key>, mpsc::Sender<Batch>),
}
fn enqueue(job: Job) -> bool {
    if cfg!(feature = "study") || config::AUDIT.load(Ordering::Acquire) {
        return false;
    }
    static WORKER: OnceLock<Option<SyncSender<Job>>> = OnceLock::new();
    let tx = WORKER.get_or_init(|| {
        let (tx, rx) = mpsc::sync_channel::<Job>(4);
        std::thread::Builder::new()
            .name("slot-posters".into())
            .spawn(move || {
                while let Ok(job) = rx.recv() {
                    let Ok(base) = config::data_dir() else {
                        continue;
                    };
                    let root = base.join("StudioThumbnails");
                    if fs::symlink_metadata(&root).is_ok_and(|m| m.is_symlink()) {
                        continue;
                    }
                    let Some(now) = now_secs() else { continue };
                    match job {
                        Job::Forget(k) => {
                            forget(&root, k);
                        }
                        Job::Add(k, b) => {
                            forget(&root, k);
                            if let Some(px) = poster(&b) {
                                let _ = store(&root, k, &b, &px, now);
                            }
                        }
                        Job::Read(keys, send) => {
                            let mut result = Images::new();
                            let mut ttl = TTL;
                            for key in keys {
                                if let Some((img, end)) = load(&root, key, now) {
                                    result.insert(key, img);
                                    ttl = ttl.min(end - now);
                                }
                            }
                            let _ = send.send((result, ttl));
                            continue;
                        }
                    }
                    GENERATION.fetch_add(1, Ordering::Release);
                }
            })
            .ok()?;
        Some(tx)
    });
    tx.as_ref()
        .is_some_and(|sender| sender.try_send(job).is_ok())
}
pub fn uploaded(device: &str, slot: &str, clip: Vec<u8>) {
    if let Some(k) = key(device, slot)
        && clip.len() <= 16 * 1024 * 1024
    {
        let _ = enqueue(Job::Add(k, clip));
    }
}
pub fn remove(device: &str, slot: &str) {
    if let Some(k) = key(device, slot) {
        let _ = enqueue(Job::Forget(k));
    }
}

#[derive(Default)]
pub struct Thumbnails {
    generation: u64,
    requested: Vec<Key>,
    received: Images,
    waiting: Option<Receiver<Batch>>,
    refresh: Option<Instant>,
    pub due: Option<Instant>,
}
impl Thumbnails {
    #[cfg(all(test, not(feature = "study")))]
    pub(crate) fn synthetic(&mut self, device: &str, slot: &str, content: Option<&[u8]>) {
        assert!(config::AUDIT.load(Ordering::Acquire));
        let id = key(device, slot).expect("fixture key");
        self.generation = GENERATION.load(Ordering::Acquire);
        self.requested.push(id);
        self.requested.sort_unstable();
        if let Some(b) = content {
            self.received
                .insert(id, poster(b).expect("synthetic first frame"));
        }
    }
    pub fn dirty(&self, now: Instant) -> bool {
        self.due.is_some_and(|d| now >= d)
            || self.refresh.is_some_and(|d| now >= d)
            || self.generation != GENERATION.load(Ordering::Acquire)
    }
    pub fn request(&mut self, device: &str, slots: &[&crate::proto::GalleryVideo], now: Instant) {
        let generation = GENERATION.load(Ordering::Acquire);
        let mut keys = vec![];
        for v in slots.iter().take(LIMIT) {
            if v.kind == 2
                && slots.iter().filter(|x| x.mp4 == v.mp4).count() == 1
                && let Some(k) = key(device, &v.mp4)
            {
                keys.push(k);
            }
        }
        keys.sort_unstable();
        if self.requested != keys
            || self.generation != generation
            || self.refresh.is_some_and(|d| now >= d)
        {
            self.generation = generation;
            self.received.clear();
            self.waiting = None;
            self.refresh = None;
            self.requested = keys.clone();
            let (tx, rx) = mpsc::channel();
            if !keys.is_empty() && enqueue(Job::Read(keys, tx)) {
                self.waiting = Some(rx);
            }
        }
        self.due = None;
        if let Some(r) = &self.waiting {
            match r.try_recv() {
                Ok((imgs, ttl)) => {
                    self.received = imgs;
                    self.waiting = None;
                    self.refresh = Some(now + Duration::from_secs(ttl));
                }
                Err(TryRecvError::Disconnected) => self.waiting = None,
                Err(TryRecvError::Empty) => self.due = Some(now + Duration::from_millis(32)),
            }
        }
    }
    pub fn image(&self, device: &str, slot: &str) -> Option<&[u8]> {
        self.received.get(&key(device, slot)?).map(Vec::as_slice)
    }
}

#[cfg(all(test, not(feature = "study")))]
mod tests {
    use super::*;
    #[test]
    #[ignore = "Uses only the two synthetic exports generated by media_stage and FFmpeg."]
    fn two_slot_restart_reorder_replace_remove_and_unverified() {
        let base = Path::new("target/studio-fixtures/after");
        let dir = base.join(format!("simulated-cache-{}", std::process::id()));
        let mut one = std::fs::read(base.join("export-gif-center.mp4")).unwrap();
        let two = std::fs::read(base.join("export-mp4-center.mp4")).unwrap();
        let a = key("simulated-1", "20260203040506.mp4").unwrap();
        let b = key("simulated-1", "20260203040507.mp4").unwrap();
        let unknown = key("simulated-1", "20260203040508.mp4").unwrap();
        let other = key("simulated-2", "20260203040506.mp4").unwrap();
        assert_ne!(a, other);
        assert!(key("", "20260203040506.mp4").is_none());
        assert!(key("simulated-1", "../foo.mp4").is_none());
        assert!(!confirmed("20260203040506.mp4", "other.mp4", 1));
        assert!(!confirmed("20260203040506.mp4", "20260203040506.mp4", 2));
        let when = now_secs().unwrap();
        let x = poster(&one).unwrap();
        let y = poster(&two).unwrap();
        assert_ne!(x, y);
        store(&dir, a, &one, &x, when).unwrap();
        store(&dir, b, &two, &y, when).unwrap();
        let fresh = dir.clone();
        let read = |id| load(&fresh, id, when).map(|p| p.0);
        // Recreate state using disk bytes only; neither index nor display name is the key.
        assert_eq!(
            [read(b), read(a), read(unknown), read(other)],
            [Some(y.clone()), Some(x), None, None]
        );
        store(&dir, a, &two, &y, when + 1).unwrap();
        assert_eq!(load(&fresh, a, when + 2).unwrap().0, y);
        assert!(load(&fresh, b, when + TTL + 1).is_none());
        forget(&dir, b);
        assert!(read(b).is_none());
        let path = cache_path(&dir, a);
        one.clear();
        one.extend_from_slice(&std::fs::read(&path).unwrap());
        one[90] ^= 1;
        std::fs::write(&path, &one).unwrap();
        assert!(read(a).is_none());
        forget(&dir, a);
        std::fs::remove_dir(&dir).unwrap();
    }
}
