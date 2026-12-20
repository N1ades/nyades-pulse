//! Native-size, timestamp-driven preview. The UI never waits on the file, FFmpeg or a channel.
//! A bounded decoder queue is discarded on navigation, re-selection or crop change.
use super::{BgKind, ScreenDesign};
use crate::diagnostics::{Operation, Outcome, Subsystem, record as diagnose};
use crate::win::{self, CropSpec};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, SyncSender, TryRecvError},
};
use std::time::{Duration, Instant};

const W: u32 = 408;
const H: u32 = 480;
const SHORT: usize = 24;
const AHEAD: usize = 8;
const POLL: Duration = Duration::from_millis(6);
type Picture = Arc<Vec<u8>>;

#[derive(Clone, PartialEq)]
struct Request {
    path: String,
    crop: CropSpec,
    speed: u16,
    cap: u8,
}
#[derive(Clone)]
struct Frame {
    us: u64,
    picture: Picture,
}
enum Event {
    Poster(u32, u32, Picture),
    Frame(Frame),
    Loop(Vec<Frame>, u64),
    Failed,
}
struct Stream {
    rx: Receiver<Event>,
    stopped: Arc<AtomicBool>,
}
impl Drop for Stream {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
    }
}

#[derive(Default)]
pub struct Player {
    request: Option<Request>,
    stream: Option<Stream>,
    poster: Option<(u32, u32, Picture)>,
    cached: Option<(Vec<Frame>, u64)>,
    future: Option<Frame>,
    started: Option<Instant>,
    launch: Option<Instant>,
    pub due: Option<Instant>,
    pub failed: bool,
    pub serial: usize,
    pub pts: u64,
    pub current: Option<Picture>,
}
impl Player {
    pub fn clear(&mut self) {
        *self = Self::default();
    }
    pub fn ready(&self) -> bool {
        self.started.is_some()
    }
    fn begin(&mut self, key: &Request) {
        self.launch = None;
        let (tx, rx) = mpsc::sync_channel(AHEAD);
        let stopped = Arc::new(AtomicBool::new(false));
        let flag = stopped.clone();
        let initial = self.poster.is_none();
        let task = key.clone();
        self.stream = Some(Stream { rx, stopped });
        diagnose(Subsystem::Studio, Operation::Preview, Outcome::Started);
        if std::thread::Builder::new()
            .name("studio-decoder".into())
            .spawn(move || {
                if decode(&task, initial, &flag, &tx).is_err() && !flag.load(Ordering::Acquire) {
                    let _ = tx.send(Event::Failed);
                }
            })
            .is_err()
        {
            self.stream = None;
            self.failed = true;
            diagnose(Subsystem::Studio, Operation::Preview, Outcome::Unavailable);
        }
    }
    fn show(&mut self, f: &Frame, pts: u64) {
        if self
            .current
            .as_ref()
            .is_none_or(|a| !Arc::ptr_eq(a, &f.picture))
        {
            self.serial = self.serial.wrapping_add(1);
            self.current = Some(f.picture.clone());
        }
        self.pts = pts;
    }
    pub fn tick(&mut self, d: &ScreenDesign, now: Instant) {
        if d.bg_kind != BgKind::Video || d.bg_path.is_empty() {
            self.clear();
            return;
        }
        let key = Request {
            path: d.bg_path.clone(),
            crop: d.crop,
            speed: d.speed_pct.clamp(25, 300),
            cap: d.clip_secs.clamp(2, 10),
        };
        if self.request.as_ref() != Some(&key) {
            let changed = self.request.as_ref().is_some_and(|k| k.path == key.path);
            let poster = if changed { self.poster.take() } else { None };
            let serial = self.serial.wrapping_add(1);
            *self = Self {
                request: Some(key.clone()),
                poster,
                serial,
                ..Self::default()
            };
            if let Some((w, h, p)) = &self.poster {
                // Immediate drag feedback from a single uncropped proxy. Restart the
                // full-resolution crop only once the user's gesture has settled.
                let buf = win::crop_resample_bgra(*w, *h, p, W, H, key.crop);
                self.current = Some(Arc::new(buf));
                self.launch = Some(now + Duration::from_millis(85));
                self.due = self.launch;
            } else {
                self.begin(&key);
            }
        }
        if let Some(launch) = self.launch {
            if now < launch {
                return;
            }
            self.begin(&key);
        }
        self.due = None;
        if self.failed {
            return;
        }
        let mut elapsed = self
            .started
            .map_or(0, |t| now.saturating_duration_since(t).as_micros() as u64);
        // Keep only the newest due sample after late paints. Future samples are
        // never presented early. Cached GIFs can skip arbitrarily many loops.
        for _ in 0..=AHEAD + 1 {
            if let Some((frames, len)) = &self.cached {
                let rel = elapsed % len;
                let index = frames.partition_point(|f| f.us <= rel).saturating_sub(1);
                let f = frames[index].clone();
                let next = frames.get(index + 1).map_or(*len, |s| s.us);
                if frames.len() > 1 {
                    self.due = self
                        .started
                        .map(|s| s + Duration::from_micros(elapsed - rel + next));
                }
                self.show(&f, elapsed - rel + f.us);
                break;
            }
            if let Some(f) = self.future.take() {
                if f.us > elapsed {
                    self.due = self.started.map(|s| s + Duration::from_micros(f.us));
                    self.future = Some(f);
                    break;
                }
                self.show(&f, f.us);
            }
            let Some(rx) = &self.stream else { break };
            match rx.rx.try_recv() {
                Ok(Event::Poster(w, h, data)) => {
                    self.poster = Some((w, h, data));
                }
                Ok(Event::Frame(f)) => {
                    if self.started.is_none() {
                        diagnose(Subsystem::Studio, Operation::Preview, Outcome::Ok);
                        self.started = Some(now);
                        elapsed = 0;
                    }
                    self.future = Some(f);
                }
                Ok(Event::Loop(v, len)) => {
                    self.stream = None;
                    self.cached = Some((v, len));
                }
                Ok(Event::Failed) | Err(TryRecvError::Disconnected) => {
                    diagnose(Subsystem::Studio, Operation::Preview, Outcome::Failed);
                    self.failed = true;
                    self.stream = None;
                    break;
                }
                Err(TryRecvError::Empty) => {
                    self.due = Some(now + POLL);
                    break;
                }
            }
        }
        if self.due.is_none() && !self.failed && (self.stream.is_some() || self.future.is_some()) {
            self.due = Some(now + POLL);
        }
    }
}

#[cfg(feature = "study")]
fn decode(k: &Request, _: bool, _: &AtomicBool, tx: &SyncSender<Event>) -> Result<(), ()> {
    let (w, h, frames) =
        win::extract_animated_frames_bgra(std::path::Path::new(&k.path)).map_err(|_| ())?;
    let mut list = Vec::new();
    let step = 12_500_000 / u64::from(k.speed);
    for f in frames {
        let frame = Frame {
            us: (list.len() as u64) * step,
            picture: Arc::new(win::crop_resample_bgra(w, h, &f, W, H, k.crop)),
        };
        tx.send(Event::Frame(frame.clone())).map_err(|_| ())?;
        list.push(frame);
    }
    let duration = (list.len() as u64) * step;
    if duration == 0 {
        return Err(());
    }
    tx.send(Event::Loop(list, duration)).map_err(|_| ())
}

#[cfg(not(feature = "study"))]
fn decode(
    k: &Request,
    initial: bool,
    flag: &Arc<AtomicBool>,
    tx: &SyncSender<Event>,
) -> Result<(), ()> {
    use std::{
        io::{BufRead, BufReader, Read},
        os::windows::process::CommandExt,
        process::{Command, Stdio},
    };
    // Local file and stdout only. Don't log stderr: showinfo and the demuxer can
    // include paths and metadata. Timestamps are paired to raw frames by number.
    let cap = u64::from(k.cap) * 1_000_000;
    let rate = 100. / f64::from(k.speed);
    let mut base = 0u64;
    let mut poster = initial;
    loop {
        if flag.load(Ordering::Acquire) {
            return Err(());
        }
        let mut cmd = Command::new(crate::ffmpeg_setup::resolve_ffmpeg_bin());
        cmd.creation_flags(0x0800_0000)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .args([
                "-hide_banner",
                "-nostdin",
                "-nostats",
                "-loglevel",
                "info",
                "-protocol_whitelist",
                "file,pipe",
                "-threads",
                "2",
                "-filter_threads",
                "2",
                "-i",
            ])
            .arg(&k.path);
        let vf = if poster {
            cmd.args(["-frames:v", "1"]);
            "scale=1024:1024:force_original_aspect_ratio=decrease:force_divisible_by=2:flags=lanczos,format=bgra,showinfo=checksum=0".to_owned()
        } else {
            // Preserve source PTS. Without passthrough FFmpeg silently duplicates
            // unequal GIF delays to a synthetic CFR, desynchronising frame numbers.
            cmd.args(["-t", &format!("{:.6}", k.cap as f64 / rate)]);
            format!(
                "setpts=PTS-STARTPTS,{},format=bgra,showinfo=checksum=0",
                win::studio_crop_filter(k.crop, W, H)
            )
        };
        cmd.args([
            "-map",
            "0:v:0",
            "-an",
            "-sn",
            "-dn",
            "-vf",
            &vf,
            "-fps_mode",
            "passthrough",
            "-threads",
            "1",
            "-pix_fmt",
            "bgra",
            "-f",
            "rawvideo",
            "pipe:1",
        ]);
        let mut child = cmd.spawn().map_err(|_| ())?;
        let stderr = child.stderr.take().ok_or(())?;
        let mut raw = child.stdout.take().ok_or(())?;
        let (metadata, events) = mpsc::sync_channel::<(u64, u64, u32, u32)>(12);
        let parser = std::thread::spawn(move || {
            for line in BufReader::new(stderr).split(b'\n').map_while(Result::ok) {
                if !line.starts_with(b"[Parsed_showinfo_") {
                    continue;
                }
                let line = String::from_utf8_lossy(&line);
                if let Some(event) = frame_info(&line)
                    && metadata.send(event).is_err()
                {
                    break;
                }
            }
        });
        // The supervisor owns the child: a cancelled decode, broken demuxer or
        // unplugged file cannot block paint or leave FFmpeg behind indefinitely.
        let stop = flag.clone();
        let (done, finish) = mpsc::channel::<bool>();
        let watchdog = std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(60);
            loop {
                match finish.recv_timeout(Duration::from_millis(90)) {
                    Ok(true) => break,
                    Err(mpsc::RecvTimeoutError::Timeout)
                        if !stop.load(Ordering::Acquire) && Instant::now() < deadline =>
                    {
                        continue;
                    }
                    _ => {
                        let _ = child.kill();
                        break;
                    }
                }
            }
            child.wait().is_ok_and(|s| s.success())
        });
        let mut frames = vec![];
        let mut count = 0usize;
        let mut last = 0;
        let mut end = 0;
        let mut reached_cap = false;
        let mut good = true;
        while let Ok((pts, duration, w, h)) = events.recv() {
            if flag.load(Ordering::Acquire)
                || w == 0
                || h == 0
                || w > 1024
                || h > 1024
                || (!poster && (w != W || h != H))
            {
                good = false;
                break;
            }
            let mut px = vec![0u8; (w * h * 4) as usize];
            if raw.read_exact(&mut px).is_err() {
                break;
            }
            // H.264 yuv420p discards source alpha rather than blending it over
            // editor chrome. Preserve the decoded RGB even inside GIF cutouts.
            for a in px[3..].iter_mut().step_by(4) {
                *a = 255;
            }
            let picture = Arc::new(px);
            if poster {
                good = tx.send(Event::Poster(w, h, picture)).is_ok();
                count = 1;
                // -frames:v 1 still allows extra showinfo lines from the filter.
                break;
            }
            let us = if count == 0 {
                0
            } else {
                ((pts as f64 * rate).round() as u64).max(last + 1)
            };
            if us >= cap {
                reached_cap = true;
                break;
            }
            let interval = if duration > 0 {
                (duration as f64 * rate).round() as u64
            } else if count > 0 {
                us - last
            } else {
                33_333
            };
            end = us.saturating_add(interval.max(1)).min(cap);
            last = us;
            let f = Frame {
                us: base + us,
                picture,
            };
            count += 1;
            if base == 0 && count <= SHORT {
                frames.push(f.clone())
            } else {
                frames.clear();
            }
            if tx.send(Event::Frame(f)).is_err() {
                good = false;
                break;
            }
        }
        drop(raw);
        drop(events);
        let _ = done.send(good && !reached_cap);
        let ok = watchdog.join().unwrap_or(false);
        let _ = parser.join();
        if !good || count == 0 || (!ok && !reached_cap) {
            return Err(());
        }
        if poster {
            poster = false;
            continue;
        }
        if base == 0 && !frames.is_empty() {
            tx.send(Event::Loop(frames, end.max(1))).map_err(|_| ())?;
            return Ok(());
        }
        base += end.max(1);
    }
}

#[cfg(not(feature = "study"))]
fn frame_info(line: &str) -> Option<(u64, u64, u32, u32)> {
    let value = |key: &str| line.split_once(key)?.1.split_ascii_whitespace().next();
    let micros = |key: &str| {
        let v = value(key)?.parse::<f64>().ok()?;
        (v.is_finite() && v.abs() < 86400.).then(|| (v.max(0.) * 1e6).round() as u64)
    };
    let (w, h) = value(" s:")?.split_once('x')?;
    Some((
        micros("pts_time:")?,
        micros("duration_time:").unwrap_or(0),
        w.parse().ok()?,
        h.parse().ok()?,
    ))
}

// Resample the composited 408×480 stage to its *physical* pixel footprint. Area
// weighting retains fine horizontal/vertical marks. No effect on upload pixels.
pub fn fit(src: &[u8], w: u32, h: u32) -> Vec<u8> {
    if src.len() != (W * H * 4) as usize || w == 0 || h == 0 {
        return vec![];
    }
    if w == W && h == H {
        return src.to_owned();
    }
    let mut dst = vec![0u8; (w * h * 4) as usize];
    let span = |n: u32, from: u32, to: u32| {
        let lo = n * from;
        let hi = lo + from;
        ((lo / to)..hi.div_ceil(to)).map(move |k| (k, hi.min((k + 1) * to) - lo.max(k * to)))
    };
    let area = W * H;
    for y in 0..h {
        let mut row = vec![[0u32; 4]; w as usize];
        for (sy, wy) in span(y, H, h) {
            let base = (sy * W) as usize * 4;
            let source = &src[base..base + W as usize * 4];
            for (x, p) in row.iter_mut().enumerate() {
                for (sx, wx) in span(x as u32, W, w) {
                    let a = wx * wy;
                    let k = sx as usize * 4;
                    for c in 0..4 {
                        p[c] += u32::from(source[k + c]) * a;
                    }
                }
            }
        }
        let start = (y * w * 4) as usize;
        for (to, p) in dst[start..].chunks_exact_mut(4).zip(row) {
            for c in 0..4 {
                to[c] = ((p[c] + area / 2) / area) as u8;
            }
        }
    }
    dst
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn vfr_latest_only_respects_frame_duration_and_deadlines() {
        let start = Instant::now();
        for (speed, rate) in [(25, 4.), (50, 2.), (100, 1.), (200, 0.5), (300, 1. / 3.)] {
            let d = ScreenDesign {
                bg_kind: BgKind::Video,
                bg_path: "synthetic".into(),
                speed_pct: speed,
                ..Default::default()
            };
            let mut list = vec![];
            for (n, ms) in [0u64, 40, 160, 460].into_iter().enumerate() {
                list.push(Frame {
                    us: (ms as f64 * 1000. * rate) as u64,
                    picture: Arc::new(vec![n as u8]),
                });
            }
            let mut player = Player {
                request: Some(Request {
                    path: d.bg_path.clone(),
                    crop: d.crop,
                    speed,
                    cap: d.clip_secs,
                }),
                started: Some(start),
                cached: Some((list, (540_000. * rate) as u64)),
                ..Default::default()
            };
            for (ms, idx) in [
                (0, 0),
                (39, 0),
                (41, 1),
                (158, 1),
                (161, 2),
                (459, 2),
                (461, 3),
                (539, 3),
                (542, 0),
                (10 * 540 + 168, 2),
            ] {
                let t = start + Duration::from_secs_f64(ms as f64 * rate / 1000.);
                player.tick(&d, t);
                assert_eq!(player.current.as_ref().unwrap()[0], idx);
                assert!(player.due.is_some_and(|at| at > t));
            }
        }
    }
}
