//! Strict, read-only profiles for reports Pulse already receives. The masks
//! and timestamps below match the generic Android sample reader. A feature on
//! another model is not a guarantee of data on this watch.
use super::Tlv;

fn single(tlv: &Tlv, tag: u8) -> Option<&[u8]> {
    let mut fields = tlv.items.iter().filter(|(k, _)| *k == tag);
    let value = &fields.next()?.1;
    fields.next().is_none().then_some(value.as_slice())
}

fn uint(bytes: &[u8]) -> Option<u32> {
    (1..=4)
        .contains(&bytes.len())
        .then(|| bytes.iter().fold(0u32, |v, b| (v << 8) | u32::from(*b)))
}

fn timestamp(tlv: &Tlv, tag: u8) -> Option<u32> {
    let epoch = u32::from_be_bytes(single(tlv, tag)?.try_into().ok()?);
    // Reject sentinel and obviously uninitialized watch clocks. Never apply
    // the PC timezone to a UTC timestamp before storage.
    (946_684_800..u32::MAX).contains(&epoch).then_some(epoch)
}

#[derive(Default, Debug)]
pub(crate) struct HealthSample {
    pub epoch: Option<u32>,
    pub bpm: Option<u8>,
    pub legacy_rest: Option<u8>,
    pub rest: Option<u8>,
    pub oxygen: Option<u8>,
}

fn unpack(data: &[u8]) -> Option<HealthSample> {
    // At most two mask octets in this profile. 7 is the continuation bit.
    // Unknown masks are not safe to skip: an unknown field can shift all
    // subsequent offsets. Reject the entire affected row, not its neighbours.
    let (&lo, rest) = data.split_first()?;
    let (hi, rest) = if lo & 0x80 != 0 {
        let (&hi, rest) = rest.split_first()?;
        if hi & !0x03 != 0 {
            return None;
        }
        (hi, rest)
    } else {
        (0, rest)
    };
    let skip = (lo & 0x1f).count_ones() as usize * 2;
    let mut fields = rest.get(skip..)?.iter().copied();
    let mut out = HealthSample::default();
    let valid = |v| (1..=254).contains(&v).then_some(v);
    if lo & 0x20 != 0 {
        out.legacy_rest = valid(fields.next()?);
    } // 2018
    if lo & 0x40 != 0 {
        out.bpm = valid(fields.next()?);
    } // 2002; one value, not min/max
    if hi & 0x01 != 0 {
        let raw = fields.next()?;
        out.oxygen = (1..=100).contains(&raw).then_some(raw); // 2103
    }
    if hi & 0x02 != 0 {
        out.rest = valid(fields.next()?);
    } // 2105
    fields.next().is_none().then_some(out)
}

/// 07/0B: outer 03 is a UTC base in seconds. Each 84 has its own 05 offset
/// in minutes. This is not a command to change the sampling rate.
pub(crate) fn visit_health_samples(tlv: &Tlv, mut visit: impl FnMut(usize, &[u8], HealthSample)) {
    let mut position = 0;
    for outer in containers(tlv) {
        let base = timestamp(&outer, 3);
        for (tag, bytes) in &outer.items {
            let index = position;
            position += 1;
            if *tag != 0x84 {
                continue;
            }
            let Some(row) = Tlv::parse(bytes) else {
                continue;
            };
            let Some(mut sample) = single(&row, 6).and_then(unpack) else {
                continue;
            };
            sample.epoch = single(&row, 5)
                .and_then(uint)
                .and_then(|offset| base?.checked_add(offset.checked_mul(60)?))
                .filter(|&t| t != u32::MAX);
            visit(index, bytes, sample);
        }
    }
}

fn containers(tlv: &Tlv) -> impl Iterator<Item = Tlv> + '_ {
    tlv.items
        .iter()
        .filter(|(t, _)| *t == 0x81)
        .filter_map(|(_, data)| Tlv::parse(data))
}

pub(crate) struct Report {
    pub bpm: u16,
    pub epoch: Option<u32>,
    pub credibility: Option<u8>,
    pub invalid_time: bool,
}

/// 19/03: accept only unambiguous UTC seconds and single-byte credibility.
/// A missing optional field never creates an inferred date or quality.
pub(crate) fn hr_reports(tlv: &Tlv) -> Vec<Report> {
    containers(tlv)
        .flat_map(|group| group.items)
        .filter(|(t, _)| *t == 0x82)
        .filter_map(|(_, data)| Tlv::parse(&data))
        .filter_map(|row| {
            let bpm = u16::try_from(uint(single(&row, 3)?)?).ok()?;
            if !(30..=230).contains(&bpm) {
                return None;
            }
            let epoch = timestamp(&row, 4);
            let credibility = single(&row, 5)
                .filter(|v| v.len() == 1)
                .and_then(|v| v.first().copied());
            Some(Report {
                bpm,
                epoch,
                credibility,
                invalid_time: row.get(4).is_some() && epoch.is_none(),
            })
        })
        .collect()
}
