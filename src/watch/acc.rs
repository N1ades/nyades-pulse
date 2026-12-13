//! Display-only, session-bound D3 accelerometer.
//! The sole RFCOMM worker routes packets here. No sockets or persistence.
use super::{
    Tlv,
    acc_api::{Phase, Request, View},
};
use serde_json::Value;
use std::time::{Duration, Instant};

const SYNC: [u8; 16] = [
    0x00, 0x01, 0x24, 0x00, 0x00, 0x00, 0x03, 0x00, 0x00, 0x00, 0xff, 0xe8, 0x00, 0x00, 0x08, 0x00,
];
fn sync_request() -> Tlv {
    Tlv::new().add(1, SYNC)
}
#[derive(Clone, Debug, PartialEq)]
struct Item {
    id: u8,
    kind: u32,
    utc: Option<bool>,
    freq: bool,
    res: f64,
}
#[derive(Default)]
struct List {
    seen: usize,
    unknown: usize,
    expected: Option<usize>,
    conflict: bool,
    rows: Vec<Item>,
}

fn number_keys(raw: &str) -> String {
    let mut out = String::new();
    let mut quoted = false;
    let mut escape = false;
    let mut char_prev = ' ';
    let mut it = raw.chars().peekable();
    while let Some(c) = it.next() {
        if quoted {
            out.push(c);
            if escape {
                escape = false
            } else if c == '\\' {
                escape = true
            } else if c == '"' {
                quoted = false;
                char_prev = c
            }
            continue;
        }
        if c == '"' {
            quoted = true
        }
        if matches!(char_prev, '{' | ',') && c.is_ascii_digit() {
            let mut ns = c.to_string();
            while it.peek().is_some_and(|x| x.is_ascii_digit()) {
                if let Some(ch) = it.next() {
                    ns.push(ch)
                }
            }
            if it.peek() == Some(&':') {
                out.push('"');
                out.push_str(&ns);
                out.push('"')
            } else {
                out.push_str(&ns)
            }
        } else {
            out.push(c)
        }
        if !c.is_whitespace() {
            char_prev = c
        }
    }
    out
}
// Android DEX43 #5901, #5922 accept unquoted numeric keys, escaped object members,
// and nested objects wrapped in string quotes. No reply is printed or stored.
fn read_json(raw: &str) -> Option<Value> {
    let json = |s: &str| {
        serde_json::from_str::<Value>(s)
            .ok()
            .filter(Value::is_object)
    };
    let normal = |s: &str| json(s).or_else(|| json(&number_keys(s)));
    if let Some(ok) = normal(raw) {
        return Some(ok);
    }
    let reduced = raw
        .replace('\\', "")
        .replace("\"{", "{")
        .replace("}\"", "}");
    if let Some(ok) = normal(&reduced) {
        return Some(ok);
    }
    let mut out = String::new();
    let mut quoted = false;
    let mut prev = ' ';
    let mut iter = reduced.chars().peekable();
    while let Some(c) = iter.next() {
        if c == '"' {
            quoted = !quoted
        }
        if !quoted && matches!(prev, '{' | ',') && (c.is_ascii_alphanumeric() || c == '_') {
            let mut key = c.to_string();
            while iter
                .peek()
                .is_some_and(|x| x.is_ascii_alphanumeric() || matches!(x, '_' | '-' | '.'))
            {
                if let Some(ch) = iter.next() {
                    key.push(ch)
                }
            }
            while iter.peek().is_some_and(|x| x.is_ascii_whitespace()) {
                iter.next();
            }
            if iter.peek() == Some(&':') {
                out.push('"');
                out.push_str(&key);
                out.push('"')
            } else {
                out.push_str(&key)
            }
        } else if !quoted && c == ',' {
            while iter.peek().is_some_and(|x| x.is_ascii_whitespace()) {
                iter.next();
            }
            if !matches!(iter.peek(), Some('}' | ']')) {
                out.push(c)
            }
        } else {
            out.push(c)
        }
        if !c.is_whitespace() {
            prev = c
        }
    }
    normal(&out)
}
fn opt_bool(v: &Value) -> Option<bool> {
    match v {
        Value::Bool(b) => Some(*b),
        Value::String(s) if s.eq_ignore_ascii_case("true") => Some(true),
        Value::String(s) if s.eq_ignore_ascii_case("false") => Some(false),
        _ => None,
    }
}
fn num(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_str()?.parse().ok())
}
// DEX43 #5913 +20/#5923 and +26: high bit SET ends this prefix.
// The constructor at #5899 stores the ending index in d, returned by #5900.
// #5916 uses the width only. It never uses the accumulated value as a length.
fn prefix_width(b: &[u8]) -> Option<usize> {
    for (i, &octet) in b.iter().take(4).enumerate() {
        if octet & 128 != 0 {
            return Some(i + 1);
        }
    }
    None
}
fn trim_key(k: &str) -> &str {
    k.trim().trim_matches('"').trim()
}
fn scalar<'a>(s: &'a str, key: &str) -> Option<&'a str> {
    let mut hits = s
        .split(',')
        .filter_map(|field| field.split_once(':'))
        .filter(|(k, _)| trim_key(k) == key);
    let val = trim_key(hits.next()?.1);
    if hits.next().is_some() || val.is_empty() {
        return None;
    }
    Some(val)
}
fn bounded_section<'a>(s: &'a str, k: &str) -> Option<(&'a str, &'a str, &'a str)> {
    let (before, beyond) = s.split_once('{')?;
    let (body, after) = beyond.rsplit_once('}')?;
    let (left, field) = before.rsplit_once(',').unwrap_or(("", before));
    let (key, sep) = field.split_once(':')?;
    if trim_key(key) != k || !trim_key(sep).is_empty() {
        return None;
    }
    let rem = after.trim_start().trim_start_matches('"').trim_start();
    if !rem.is_empty() && !rem.starts_with(',') {
        return None;
    }
    Some((left, body, rem.strip_prefix(',').unwrap_or(rem)))
}
fn projection(text: &str) -> Result<Value, &'static str> {
    // Android JSONObject accepts loose top-level metadata. Project ONLY the documented
    // PB object. Require one exact parent, one descriptor, no other nested structures,
    // a unique set of Boolean capabilities, plus unique names and fully typed scalars.
    let flat = text.replace('\\', "");
    if flat.matches('{').count() != 3 || flat.matches('}').count() != 3 {
        return Err("brace_count");
    }
    let root = flat
        .trim()
        .strip_prefix('{')
        .and_then(|v| v.strip_suffix('}'))
        .ok_or("outer_bounds")?;
    let (left, props, right) = bounded_section(root, "properties").ok_or("properties_scope")?;
    let (pre, body, post) = bounded_section(props, "2017").ok_or("descriptor_scope")?;
    let mut sensor = serde_json::Map::new();
    for k in ["sensorId", "sensorType", "resolution", "accuracy"] {
        if flat.matches(k).count() != 1 {
            return Err("non_unique_key");
        }
        let n = scalar(body, k).ok_or("scalar_not_found")?;
        if k == "resolution" {
            let f = n
                .parse::<f64>()
                .ok()
                .filter(|x| x.is_finite())
                .ok_or("bad_resolution")?;
            sensor.insert(k.into(), Value::from(f));
        } else if k == "accuracy" {
            sensor.insert(
                k.into(),
                Value::from(n.parse::<i32>().map_err(|_| "bad_accuracy")?),
            );
        } else {
            sensor.insert(
                k.into(),
                Value::from(n.parse::<u8>().map_err(|_| "bad_sensor_number")?),
            );
        }
    }
    let mut flags = serde_json::Map::new();
    for part in [pre, post] {
        for pair in part.split(',').filter(|v| !v.trim().is_empty()) {
            let (name, val) = pair.split_once(':').ok_or("bad_property")?;
            let key = trim_key(name);
            if key.is_empty()
                || !key.chars().all(|c| c.is_ascii_digit())
                || key == "2017"
                || flags.contains_key(key)
            {
                return Err("duplicate_property");
            }
            let flag = trim_key(val)
                .parse::<bool>()
                .map_err(|_| "bad_property_flag")?;
            flags.insert(key.into(), Value::Bool(flag));
        }
    }
    flags.insert("2017".into(), Value::Object(sensor));
    let mut top = serde_json::Map::new();
    top.insert("properties".into(), Value::Object(flags));
    let rest = format!("{left},{right}");
    if flat.contains("isSupportUTC") {
        if flat.matches("isSupportUTC").count() != 1 {
            return Err("ambiguous_utc");
        }
        let b = scalar(&rest, "isSupportUTC")
            .and_then(|n| n.parse::<bool>().ok())
            .ok_or("utc_metadata")?;
        top.insert("isSupportUTC".into(), Value::Bool(b));
    }
    if rest.contains("FrequencyList") {
        top.insert("FrequencyList".into(), Value::Bool(true));
    }
    Ok(Value::Object(top))
}
fn document(data: &[u8]) -> Result<Value, &'static str> {
    if data.get(1) != Some(&1) {
        return Err("non_sync");
    }
    let raw = data.get(11..).ok_or("short_header")?;
    let at = prefix_width(raw).ok_or("missing_prefix")?;
    let body = raw.get(at..).ok_or("empty_document")?;
    if body.is_empty() {
        return Err("empty_document");
    }
    let document = body.get(..body.len() - 1).ok_or("empty_document")?;
    let text = std::str::from_utf8(document)
        .map_err(|_| "encoding")?
        .trim_matches(['\0', '\r', '\n', ' ', '\t']);
    if text.matches("sensorId").count() > 1
        || text.matches("sensorType").count() > 1
        || text.matches("accuracy").count() > 1
        || text.matches("resolution").count() > 1
        || text.matches("properties").count() != 1
        || text.matches("isSupportUTC").count() > 1
    {
        return Err("ambiguous_root");
    }
    // A JSON map would silently collapse two capability flags. Check their
    // spelling before normalization, including numeric keys in quoted objects.
    let unescaped = text.replace('\\', "");
    let mut keys = std::collections::HashSet::new();
    for field in unescaped.split([',', '{']) {
        let Some((key, _)) = field.split_once(':') else {
            continue;
        };
        let key = trim_key(key);
        if !key.is_empty() && key.bytes().all(|b| b.is_ascii_digit()) && !keys.insert(key) {
            return Err("duplicate_property");
        }
    }
    if let Some(v) = read_json(text) {
        return Ok(v);
    }
    projection(text)
}
fn desc(data: &[u8]) -> Result<(Option<usize>, Option<Item>), &'static str> {
    let v = document(data)?;
    let pv = v.get("properties").ok_or("no_properties")?;
    let ptmp = if let Some(s) = pv.as_str() {
        read_json(s)
    } else {
        None
    };
    let properties = ptmp
        .as_ref()
        .unwrap_or(pv)
        .as_object()
        .ok_or("properties_object")?;
    let mut expected = 0usize;
    let mut other = false;
    for (k, v) in properties {
        if k != "2017" {
            let b = opt_bool(v).ok_or("expected_count_unknown")?;
            other = true;
            expected += usize::from(b);
        }
    }
    let count = other.then_some(expected);
    let Some(sensor) = properties.get("2017") else {
        return Ok((count, None));
    };
    let item = match sensor {
        Value::String(t) => read_json(t).ok_or("nested_object")?,
        o => o.clone(),
    };
    let id = item
        .get("sensorId")
        .and_then(num)
        .and_then(|n| u8::try_from(n).ok())
        .ok_or("id_unknown")?;
    let kind = item
        .get("sensorType")
        .and_then(num)
        .and_then(|n| u32::try_from(n).ok())
        .ok_or("type_unknown")?;
    let res = item
        .get("resolution")
        .and_then(|n| n.as_f64().or_else(|| n.as_str()?.parse().ok()))
        .filter(|x| x.is_finite())
        .ok_or("resolution_unknown")?;
    if item
        .get("accuracy")
        .and_then(|v| {
            v.as_i64()
                .and_then(|n| i32::try_from(n).ok())
                .or_else(|| v.as_str()?.parse::<i32>().ok())
        })
        .is_none()
    {
        return Err("accuracy_unknown");
    }
    let utc = match v.get("isSupportUTC") {
        Some(k) => Some(opt_bool(k).ok_or("utc_unknown")?),
        None => None,
    };
    Ok((
        count,
        Some(Item {
            id,
            kind,
            utc,
            freq: v.get("FrequencyList").is_some(),
            res,
        }),
    ))
}
impl List {
    fn ingest(&mut self, data: &[u8]) {
        if data.get(1) != Some(&1) {
            return;
        }
        self.seen += 1;
        match desc(data) {
            Ok((count, item)) => {
                if let Some(n) = count {
                    if let Some(old) = self.expected {
                        self.conflict |= old != n
                    }
                    self.expected = Some(n)
                }
                if let Some(row) = item {
                    if let Some(old) = self.rows.iter().find(|it| it.id == row.id) {
                        self.conflict |= old != &row
                    } else {
                        self.rows.push(row)
                    }
                }
            }
            Err(_) => self.unknown += 1,
        }
    }
    fn complete(&self) -> bool {
        !self.conflict
            && self.unknown == 0
            && self.expected == Some(self.rows.len())
            && self.seen > 0
            && !self.rows.is_empty()
    }
}
fn selected<'a>(list: &'a List, idle: bool) -> Option<&'a Item> {
    if !idle || !list.complete() || list.seen != list.rows.len() {
        return None;
    }
    let mut v = list.rows.iter().filter(|x| x.kind == 3);
    let x = v.next()?;
    ((1..=125).contains(&x.id) && x.res.is_finite() && x.res > 0.0 && v.next().is_none())
        .then_some(x)
}
fn be64(b: &[u8], start: usize) -> Option<u64> {
    Some(u64::from_be_bytes(
        b.get(start..start + 8)?.try_into().ok()?,
    ))
}
fn method(slot: u8, on: bool, seq: u16) -> Vec<u8> {
    let verb = if on { "ENABLE" } else { "DISABLE" };
    let body = format!("msdp_trigger_method: {verb}");
    let content = format!(
        "\0\x02SET_PARAMETER * DMSDP/1.0\r\nServiceType: 2048\r\nDataSessionID: {slot}\r\nCSeq: {seq}\r\nDataVersion: 2\r\nRate: 2\r\nContent-Type: text/parameters\r\nContent-Length: {}\r\n\r\n{body}\0",
        body.len()
    );
    content.into_bytes()
}
fn control(slot: u8, on: bool, seq: u16) -> Tlv {
    Tlv::new().add(1, method(slot, on, seq))
}
fn response(b: &[u8], slot: u8) -> Option<(u16, u16)> {
    if b.get(..2) != Some(&[0, 2]) {
        return None;
    }
    let text = std::str::from_utf8(b.get(2..)?)
        .ok()?
        .trim_end_matches('\0');
    let mut lines = text.split("\r\n");
    let mut status = lines.next()?.split_ascii_whitespace();
    if status.next()? != "DMSDP/1.0" {
        return None;
    }
    let raw_code = status.next()?;
    if raw_code.len() != 3 || !raw_code.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let code = raw_code.parse::<u16>().ok()?;
    let mut cseq = None;
    let mut slot_seen = false;
    let mut service_seen = false;
    for line in lines {
        if line.is_empty() {
            break;
        }
        if line.contains(['\r', '\n', '\0']) {
            return None;
        }
        {
            let (key, value) = line.split_once(':')?;
            if key.trim().eq_ignore_ascii_case("DataSessionID") {
                if slot_seen || value.trim().parse::<u8>().ok()? != slot {
                    return None;
                }
                slot_seen = true;
            }
            if key.trim().eq_ignore_ascii_case("ServiceType") {
                if service_seen || value.trim() != "2048" {
                    return None;
                }
                service_seen = true;
            }
            if key.trim().eq_ignore_ascii_case("CSeq") {
                if cseq.is_some() || !value.trim().bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
                cseq = Some(value.trim().parse::<u16>().ok()?);
            }
        }
    }
    Some((cseq?, code))
}

const QUIET: Duration = Duration::from_millis(450);
const CATALOG: Duration = Duration::from_secs(12);
const RESPONSE: Duration = Duration::from_millis(3200);
const BEGIN: u16 = 20_000;
const LIMIT: u16 = 30_000;

#[derive(Default)]
struct Delivery {
    tick: Option<u64>,
    utc: Option<u64>,
    first: Option<(Instant, u64)>,
}
impl Delivery {
    fn ingest(&mut self, slot: u8, payload: &[u8], now: Instant, view: &mut View) -> bool {
        if payload.first() != Some(&slot) {
            return false;
        }
        let Some(tick) = be64(payload, 1) else {
            return false;
        };
        let Some(utc) = be64(payload, 9) else {
            return false;
        };
        let Some(bytes) = payload.get(17..) else {
            return false;
        };
        if bytes.is_empty()
            || !bytes.len().is_multiple_of(6)
            || self.tick.is_some_and(|last| last >= tick)
            || self.utc.is_some_and(|last| last >= utc)
        {
            return false;
        }
        let Some(tail) = bytes.last_chunk::<6>() else {
            return false;
        };
        let axes = [
            i16::from_le_bytes([tail[0], tail[1]]),
            i16::from_le_bytes([tail[2], tail[3]]),
            i16::from_le_bytes([tail[4], tail[5]]),
        ];
        self.tick = Some(tick);
        self.utc = Some(utc);
        view.count = view.count.saturating_add((bytes.len() / 6) as u64);
        view.axes = Some(axes);
        // Only a count and a PC timestamp. The first batch contributes no
        // intervals. Reset the measurement window, not the displayed total.
        let (at, count) = *self.first.get_or_insert((now, view.count));
        let span = now.saturating_duration_since(at);
        if span >= Duration::from_millis(250) {
            let n = (view.count - count) as f64;
            view.rate_tenths = Some((n * 10. / span.as_secs_f64()).round() as u32);
        }
        if span >= Duration::from_secs(2) {
            self.first = Some((now, view.count));
        }
        true
    }
}

pub(super) struct Motion {
    pub(super) view: View,
    lease: Option<Request>,
    list: List,
    sent: bool,
    write_permit: std::cell::Cell<bool>,
    pub(super) transport_lost: bool,
    deadline: Option<Instant>,
    quiet: Option<Instant>,
    next: u16,
    slot: u8,
    started: Option<u16>,
    release: Option<u16>,
    stop_reason: Option<&'static str>,
    delivery: Delivery,
}
impl Default for Motion {
    fn default() -> Self {
        Self {
            view: View::default(),
            lease: None,
            list: List::default(),
            sent: false,
            write_permit: Default::default(),
            transport_lost: false,
            deadline: None,
            quiet: None,
            next: BEGIN,
            slot: 0,
            started: None,
            release: None,
            stop_reason: None,
            delivery: Delivery::default(),
        }
    }
}
impl Drop for Motion {
    fn drop(&mut self) {
        if let Some(req) = self.lease.take() {
            req.finish();
        }
    }
}
impl Motion {
    pub(super) fn supported(&mut self) {
        if self.view.phase == Phase::Unavailable {
            self.view.phase = Phase::Ready;
        }
    }
    pub(super) fn begin(&mut self, req: Request, now: Instant) -> bool {
        if !self.view.can_start()
            || self.lease.is_some()
            || req.session == 0
            || req.cancelled()
            || self.next >= LIMIT
            || !req.claim()
        {
            if self.lease.as_ref().is_none_or(|x| x.serial != req.serial) {
                req.finish();
            }
            return false;
        }
        self.view = View {
            phase: Phase::Catalogue,
            serial: req.serial,
            ..View::default()
        };
        self.lease = Some(req);
        self.sent = false;
        self.write_permit.set(false);
        self.list = List::default();
        self.started = None;
        self.release = None;
        self.stop_reason = None;
        self.slot = 0;
        self.delivery = Delivery::default();
        self.deadline = Some(now + CATALOG);
        self.quiet = None;
        true
    }
    pub(super) fn cancelled(&self) -> bool {
        self.lease.as_ref().is_some_and(Request::cancelled)
    }
    pub(super) fn cancel(&self) {
        if let Some(r) = &self.lease {
            r.cancel();
        }
    }
    pub(super) fn bound_to(&self, session: u64) -> bool {
        self.lease.as_ref().is_some_and(|r| r.session == session)
    }
    fn clear_values(&mut self) {
        self.view.axes = None;
        self.view.rate_tenths = None;
        self.delivery = Delivery::default();
    }
    fn finish(&mut self, phase: Phase, note: &'static str) {
        self.write_permit.set(false);
        self.clear_values();
        self.view.phase = phase;
        self.view.note = note;
        self.deadline = None;
        self.quiet = None;
        self.list = List::default();
        self.slot = 0;
        if let Some(r) = self.lease.take() {
            r.finish();
        }
    }
    pub(super) fn link_lost(&mut self) {
        if self.view.active() {
            if self.started.is_some() {
                self.finish(
                    Phase::Unverified,
                    "Connection lost before Stop was verified.",
                );
            } else {
                self.finish(Phase::Blocked, "Connection lost before Start.");
            }
        }
    }
    pub(super) fn invalid(&mut self, why: &'static str) {
        match self.view.phase {
            Phase::Catalogue => self.finish(Phase::Blocked, why),
            Phase::Starting | Phase::Live => {
                self.stop_reason.get_or_insert(why);
                self.clear_values();
            }
            Phase::Stopping | Phase::Tail => self.finish(Phase::Unverified, why),
            _ => {}
        }
    }
    fn expired(&self, now: Instant) -> bool {
        self.deadline.is_some_and(|until| now >= until)
    }
    pub(super) fn step(&mut self, now: Instant) -> Option<Tlv> {
        let cancelled = self.lease.as_ref()?.cancelled();
        match self.view.phase {
            Phase::Catalogue => {
                if cancelled {
                    let pending = self.sent && self.quiet.is_none_or(|t| t > now);
                    self.finish(
                        if pending {
                            Phase::Blocked
                        } else {
                            Phase::Stopped
                        },
                        if pending {
                            "Catalogue cancelled. Reconnect before trying again."
                        } else {
                            "Cancelled before Start."
                        },
                    );
                } else if self.expired(now) {
                    self.finish(
                        Phase::Blocked,
                        "The watch did not return a complete catalogue.",
                    );
                } else if !self.sent {
                    self.sent = true;
                    self.write_permit.set(true);
                    return Some(sync_request());
                } else if self.quiet.is_some_and(|t| t <= now) {
                    let Some(sensor) = selected(&self.list, true).filter(|s| s.utc == Some(true))
                    else {
                        self.finish(
                            Phase::Blocked,
                            "No unique, compatible accelerometer in the current catalogue.",
                        );
                        return None;
                    };
                    self.slot = sensor.id;
                    self.list = List::default();
                    self.view.phase = Phase::Starting;
                    self.started = Some(self.next);
                    self.next += 1;
                    self.deadline = Some(now + RESPONSE);
                    self.write_permit.set(true);
                    return Some(control(self.slot, true, self.next - 1));
                }
            }
            Phase::Starting | Phase::Live => {
                if self.expired(now) {
                    self.stop_reason
                        .get_or_insert(if self.view.phase == Phase::Starting {
                            "Start not confirmed."
                        } else {
                            "Samples stopped arriving."
                        });
                }
                if cancelled || self.stop_reason.is_some() {
                    self.clear_values();
                    self.view.phase = Phase::Stopping;
                    self.release = Some(self.next);
                    self.next += 1;
                    self.deadline = Some(now + RESPONSE);
                    self.write_permit.set(true);
                    return Some(control(self.slot, false, self.next - 1));
                }
            }
            Phase::Stopping if self.expired(now) => self.finish(
                Phase::Unverified,
                "No matching Stop reply. Check your watch.",
            ),
            Phase::Tail if self.expired(now) => {
                let reason = self.stop_reason.unwrap_or("The watch acknowledged Stop.");
                if self.next >= LIMIT {
                    self.finish(
                        Phase::Blocked,
                        "Stop acknowledged. Reconnect to renew the command sequence.",
                    );
                } else {
                    self.finish(Phase::Stopped, reason);
                }
            }
            _ => {}
        }
        None
    }
    pub(super) fn input(&mut self, cid: u8, raw: &[u8], now: Instant) {
        if !self.view.active() {
            return;
        }
        if self.expired(now) {
            if self.view.phase != Phase::Tail {
                self.invalid("The watch reply arrived too late.");
                return;
            }
        }
        match self.view.phase {
            Phase::Catalogue => {
                if !self.sent || cid != 2 || raw.get(1) != Some(&1) {
                    self.invalid("Another sensor stream or control reply was detected.");
                    return;
                }
                self.list.ingest(raw);
                if self.list.unknown != 0
                    || self.list.conflict
                    || self.list.seen > 125
                    || self.list.seen != self.list.rows.len()
                    || self
                        .list
                        .expected
                        .is_some_and(|n| n == 0 || n > 125 || n < self.list.seen)
                {
                    self.invalid("Incomplete or conflicting sensor descriptions.");
                    return;
                }
                if self.list.complete() {
                    self.quiet = Some(now + QUIET);
                }
            }
            Phase::Starting | Phase::Live | Phase::Stopping | Phase::Tail => {
                if cid == 2 {
                    let Some((seq, code)) = response(raw, self.slot) else {
                        self.invalid("Could not verify the control reply.");
                        return;
                    };
                    if self.view.phase == Phase::Starting && self.started == Some(seq) {
                        if code != 200 {
                            self.invalid("Start was declined.");
                            return;
                        }
                        if self.stop_reason.is_none() {
                            self.view.phase = Phase::Live;
                            self.deadline = Some(now + RESPONSE);
                        }
                    } else if self.view.phase == Phase::Stopping && self.release == Some(seq) {
                        if code != 200 {
                            self.invalid("The watch declined Stop.");
                            return;
                        }
                        self.view.phase = Phase::Tail;
                        self.deadline = Some(now + QUIET);
                    } else if seq >= self.next {
                        self.invalid("Control sequence did not match.");
                    }
                    return;
                }
                if cid != 1 || raw.first() != Some(&self.slot) {
                    self.invalid("Unexpected sensor stream.");
                    return;
                }
                if self.view.phase == Phase::Tail {
                    self.invalid("Samples arrived after the Stop reply.");
                    return;
                }
                if self.view.phase != Phase::Live
                    || self.stop_reason.is_some()
                    || self.lease.as_ref().is_none_or(Request::cancelled)
                {
                    return;
                }
                if self.delivery.ingest(self.slot, raw, now, &mut self.view) {
                    self.deadline = Some(now + RESPONSE);
                } else {
                    self.invalid("Invalid or out-of-order motion frame.");
                }
            }
            _ => {}
        }
    }
    pub(super) fn withdraw_before_write(&mut self) -> bool {
        if self.cancelled()
            && self.write_permit.get()
            && matches!(self.view.phase, Phase::Catalogue | Phase::Starting)
        {
            // No ENABLE was written. Preserve the command sequence in pairs.
            if let Some(n) = self.started.take() {
                self.next = n;
            }
            self.finish(Phase::Stopped, "Cancelled before Start.");
            return true;
        }
        false
    }
    pub(super) fn permits(&self, raw: &[u8]) -> bool {
        let expected = match (self.view.phase, self.started, self.release) {
            (Phase::Catalogue, None, None) if self.sent => sync_request(),
            (Phase::Starting, Some(n), None) => control(self.slot, true, n),
            (Phase::Stopping, Some(_), Some(n)) => control(self.slot, false, n),
            _ => return false,
        };
        self.lease.is_some() && raw == expected.serialize() && self.write_permit.replace(false)
    }
}
#[cfg(test)]
#[path = "acc_tests.rs"]
pub(super) mod tests;
#[cfg(feature="arm-source")]
#[path="arm.rs"]
pub(super) mod arm;
