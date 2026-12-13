//! User choices only, never an instruction to start. Do not persist IDs,
//! in-flight operations, a pending repeat, or anything that arms startup.
#[path = "watch/call_timer.rs"]
pub(crate) mod timer;
pub(crate) mod session_trace;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Pattern {
    pub on_ms: u32,
    pub gap_ms: u32,
    pub repeats: u32,
}

impl Default for Pattern {
    fn default() -> Self {
        Self {
            on_ms: 800,
            gap_ms: 650,
            repeats: 1,
        }
    }
}

impl Pattern {
    pub fn parse(raw: &str) -> Option<Self> {
        let mut values = raw.split(',');
        let on_ms = values.next()?.parse().ok()?;
        let gap_ms = values.next()?.parse().ok()?;
        let repeats = values.next()?.parse().ok()?;
        (values.next().is_none() && timer::valid_pattern(on_ms, gap_ms, repeats)).then_some(Self {
            on_ms,
            gap_ms,
            repeats,
        })
    }
    pub fn encode(self) -> String {
        format!("{},{},{}", self.on_ms, self.gap_ms, self.repeats)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Settings;
    #[test]
    fn pattern_roundtrip_is_not_an_automatic_call() {
        for raw in [
            "1,0,1",
            "99,1,6",
            "9999,10000,100",
            "4294967295,4294967295,65536",
        ] {
            let Some(p) = Pattern::parse(raw) else {
                panic!("valid pattern rejected: {raw}")
            };
            let cfg = Settings::parse(&format!("call_pattern={raw}\ncontact_cooldown_ms=0\n"));
            let reload = Settings::parse(&cfg.serialize());
            assert_eq!(reload.call, p);
            assert!(!reload.contact.active);
            assert_eq!(reload.contact.cooldown_ms, 0);
            assert_eq!(reload.call.encode(), raw);
        }
        for raw in [
            "0,1,1",
            "1,0,0",
            "1,-1,1",
            "1,0,65537",
            "5,0,10,1",
            "x",
            "4294967296,1,1",
        ] {
            assert!(Pattern::parse(raw).is_none());
        }
        assert_eq!(Settings::parse("contact_active=1").call, Pattern::default());
    }
}
