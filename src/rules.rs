//! Declarative local rules. No script interpreter, address patterns or discovery.
use crate::{
    config::{OscParamType, Settings},
    contact::BODY_ZONES,
    osc::{self, OscVal},
};
use std::fmt::Write as _;

pub const MAX_RULES: usize = 8;
pub const MAX_PER_SECOND: usize = 32;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Source {
    Zone(usize),
    Bpm,
    Average,
    Battery,
    Hrv,
    Beat,
    Link,
    Steps,
    Calories,
}

impl Source {
    pub const ALL: [Self; 16] = [
        Self::Zone(0),
        Self::Zone(1),
        Self::Zone(2),
        Self::Zone(3),
        Self::Zone(4),
        Self::Zone(5),
        Self::Zone(6),
        Self::Zone(7),
        Self::Bpm,
        Self::Average,
        Self::Battery,
        Self::Hrv,
        Self::Beat,
        Self::Link,
        Self::Steps,
        Self::Calories,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Zone(z) => BODY_ZONES.get(z).map_or("Unknown", |v| v.0),
            Self::Bpm => "Heart rate",
            Self::Average => "Average BPM",
            Self::Battery => "Battery %",
            Self::Hrv => "HRV (ms)",
            Self::Beat => "HR update",
            Self::Link => "Watch link",
            Self::Steps => "Steps",
            Self::Calories => "Calories",
        }
    }
    fn key(self) -> &'static str {
        const KEYS: [&str; 16] = [
            "z0", "z1", "z2", "z3", "z4", "z5", "z6", "z7", "bpm", "avg", "bat", "hrv", "beat",
            "link", "steps", "kcal",
        ];
        Self::ALL
            .iter()
            .position(|v| *v == self)
            .and_then(|i| KEYS.get(i))
            .copied()
            .unwrap_or("")
    }
    pub fn suggested(self) -> f32 {
        match self {
            Self::Zone(_) => 0.65,
            Self::Bpm | Self::Average => 100.,
            Self::Battery => 20.,
            Self::Hrv => 40.,
            Self::Beat | Self::Link => 0.5,
            Self::Steps => 10000.,
            Self::Calories => 500.,
        }
    }
    pub fn max(self) -> f32 {
        match self {
            Self::Zone(_) | Self::Beat | Self::Link => 1.,
            Self::Bpm | Self::Average => 300.,
            Self::Battery => 100.,
            Self::Hrv => 1500.,
            Self::Steps | Self::Calories => 1_000_000.,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Condition {
    Rise,
    Fall,
    Both,
    Change,
}
impl Condition {
    pub const ALL: [Self; 4] = [Self::Rise, Self::Fall, Self::Both, Self::Change];
    pub fn label(self) -> &'static str {
        match self {
            Self::Rise => "Rising",
            Self::Fall => "Falling",
            Self::Both => "Both edges",
            Self::Change => "Any change",
        }
    }
    fn key(self) -> &'static str {
        match self {
            Self::Rise => "rise",
            Self::Fall => "fall",
            Self::Both => "both",
            Self::Change => "change",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mapping {
    Fixed,
    State,
    Source,
}
impl Mapping {
    pub const ALL: [Self; 3] = [Self::Fixed, Self::State, Self::Source];
    pub fn label(self) -> &'static str {
        match self {
            Self::Fixed => "Fixed",
            Self::State => "Above / below",
            Self::Source => "Source value",
        }
    }
    fn key(self) -> &'static str {
        match self {
            Self::Fixed => "fixed",
            Self::State => "state",
            Self::Source => "source",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Rule {
    pub enabled: bool,
    pub source: Source,
    pub when: Condition,
    pub threshold: f32,
    pub kind: OscParamType,
    pub mapping: Mapping,
    // Preserve 32-bit integers exactly rather than round-tripping through f32.
    pub literal: String,
    pub cooldown_ms: u16,
    pub address: String,
}

impl Rule {
    pub fn example(index: usize) -> Self {
        Self {
            enabled: false,
            source: Source::Zone(0),
            when: Condition::Both,
            threshold: 0.65,
            kind: OscParamType::Bool,
            mapping: Mapping::State,
            literal: "1".into(),
            cooldown_ms: 250,
            address: format!("/avatar/parameters/Pulse/Touch{}", index + 1),
        }
    }
    pub fn type_name(&self) -> &'static str {
        match self.kind {
            OscParamType::Float => "Float",
            OscParamType::Int => "Int",
            OscParamType::Bool => "Bool",
        }
    }
    pub fn literal_error(&self, literal: &str) -> Option<&'static str> {
        let mut row = self.clone();
        literal.clone_into(&mut row.literal);
        if row.fixed().is_some() {
            None
        } else {
            Some(match self.kind {
                OscParamType::Bool => "Use true or false (1 or 0).",
                OscParamType::Int => "Use a signed 32-bit integer.",
                OscParamType::Float => "Enter a finite number, e.g. 0.75.",
            })
        }
    }
    fn fixed(&self) -> Option<OscVal> {
        match self.kind {
            OscParamType::Bool => match self.literal.as_str() {
                "1" | "true" => Some(OscVal::Bool(true)),
                "0" | "false" => Some(OscVal::Bool(false)),
                _ => None,
            },
            OscParamType::Int => self.literal.parse().ok().map(OscVal::Int),
            OscParamType::Float => self
                .literal
                .parse::<f32>()
                .ok()
                .filter(|v| v.is_finite())
                .map(OscVal::Float),
        }
    }
    fn value(&self, raw: f32, high: bool) -> Option<OscVal> {
        let v = match self.mapping {
            Mapping::Fixed => return self.fixed(),
            Mapping::State => f32::from(u8::from(high)),
            Mapping::Source => raw,
        };
        match self.kind {
            OscParamType::Bool => Some(OscVal::Bool(high)),
            OscParamType::Int => Some(OscVal::Int(v.round() as i32)),
            OscParamType::Float => Some(OscVal::Float(v)),
        }
    }
    pub fn check_fields(&self) -> Result<(), &'static str> {
        if !Source::ALL.contains(&self.source) {
            return Err("Choose an available input.");
        }
        if !(self.threshold > 0. && self.threshold <= self.source.max()) {
            return Err("Threshold must be above zero and within the input range.");
        }
        if !(50..=60_000).contains(&self.cooldown_ms) {
            return Err("Use a cooldown of 50 to 60000 ms.");
        }
        if let Some(reason) = self.literal_error(&self.literal) {
            return Err(reason);
        }
        if !exact_address(&self.address) {
            return Err("Use an exact OSC path, e.g. /bridge/touch. No commands or wildcards.");
        }
        Ok(())
    }
    pub fn check(&self, cfg: &Settings, slot: usize, port: u16) -> Result<(), &'static str> {
        self.check_fields()?;
        if port == 0 || port == cfg.contact.port {
            return Err("Choose a local output port different from the touch input.");
        }
        if cfg.contact.zones.iter().any(|z| z.address == self.address) {
            return Err("This is a receiver address. Choose a different output.");
        }
        if port == cfg.osc.port && osc::legacy_writes(&cfg.osc, &self.address) {
            return Err("Already sent by a Pulse pack or custom route. Use another address.");
        }
        if cfg
            .rules
            .rows
            .iter()
            .enumerate()
            .any(|(i, r)| i != slot && r.enabled && self.enabled && r.address == self.address)
        {
            return Err("Another active rule uses this output. Disable it or change the address.");
        }
        if let Source::Zone(z) = self.source {
            if cfg.contact.ambiguous(z) {
                return Err("This input is ambiguous. Fix the two matching receiver addresses.");
            }
            if self.enabled && !cfg.contact.zones.get(z).is_some_and(|r| r.enabled) {
                return Err("Enable the source zone in Touch first. Watch alerts can stay off.");
            }
            if let Some(zone) = cfg.contact.zones.get(z)
                && osc::legacy_writes(&cfg.osc, &zone.address)
            {
                return Err("A Pulse pack writes this zone. Choose another receiver address.");
            }
        }
        Ok(())
    }
    fn decode(row: &str) -> Option<Self> {
        let parts: Vec<_> = row.split('|').collect();
        let [on, src, cond, n, ty, map, literal, ms, addr] = parts.as_slice() else {
            return None;
        };
        let row = Self {
            enabled: match *on {
                "1" => true,
                "0" => false,
                _ => return None,
            },
            source: Source::ALL.into_iter().find(|s| s.key() == *src)?,
            when: Condition::ALL.into_iter().find(|s| s.key() == *cond)?,
            threshold: n.parse().ok()?,
            kind: match *ty {
                "i" => OscParamType::Int,
                "b" => OscParamType::Bool,
                "f" => OscParamType::Float,
                _ => return None,
            },
            mapping: Mapping::ALL.into_iter().find(|s| s.key() == *map)?,
            literal: (*literal).into(),
            cooldown_ms: ms.parse().ok()?,
            address: (*addr).into(),
        };
        row.check_fields().ok().map(|()| row)
    }
}

pub fn exact_address(s: &str) -> bool {
    s.len() <= 140
        && s.strip_prefix('/').is_some_and(|tail| {
            let prefix = tail.split('/').next().unwrap_or("").to_ascii_lowercase();
            let first = prefix.as_str();
            !matches!(first, "input" | "tracking" | "chatbox")
                && !(first == "avatar" && !s.starts_with("/avatar/parameters/"))
                && tail.split('/').all(|segment| {
                    !matches!(segment, "" | "." | "..")
                        && segment.bytes().all(|b| {
                            b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-' | b'$')
                        })
                })
        })
}

#[derive(Clone, Debug, PartialEq)]
pub struct RuleBook {
    pub live: bool,
    pub port: u16,
    pub rows: Vec<Rule>,
    pub invalid_file: bool,
}
impl Default for RuleBook {
    fn default() -> Self {
        Self {
            live: false,
            port: 9000,
            rows: Vec::new(),
            invalid_file: false,
        }
    }
}
impl RuleBook {
    pub fn parse_line(&mut self, key: &str, val: &str) {
        match key {
            "rules_live" => match val {
                "1" => self.live = true,
                "0" => self.live = false,
                _ => self.invalid_file = true,
            },
            "rule_port" => {
                if let Ok(port @ 1..) = val.parse::<u16>() {
                    self.port = port
                } else {
                    self.invalid_file = true
                }
            }
            "rule" => {
                if self.rows.len() < MAX_RULES
                    && let Some(row) = Rule::decode(val)
                {
                    self.rows.push(row)
                } else {
                    self.invalid_file = true
                }
            }
            _ => {}
        }
    }
    pub fn write(&self, out: &mut String) {
        let _ = writeln!(
            out,
            "rules_live={}\nrule_port={}",
            u8::from(self.live),
            self.port
        );
        for r in &self.rows {
            if r.check_fields().is_ok() {
                let _ = writeln!(
                    out,
                    "rule={}|{}|{}|{}|{}|{}|{}|{}|{}",
                    u8::from(r.enabled),
                    r.source.key(),
                    r.when.key(),
                    r.threshold,
                    r.kind.key(),
                    r.mapping.key(),
                    r.literal,
                    r.cooldown_ms,
                    r.address
                );
            }
        }
    }
}

use std::{
    collections::VecDeque,
    net::{Ipv4Addr, UdpSocket},
    time::{Duration, Instant},
};

fn display(v: OscVal) -> String {
    match v {
        OscVal::Bool(b) => b.to_string(),
        OscVal::Int(i) => i.to_string(),
        OscVal::Float(f) => f.to_string(),
    }
}

#[derive(Default, Debug)]
struct Memory {
    high: Option<bool>,
    previous: Option<f32>,
    last: Option<Instant>,
    sent: Option<OscVal>,
    pending: Option<OscVal>,
    rate_limited: bool,
    retry: bool,
    warming: bool,
}

impl Memory {
    fn observe(&mut self, r: &Rule, raw: f32) -> Option<OscVal> {
        if !raw.is_finite() || !(0.0..=r.source.max()).contains(&raw) {
            return None;
        }
        let above = raw >= r.threshold;
        let old = self.high;
        // A zone first seen held isn't a new touch. Wait for a low sample.
        if old.is_none() && matches!(r.source, Source::Zone(_)) && above {
            return None;
        }
        let prior = self.previous.replace(raw);
        self.high = Some(above);
        let edge = old? != above;
        let matched = match r.when {
            Condition::Rise => edge && above,
            Condition::Fall => edge && !above,
            Condition::Both => edge,
            Condition::Change => prior != Some(raw),
        };
        matched.then(|| r.value(raw, above)).flatten()
    }
    fn schedule(&mut self, r: &Rule, value: OscVal, now: Instant) {
        let follow =
            matches!(r.when, Condition::Change | Condition::Both) && r.mapping != Mapping::Fixed;
        if self.pending != Some(value) {
            self.rate_limited = false;
            self.retry = false;
        }
        if follow {
            // The final low state must survive a release inside the cooldown.
            self.pending = (self.sent != Some(value)).then_some(value);
        } else if self.due(r, now) {
            self.pending = Some(value);
        }
    }
    fn due(&self, r: &Rule, now: Instant) -> bool {
        self.last.is_none_or(|t| {
            now.saturating_duration_since(t) >= Duration::from_millis(u64::from(r.cooldown_ms))
        })
    }
}

impl Rule {
    /// Deliberately uses the real comparator and type conversion on an isolated state.
    pub fn preview(&self) -> Option<String> {
        self.check_fields().ok()?;
        let mut state = Memory::default();
        let demo = if matches!(self.source, Source::Zone(_) | Source::Link | Source::Beat) {
            1.
        } else {
            self.threshold
        };
        let values: Vec<String> = [0., demo, 0.]
            .into_iter()
            .filter_map(|v| state.observe(self, v))
            .map(display)
            .collect();
        (!values.is_empty()).then(|| values.join(" → "))
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Diagnostics {
    pub active: usize,
    pub sent: u64,
    pub limited: u64,
    pub failed: u64,
    pub last: String,
    pub problem: Option<&'static str>,
}

#[derive(Default)]
pub struct Program {
    seen: Option<Settings>,
    rows: Vec<(Rule, Memory)>,
    pub stats: Diagnostics,
    sender: Option<UdpSocket>,
    port: u16,
    recent: VecDeque<Instant>,
    next_row: usize,
    pub echo_mask: u8,
}
impl Program {
    #[cfg(test)]
    pub fn configure(&mut self, cfg: &Settings) -> bool {
        self.configure_ingress(cfg, false)
    }

    pub fn drained(&mut self) {
        for (_, state) in &mut self.rows {
            state.warming = false;
        }
    }

    pub fn configure_ingress(&mut self, cfg: &Settings, backlog: bool) -> bool {
        if self.seen.as_ref().is_some_and(|s| {
            s.rules == cfg.rules
                && s.contact.zones == cfg.contact.zones
                && s.contact.port == cfg.contact.port
                && s.osc.flags == cfg.osc.flags
                && s.osc.custom_routes == cfg.osc.custom_routes
                && s.osc.port == cfg.osc.port
        }) {
            return false;
        }
        let prev = self.seen.replace(cfg.clone());
        self.echo_mask = 0;
        for (i, z) in cfg.contact.zones.iter().enumerate() {
            if z.enabled && osc::legacy_writes(&cfg.osc, &z.address) {
                self.echo_mask |= 1 << i;
            }
        }
        self.port = cfg.rules.port;
        let mut old = std::mem::take(&mut self.rows);
        let mut new_zone = false;
        self.stats.active = 0;
        self.stats.last.clear();
        self.stats.problem = None;
        if cfg.rules.invalid_file {
            self.stats.problem = Some("Invalid stored rules. Review and apply before enabling.");
        } else if cfg.rules.live {
            for (i, row) in cfg
                .rules
                .rows
                .iter()
                .take(MAX_RULES)
                .enumerate()
                .filter(|(_, r)| r.enabled)
            {
                match row.check(cfg, i, self.port) {
                    Ok(()) => {
                        let same_receiver = prev.as_ref().is_some_and(|s| {
                            s.rules.port == self.port
                                && match row.source {
                                    Source::Zone(z) => {
                                        s.contact.port == cfg.contact.port
                                            && s.contact.zones.get(z) == cfg.contact.zones.get(z)
                                    }
                                    _ => true,
                                }
                        });
                        let memory = if same_receiver
                            && let Some(n) = old.iter().position(|(r, _)| r == row)
                        {
                            old.swap_remove(n).1
                        } else {
                            let zone = matches!(row.source, Source::Zone(_));
                            new_zone |= zone;
                            Memory {
                                warming: backlog && zone,
                                ..Default::default()
                            }
                        };
                        self.rows.push((row.clone(), memory));
                    }
                    Err(reason) => self.stats.problem = Some(reason),
                }
            }
        }
        self.stats.active = self.rows.len();
        if self.rows.is_empty() {
            self.sender = None;
        }
        new_zone
    }

    pub fn reads_zones(&self) -> bool {
        self.rows
            .iter()
            .any(|(r, _)| matches!(r.source, Source::Zone(_)))
    }

    pub fn clear(&mut self, scope: Option<Source>) {
        for (r, m) in &mut self.rows {
            if scope.is_none_or(|s| s == r.source) {
                // Invalidate queued values and edge history while retaining rate limits.
                *m = Memory {
                    last: m.last,
                    warming: m.warming,
                    ..Default::default()
                };
            }
        }
    }

    pub fn sample(&mut self, src: Source, raw: f32, now: Instant) {
        for (r, m) in &mut self.rows {
            if r.source == src
                && !m.warming
                && let Some(value) = m.observe(r, raw)
            {
                m.schedule(r, value, now);
            }
        }
        // Normally flush this source immediately. At saturation, wait for the
        // end-of-tick round-robin *after* all sensors have had their updates.
        // Otherwise the first busy source steals each freed slot indefinitely.
        if self.recent.len() < MAX_PER_SECOND {
            self.flush_scope(now, Some(src));
        }
    }

    pub fn flush(&mut self, now: Instant) {
        self.flush_scope(now, None);
    }

    fn flush_scope(&mut self, now: Instant, scope: Option<Source>) {
        while self
            .recent
            .front()
            .is_some_and(|t| now.saturating_duration_since(*t) >= Duration::from_secs(1))
        {
            self.recent.pop_front();
        }
        let len = self.rows.len();
        let start = self.next_row;
        for step in 0..len {
            let index = (start + step) % len;
            let (r, m) = &mut self.rows[index];
            if scope.is_some_and(|s| s != r.source) || !m.due(r, now) {
                continue;
            }
            let Some(v) = m.pending else { continue };
            if self.recent.len() >= MAX_PER_SECOND {
                if !m.rate_limited {
                    self.stats.limited = self.stats.limited.saturating_add(1);
                    m.rate_limited = true;
                }
                if !matches!(r.when, Condition::Both | Condition::Change)
                    || r.mapping == Mapping::Fixed
                {
                    m.pending = None;
                }
                continue;
            }
            self.next_row = (index + 1) % len;
            self.recent.push_back(now);
            m.last = Some(now);
            m.rate_limited = false;
            m.pending = None;
            let data = osc::encode_osc(&r.address, v);
            let result = (|| -> std::io::Result<()> {
                if self.sender.is_none() {
                    let s = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
                    s.set_nonblocking(true)?;
                    self.sender = Some(s);
                }
                let s = self
                    .sender
                    .as_ref()
                    .ok_or(std::io::Error::other("No output socket"))?;
                if s.send_to(&data, (Ipv4Addr::LOCALHOST, self.port))? != data.len() {
                    return Err(std::io::Error::other("Incomplete UDP send"));
                }
                Ok(())
            })();
            match result {
                Ok(()) => {
                    m.sent = Some(v);
                    self.stats.sent = self.stats.sent.saturating_add(1);
                    self.stats.last =
                        format!("UDP sent: {}  {} {}", r.address, r.type_name(), display(v));
                }
                Err(e) => {
                    self.sender = None;
                    // A transient local backpressure error gets one rate-limited retry
                    // for the latest follow state only. Never replay a one-shot edge.
                    if e.kind() == std::io::ErrorKind::WouldBlock
                        && !m.retry
                        && matches!(r.when, Condition::Both | Condition::Change)
                        && r.mapping != Mapping::Fixed
                    {
                        m.pending = Some(v);
                        m.retry = true;
                    }
                    self.stats.failed = self.stats.failed.saturating_add(1);
                    self.stats.last = format!("UDP send failed: {e}");
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::UdpSocket;
    use std::time::{Duration, Instant};

    fn config() -> Settings {
        let mut cfg = Settings::default();
        cfg.contact.zones[0].enabled = true;
        cfg.rules.live = true;
        cfg.rules.rows.push(Rule {
            enabled: true,
            address: "/lamp".into(),
            ..Rule::example(0)
        });
        cfg
    }

    #[test]
    fn noisy_sources_do_not_starve_a_quiet_release() -> std::io::Result<()> {
        for noisy in [2, 3, 7] {
            let rx = UdpSocket::bind("127.0.0.1:0")?;
            rx.set_nonblocking(true)?;
            let mut cfg = config();
            cfg.rules.port = rx.local_addr()?.port();
            cfg.rules.rows = (0..=noisy)
                .map(|i| {
                    cfg.contact.zones[i].enabled = true;
                    let mut row = Rule {
                        source: Source::Zone(i),
                        enabled: true,
                        cooldown_ms: 50,
                        ..Rule::example(i)
                    };
                    if i < noisy {
                        row.kind = OscParamType::Float;
                        row.when = Condition::Change;
                        row.mapping = Mapping::Source;
                    }
                    row
                })
                .collect();
            let mut p = Program::default();
            p.configure(&cfg);
            let start = Instant::now();
            let quiet = Source::Zone(noisy);
            for i in 0..=noisy {
                p.sample(Source::Zone(i), 0., start);
            }
            p.sample(quiet, 1., start);
            for tick in 3..500 {
                let t = start + Duration::from_millis(tick * 20);
                for i in 0..noisy {
                    p.sample(Source::Zone(i), ((tick + 1) % 100) as f32 / 100., t);
                }
                if tick == 49 {
                    p.sample(quiet, 0., t);
                }
                p.flush(t);
                assert!(p.recent.len() <= MAX_PER_SECOND);
                if tick >= 100 {
                    assert_eq!(
                        p.rows[noisy].1.sent,
                        Some(OscVal::Bool(false)),
                        "{noisy} noisy inputs"
                    );
                }
            }
        }
        Ok(())
    }

    #[test]
    fn unrelated_edits_do_not_cancel_a_release_or_bypass_the_rate_limit() -> std::io::Result<()> {
        let rx = UdpSocket::bind("127.0.0.1:0")?;
        let mut cfg = config();
        cfg.rules.port = rx.local_addr()?.port();
        let mut p = Program::default();
        p.configure(&cfg);
        let t = Instant::now();
        p.sample(Source::Zone(0), 0., t);
        p.sample(Source::Zone(0), 1., t);
        p.sample(Source::Zone(0), 0., t + Duration::from_millis(5));
        cfg.rules.rows.push(Rule::example(3));
        cfg.contact.zones[7].enabled = true;
        cfg.osc.flags.toggle(crate::config::OscFlags::DIGITS);
        p.configure(&cfg);
        p.flush(t + Duration::from_millis(100));
        assert_eq!(p.stats.sent, 1);
        p.flush(t + Duration::from_millis(260));
        assert_eq!(p.stats.sent, 2);
        Ok(())
    }

    #[test]
    fn fixed_mapping_sends_the_same_literal_on_every_matched_change() -> std::io::Result<()> {
        let rx = UdpSocket::bind("127.0.0.1:0")?;
        let mut cfg = config();
        cfg.rules.port = rx.local_addr()?.port();
        let rule = &mut cfg.rules.rows[0];
        rule.mapping = Mapping::Fixed;
        rule.when = Condition::Change;
        let mut p = Program::default();
        p.configure(&cfg);
        let t = Instant::now();
        for i in 0..4 {
            p.sample(
                Source::Zone(0),
                f32::from((i % 2) as u8),
                t + Duration::from_millis(i * 500),
            );
        }
        assert_eq!(p.stats.sent, 3);
        Ok(())
    }

    #[test]
    fn a_different_input_cannot_flush_stale_bpm() -> std::io::Result<()> {
        let rx = UdpSocket::bind("127.0.0.1:0")?;
        let mut cfg = config();
        cfg.rules.port = rx.local_addr()?.port();
        cfg.rules.rows[0] = Rule {
            enabled: true,
            source: Source::Bpm,
            when: Condition::Change,
            kind: OscParamType::Int,
            mapping: Mapping::Source,
            threshold: 100.,
            ..Rule::example(0)
        };
        let mut p = Program::default();
        p.configure(&cfg);
        let t = Instant::now();
        p.sample(Source::Bpm, 80., t);
        p.sample(Source::Bpm, 90., t + Duration::from_millis(1));
        p.sample(Source::Bpm, 100., t + Duration::from_millis(5));
        p.sample(Source::Link, 1., t + Duration::from_millis(251));
        p.sample(Source::Bpm, 110., t + Duration::from_millis(251));
        assert!(p.stats.last.ends_with("Int 110"), "{}", p.stats.last);
        Ok(())
    }

    #[test]
    fn loop_commands_and_competing_writers_are_not_valid_destinations() {
        let mut cfg = config();
        let mut row = cfg.rules.rows[0].clone();
        for bad in [
            "",
            "/a/",
            "/x/*",
            "/x#",
            "/s/../x",
            "/a\nrule=1",
            "/x y",
            "/input/Jump",
            "/chatbox/input",
            "/INPUT/Jump",
            "/ChatBox/input",
            "/avatar/change",
            "/avatar/parameters/HR",
            "/avatar/parameters/Nyades/Contact/Head",
        ] {
            row.address = bad.into();
            assert!(row.check(&cfg, 0, 9000).is_err(), "{bad}");
        }
        row.address = "/bridge/touch".into();
        assert!(row.check(&cfg, 0, 9001).is_err());
        assert!(row.check(&cfg, 0, 9100).is_ok());
        row.address = "/avatar/parameters/Test".into();
        cfg.osc.custom_routes.push(crate::config::CustomRoute {
            address: " Test ".into(),
            source: crate::config::MetricSource::BpmRaw,
            param_type: OscParamType::Float,
            enabled: true,
        });
        assert!(row.check(&cfg, 0, 9000).is_err());
        cfg.rules.rows.push(row.clone());
        assert!(row.check(&cfg, 0, 9023).is_err());
    }

    #[test]
    fn closed_packets_use_exact_boolean_int_and_float_types() -> Result<(), &'static str> {
        let mut r = Rule::example(0);
        r.address = "/a".into();
        r.mapping = Mapping::Fixed;
        for (kind, s, expected) in [
            (OscParamType::Bool, "1", b"/a\0\0,T\0\0".as_slice()),
            (OscParamType::Bool, "false", b"/a\0\0,F\0\0".as_slice()),
            (
                OscParamType::Int,
                "-42",
                b"/a\0\0,i\0\0\xff\xff\xff\xd6".as_slice(),
            ),
            (
                OscParamType::Float,
                "0.75",
                b"/a\0\0,f\0\0\x3f\x40\0\0".as_slice(),
            ),
        ] {
            r.kind = kind;
            r.literal = s.into();
            let value = r.value(1., true).ok_or("missing typed value")?;
            assert_eq!(osc::encode_osc(&r.address, value), expected);
        }
        r.literal = "NaN".into();
        assert!(r.check_fields().is_err());
        r.kind = OscParamType::Int;
        r.literal = "2147483648".into();
        assert!(r.check_fields().is_err());
        Ok(())
    }

    #[test]
    fn opt_in_routing_and_release_coalescing_are_visible_on_a_real_loopback_socket()
    -> std::io::Result<()> {
        let rx = UdpSocket::bind("127.0.0.1:0")?;
        rx.set_nonblocking(true)?;
        let mut cfg = config();
        cfg.rules.port = rx.local_addr()?.port();
        let mut p = Program::default();
        let t = Instant::now();
        let z = Source::Zone(0);
        let mut bytes = [0u8; 32];
        cfg.rules.live = false;
        p.configure(&cfg);
        p.sample(z, 0., t);
        p.sample(z, 1., t);
        assert!(rx.recv(&mut bytes).is_err());
        cfg.rules.live = true;
        p.configure(&cfg);
        p.sample(z, 1., t);
        assert!(rx.recv(&mut bytes).is_err());
        p.sample(z, 0., t);
        p.sample(z, 1., t);
        p.sample(z, 1., t);
        let n = rx.recv(&mut bytes)?;
        assert_eq!(&bytes[..n], b"/lamp\0\0\0,T\0\0");
        p.sample(z, 0., t + Duration::from_millis(10));
        assert!(rx.recv(&mut bytes).is_err());
        p.flush(t + Duration::from_millis(250));
        let n = rx.recv(&mut bytes)?;
        assert_eq!(&bytes[..n], b"/lamp\0\0\0,F\0\0");
        assert_eq!(p.stats.sent, 2);
        p.sample(z, 1., t + Duration::from_millis(300));
        cfg.rules.live = false;
        p.configure(&cfg);
        p.flush(t + Duration::from_secs(5));
        assert!(rx.recv(&mut bytes).is_err());
        Ok(())
    }

    #[test]
    fn a_preview_does_not_send_and_global_budget_is_shared() -> std::io::Result<()> {
        let rx = UdpSocket::bind("127.0.0.1:0")?;
        rx.set_nonblocking(true)?;
        let mut cfg = config();
        cfg.rules.port = rx.local_addr()?.port();
        cfg.rules.rows = (0..8)
            .map(|i| Rule {
                enabled: true,
                cooldown_ms: 50,
                ..Rule::example(i)
            })
            .collect();
        let mut p = Program::default();
        p.configure(&cfg);
        let t = Instant::now();
        assert_eq!(cfg.rules.rows[0].preview().as_deref(), Some("true → false"));
        assert!(rx.recv(&mut [0u8; 160]).is_err());
        for i in 0..1000 {
            let at = t + Duration::from_millis(i);
            p.sample(Source::Zone(0), f32::from((i % 2) as u8), at);
            p.flush(at);
        }
        assert_eq!(p.stats.sent, 32);
        assert!(p.stats.limited > 0);
        Ok(())
    }
}
