//! Only in-memory categories and elapsed times for the most recent pulse.
//! No notification IDs, packet bytes, external text or durable serialization.
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ResultKind {
    Matched,
    Ordered,
    Refused,
    UnlinkedOk,
    UnlinkedRefusal,
    MissingResult,
    OtherId,
    OtherStage,
    WrongApp,
    Multiple,
    Malformed,
    Late,
    Timeout,
    Canceled,
    NotSent,
    LinkLost,
    Sent,
}
impl ResultKind {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Matched => "OK",
            Self::Ordered => "OK by order",
            Self::Refused => "Rejected",
            Self::UnlinkedOk => "OK, not linked",
            Self::UnlinkedRefusal => "Error, not linked",
            Self::MissingResult => "No result code",
            Self::OtherId => "Other notification",
            Self::OtherStage => "Other step",
            Self::WrongApp => "Other app",
            Self::Multiple => "Multiple replies",
            Self::Malformed => "Invalid reply",
            Self::Late => "Late reply",
            Self::Timeout => "No reply",
            Self::Canceled => "Canceled",
            Self::NotSent => "Not sent",
            Self::LinkLost => "Link lost",
            Self::Sent => "Sent",
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Observation {
    pub result: ResultKind,
    pub ms: u64,
}
impl Observation {
    pub(crate) fn new(result: ResultKind, elapsed: Duration) -> Self {
        Self {
            result,
            ms: u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX),
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Stage {
    Start,
    End,
    Idle,
    Dismiss,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) struct Trace {
    pub start: Option<Observation>,
    pub end: Option<Observation>,
    pub idle: Option<Observation>,
    pub dismiss: Option<Observation>,
}
impl Trace {
    pub(crate) fn note(&mut self, phase: Stage, result: Observation) {
        match phase {
            Stage::Start => {
                *self = Self {
                    start: Some(result),
                    ..Self::default()
                }
            }
            Stage::End => {
                *self = Self {
                    start: self.start,
                    end: Some(result),
                    ..Self::default()
                }
            }
            Stage::Idle => self.idle = Some(result),
            Stage::Dismiss => self.dismiss = Some(result),
        }
    }
    pub(crate) fn any(&self) -> bool {
        self.start.is_some() || self.end.is_some()
    }
}
