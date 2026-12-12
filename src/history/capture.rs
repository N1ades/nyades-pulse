//! Only typed observations cross this boundary. No notification text, device
//! addresses, transport packets or credentials can be serialized as history.
use super::Metric;
use crate::{
    crypto,
    proto::{self, Tlv},
};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i64)]
pub(crate) enum Source {
    Battery = 0x0108,
    Activity = 0x0703,
    Archive = 0x070b,
    Direct = 0x1903,
    Interval = 0x1905,
    Power = 0x3401,
    WithoutRequest = 0x11903,
    Periodic = 0x21903,
    Calculated = 0x11905, // local estimate; not a new wire command
}

impl Source {
    pub(super) fn label(id: i64) -> Option<&'static str> {
        [
            (Self::Battery, "Watch status"),
            (Self::Activity, "Activity total"),
            (Self::Archive, super::ARCHIVE),
            (Self::Direct, "Live HR"),
            (Self::WithoutRequest, super::UNSOLICITED),
            (Self::Periodic, super::PERIODIC),
            (Self::Interval, "Live RR"),
            (Self::Power, "Watch event"),
            (Self::Calculated, "From RR"),
        ]
        .into_iter()
        .find_map(|(source, label)| (source as i64 == id).then_some(label))
    }
}

#[derive(Clone, Debug)]
pub(super) struct Reading {
    pub metric: Metric,
    pub value: i64,
    pub source: Source,
    pub quality: Option<u8>,
    pub measured_ms: Option<i64>,
    pub archive_key: Option<[u8; 32]>,
}

#[derive(Clone, Debug)]
pub(crate) struct Batch {
    // The writer salts this digest per database. Never store the address.
    pub(super) device: Option<[u8; 32]>,
    pub(super) received_ms: i64,
    pub(super) rows: Vec<Reading>,
}

impl Batch {
    pub(crate) fn new(device: &str) -> Self {
        let received_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .ok()
            .and_then(|t| i64::try_from(t.as_millis()).ok())
            .unwrap_or(-1);
        let device = crypto::sha256(device.as_bytes()).ok();
        Self {
            device,
            received_ms,
            rows: Vec::new(),
        }
    }

    pub(crate) fn push(&mut self, metric: Metric, value: i64, source: Source) {
        self.rows.push(Reading {
            metric,
            value,
            source,
            quality: None,
            measured_ms: None,
            archive_key: None,
        });
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    pub(crate) fn reported(
        device: &str,
        data: &Tlv,
        source: Source,
        requested_at: Option<u32>,
    ) -> (Self, Option<u16>) {
        let mut batch = Self::new(device);
        let mut current = None;
        for report in proto::hr_reports(data) {
            let measured_ms = report.epoch.map(|t| i64::from(t) * 1000);
            let fresh = !report.invalid_time
                && measured_ms.is_none_or(|t| {
                    t <= batch.received_ms.saturating_add(300_000)
                        && batch.received_ms.saturating_sub(t) < 40_000
                });
            if source == Source::Periodic
                && (!fresh
                    || requested_at.is_none()
                    || report.epoch.is_some_and(|t| Some(t) < requested_at))
            {
                continue;
            }
            if measured_ms.is_some_and(|t| t > batch.received_ms.saturating_add(300_000)) {
                continue;
            }
            batch.rows.push(Reading {
                metric: Metric::Bpm,
                value: i64::from(report.bpm),
                source,
                quality: report.credibility,
                measured_ms,
                archive_key: None,
            });
            if fresh && current.is_none() {
                current = Some(report.bpm);
            }
            if source == Source::Periodic {
                break;
            }
        }
        (batch, current)
    }

    #[cfg(test)]
    pub(crate) fn direct(device: &str, values: &[u16]) -> Self {
        let mut batch = Self::new(device);
        for &value in values {
            batch.push(Metric::Bpm, i64::from(value), Source::Direct);
        }
        batch
    }

    pub(crate) fn intervals(device: &str, incoming: &[(u16, Option<u8>)]) -> (Self, Vec<u16>) {
        let mut batch = Self::new(device);
        let mut valid = Vec::new();
        // Keep the received order and score even if a reading does not meet
        // the live indicator's SQI threshold. Do not invent a missing score.
        for &(rr, quality) in incoming {
            if !(350..=1500).contains(&rr) {
                continue;
            }
            batch.rows.push(Reading {
                metric: Metric::Rr,
                value: i64::from(rr),
                quality,
                source: Source::Interval,
                measured_ms: None,
                archive_key: None,
            });
            if quality.is_some_and(|q| q >= 50) {
                valid.push(rr);
            }
        }
        (batch, valid)
    }

    pub(crate) fn power(device: &str, data: &[u8]) -> Self {
        let mut batch = Self::new(device);
        if let Some(value) = proto::json_i64(data, "powerValue").filter(|n| (0..=100).contains(n)) {
            batch.push(Metric::Battery, value, Source::Power);
        }
        for (key, metric) in [
            ("chargingStatus", Metric::Charging),
            ("wearingStatus", Metric::Wearing),
        ] {
            if let Some(state) = proto::json_str(data, key)
                && (state.eq_ignore_ascii_case("ON") || state.eq_ignore_ascii_case("OFF"))
            {
                batch.push(
                    metric,
                    i64::from(state.eq_ignore_ascii_case("ON")),
                    Source::Power,
                );
            }
        }
        batch
    }

    pub(crate) fn totals(device: &str, tlv: &Tlv) -> (Self, [Option<u32>; 3]) {
        let mut batch = Self::new(device);
        let fields = proto::fitness_fields(tlv);
        for (metric, value) in [Metric::Steps, Metric::Calories, Metric::Distance]
            .into_iter()
            .zip(fields)
        {
            if let Some(value) = value {
                batch.push(metric, i64::from(value), Source::Activity);
            }
        }
        (batch, fields)
    }

    pub(crate) fn archive(device: &str, index: u16, tlv: &Tlv) -> (Self, (Option<u8>, Option<u8>)) {
        let mut batch = Self::new(device);
        let (mut latest_o2, mut latest_rest) = (None, None);
        proto::visit_health_samples(tlv, |position, bytes, sample| {
            let measured_ms = sample
                .epoch
                .map(|t| i64::from(t) * 1000)
                .filter(|&t| t <= batch.received_ms.saturating_add(300_000));
            // Preserve the established status filters. The archive is separate:
            // a historical dynamic BPM is never a live tracker or OSC update.
            latest_o2 = sample.oxygen.filter(|&o| o >= 70).or(latest_o2);
            latest_rest = sample
                .rest
                .or(sample.legacy_rest)
                .filter(|r| (35..=140).contains(r))
                .or(latest_rest);
            for (field, metric, value) in [
                (5u8, Metric::RestingHr, sample.legacy_rest),
                (6, Metric::Bpm, sample.bpm),
                (8, Metric::Spo2, sample.oxygen),
                (9, Metric::RestingHr, sample.rest),
            ] {
                let Some(value) = value else {
                    continue;
                };
                // Archive BPM without a validated timestamp cannot become a
                // graph sample at the time of a sync. Never fabricate its age.
                if metric == Metric::Bpm && measured_ms.is_none() {
                    continue;
                }
                let mut basis = Vec::new();
                if let Some(t) = measured_ms {
                    // A rolling query can return this record at a different
                    // position and even with a different base timestamp.
                    basis.extend(*b"utc");
                    basis.extend(t.to_be_bytes());
                    basis.extend([field, value]);
                } else {
                    basis.extend(index.to_be_bytes());
                    basis.extend((position as u64).to_be_bytes());
                    basis.extend(bytes);
                    if field == 5 {
                        basis.extend(*b"old-rest");
                    }
                }
                batch.rows.push(Reading {
                    metric,
                    value: i64::from(value),
                    source: Source::Archive,
                    quality: None,
                    measured_ms,
                    archive_key: crypto::sha256(&basis).ok(),
                });
            }
        });
        (batch, (latest_o2, latest_rest))
    }
}
