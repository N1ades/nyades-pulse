//! Watch-selected connection mode and the protected setup exchange.
//! The lists below describe capability *queries*, not permission to issue commands.
//! Callers must never accept agreements or change a Huawei account on the user's behalf.
use super::{HashSet, PAIR_REQUIRED, Packet, ProductInfo, Tlv};

pub(super) fn may_send(sid: u8, cid: u8, protected: bool) -> bool {
    match (sid, cid) {
        (1, 0x30 | 0x3e) | (0x1a, 6) => false,
        (0x1a, 5) => protected,
        (48, cmd) => cmd == 2 && protected,
        _ => true,
    }
}

// D3 echoes the clock and zone in cleartext even for an encrypted 01/05.
// Only the exact echo acknowledges this operation. It cannot verify a session.
fn clock_ack(p: &Packet, request: Option<&Tlv>) -> bool {
    let (Some(reply), Some(sent)) = (&p.tlv, request) else {
        return false;
    };
    (p.sid, p.cid) == (1, 5)
        && reply.items.len() == 3
        && reply.get(0x7f) == Some(crate::proto::RESULT_OK.to_be_bytes().as_slice())
        && reply
            .get(1)
            .is_some_and(|v| v.len() == 4 && Some(v) == sent.get(1))
        && reply
            .get(2)
            .is_some_and(|v| v.len() == 2 && Some(v) == sent.get(2))
}

pub(super) fn verified_reply(
    p: Packet,
    key: Option<&[u8]>,
    gcm: bool,
    request: Option<&Tlv>,
) -> Result<Packet, String> {
    if key.is_some()
        && !clock_ack(&p, request)
        && (!p.is_encrypted()
            || p.tlv.as_ref().is_none_or(|t| {
                [0x7c, 0x7d, 0x7e]
                    .iter()
                    .any(|tag| t.items.iter().filter(|(k, _)| k == tag).count() != 1)
            }))
    {
        return Err(format!(
            "Unprotected D3 setup reply {:02X}/{:02X}.",
            p.sid, p.cid
        ));
    }
    let pkt = crate::proto::decrypt_packet(p, key, gcm);
    if pkt.is_encrypted() {
        return Err("Could not verify protected D3 reply.".into());
    }
    check_d3_code(&pkt)?;
    Ok(pkt)
}

pub(super) fn check_d3_code(pkt: &Packet) -> Result<(), String> {
    let stage = format!("{:02X}/{:02X}", pkt.sid, pkt.cid);
    let invalid = || format!("D3 reply {stage} malformed");
    let t = pkt.tlv.as_ref().ok_or_else(invalid)?;
    let fields = t.items.iter().filter(|(k, _)| *k == 0x7F).count();
    if fields > 1 || (fields == 1 && pkt.result_code().is_none()) {
        return Err(invalid());
    }
    if !pkt.ok() {
        return Err(format!(
            "D3 declined {stage} (0x{:X})",
            pkt.result_code().unwrap_or_default()
        ));
    }
    Ok(())
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Route {
    Reconnect,
    FirstPair,
    Locked,
    Resend,
    Other(u64, u64, u64),
}

pub(super) fn auth_route(t: &Tlv) -> Route {
    let one = |tag| {
        if t.items.iter().filter(|(k, _)| *k == tag).count() == 1 {
            t.get_u64(tag)
        } else {
            None
        }
    };
    let (kind, state) = (one(1).unwrap_or(u64::MAX), one(2).unwrap_or(u64::MAX));
    let code = if t.get(0x0E).is_some() {
        one(0x0E).unwrap_or(u64::MAX)
    } else {
        1
    };
    match (code, kind, state) {
        (3, ..) => Route::Resend,
        (2, ..) => Route::Locked,
        (1, 4, 2) => Route::Reconnect,
        (1, 4, 1) => Route::FirstPair,
        _ => Route::Other(kind, state, code),
    }
}

const D3_VERSION_TAGS: [u8; 16] = [
    1, 2, 7, 9, 0x0A, 0x11, 0x12, 0x16, 0x1A, 0x1D, 0x1E, 0x1F, 0x20, 0x21, 0x22, 0x23,
];

fn version_request() -> Tlv {
    D3_VERSION_TAGS
        .iter()
        .fold(Tlv::new(), |t, &tag| t.empty(tag))
}

const D3_SERVICES: [u8; 47] = [
    1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26,
    27, 28, 29, 30, 31, 32, 34, 35, 36, 37, 38, 39, 42, 43, 45, 46, 48, 50, 51, 52, 53,
];

const D3_COMMANDS: &[(u8, &[u8])] = &[
    (
        1,
        &[
            4, 7, 8, 9, 10, 13, 14, 16, 17, 18, 19, 20, 27, 26, 29, 33, 34, 35, 36, 41, 42, 43, 50,
            46, 49, 48, 53, 54, 55, 47,
        ],
    ),
    (2, &[1, 4, 5, 6, 7, 8]),
    (3, &[1, 3, 4]),
    (4, &[1]),
    (
        7,
        &[
            1, 3, 5, 7, 8, 9, 10, 14, 16, 19, 22, 21, 23, 24, 27, 28, 29, 30, 33, 34, 35, 36, 37,
            40, 41, 6, 31,
        ],
    ),
    (8, &[1, 2, 3]),
    (9, &[1, 11, 12, 13, 14, 15]),
    (10, &[1, 9, 10]),
    (11, &[1, 3]),
    (12, &[1]),
    (15, &[1, 3, 5, 6, 7, 8, 10, 11, 12]),
    (22, &[1, 3, 7]),
    (23, &[1, 4, 6, 7, 11, 12, 16, 18, 21, 23]),
    (24, &[1, 2, 4, 5, 6, 9]),
    (25, &[1, 4]),
    (26, &[1, 3, 7, 5, 6]),
    (27, &[1, 15, 25, 26]),
    (29, &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10]),
    (32, &[1, 2, 3, 4, 9, 10]),
    (34, &[1]),
    (35, &[2, 11]),
    (36, &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]),
    (37, &[2, 4, 14]),
    (38, &[2, 3]),
    (39, &[1, 14]),
    (42, &[1, 6]),
    (43, &[18]),
    (45, &[1]),
    (46, &[1, 2, 3]),
    (48, &[1]),
    (50, &[1]),
    (51, &[1, 2]),
    (52, &[1]),
    (53, &[3, 4]),
];

fn service_list() -> Vec<u8> {
    D3_SERVICES.to_vec()
}

/// 5.1.2: every known service except the implicit service 1.
fn service_request() -> Tlv {
    Tlv::new().add(1, service_list().get(1..).unwrap_or_default().to_vec())
}

/// Bitmap in the first TLV maps to the request list (offset by service 1).
fn supported_services(reply: &Tlv) -> Vec<u8> {
    let all = service_list();
    let mut out = vec![1];
    if let Some((_, bits)) = reply.items.iter().find(|(k, _)| *k != 0x7F && *k != 0x7C) {
        for (i, b) in bits.iter().enumerate() {
            if *b == 1
                && let Some(s) = all.get(i + 1)
            {
                out.push(*s);
            }
        }
    }
    out
}

fn commands_for(service: u8) -> Option<&'static [u8]> {
    D3_COMMANDS
        .iter()
        .find(|(s, _)| *s == service)
        .map(|(_, c)| *c)
}

/// 5.1.3: 0x81 { 02 service, 03 command ids } for each supported service.
fn command_request(services: &[u8]) -> Tlv {
    let inner = services
        .iter()
        .filter_map(|&s| commands_for(s).map(|c| (s, c)))
        .fold(Tlv::new(), |t, (s, c)| t.u8(2, s).add(3, c.to_vec()));
    Tlv::new().sub(0x81, &inner)
}

fn command_support(reply: &Tlv) -> HashSet<(u8, u8)> {
    fn walk(t: &Tlv, out: &mut HashSet<(u8, u8)>) {
        let mut svc = 0u8;
        for (k, v) in &t.items {
            match *k {
                2 if v.len() == 1 => {
                    if let Some(&b) = v.first() {
                        svc = b;
                    }
                }
                4 if svc != 0 => {
                    if let Some(cmds) = commands_for(svc) {
                        for (i, b) in v.iter().enumerate() {
                            if *b == 1
                                && let Some(c) = cmds.get(i)
                            {
                                out.insert((svc, *c));
                            }
                        }
                    }
                }
                k if k & 0x80 != 0 => {
                    if let Some(child) = Tlv::parse(v) {
                        walk(&child, out);
                    }
                }
                _ => {}
            }
        }
    }
    let mut out = HashSet::new();
    walk(reply, &mut out);
    out
}

/// 5.1.49 QuerySettingRelateCapability.
fn setting_request() -> Tlv {
    (1..=6).fold(Tlv::new(), |t, tag| t.empty(tag))
}

/// Returns the factory-reset/OOBE flag (tag 0x1F), `None` when the watch omits it.
fn verified_version(reply: &Packet) -> Result<Option<u64>, String> {
    check_d3_code(reply)?;
    let t = reply.tlv.as_ref().ok_or("Malformed read reply.")?;
    if (reply.sid, reply.cid) != (1, 7)
        || !t
            .items
            .iter()
            .any(|(k, v)| matches!(k, 1 | 2 | 7) && !v.is_empty())
    {
        return Err("Missing watch value.".into());
    }
    match t.items.iter().filter(|(k, _)| *k == 0x1F).count() {
        0 => Ok(None),
        1 => t
            .get_u64(0x1F)
            .filter(|n| *n <= 1)
            .map(Some)
            .ok_or_else(|| "Invalid watch value.".to_owned()),
        _ => Err("Invalid watch value.".into()),
    }
}

pub(super) fn select_route(
    mut exchange: impl FnMut() -> Result<Packet, String>,
) -> Result<Route, String> {
    for attempt in 0..2 {
        let reply = exchange()?;
        check_d3_code(&reply)?;
        if (reply.sid, reply.cid) != (1, 0x33) {
            return Err("D3 security reply out of order.".into());
        }
        let route = auth_route(reply.tlv.as_ref().ok_or("Malformed security reply.")?);
        match route {
            Route::Resend if attempt == 0 => continue,
            Route::Reconnect | Route::FirstPair => return Ok(route),
            Route::Locked => return Err("Watch D3 locked.".into()),
            _ => break,
        }
    }
    Err("Watch D3 declined the connection.".into())
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Auth {
    Resume(Vec<u8>),
    Pair,
}
pub(super) fn authorize(
    route: Route,
    token: Option<Vec<u8>>,
    explicit: bool,
) -> Result<Auth, String> {
    match (route, token) {
        (Route::FirstPair, _) if explicit => Ok(Auth::Pair),
        (Route::FirstPair, _) => Err(PAIR_REQUIRED.into()),
        (Route::Reconnect, Some(key)) if !key.is_empty() => Ok(Auth::Resume(key)),
        (Route::Reconnect, _) => Err("Saved Pulse session missing.".into()),
        _ => Err("Watch D3 declined the connection.".into()),
    }
}

fn binding_confirmed(pkt: &Packet) -> Result<(), String> {
    let t = pkt.tlv.as_ref().ok_or("Huawei ID not confirmed.")?;
    if t.items.iter().filter(|(k, _)| *k == 2).count() != 1 {
        return Err("Huawei ID not confirmed.".into());
    }
    match t.get_u64(2) {
        Some(0) => Ok(()),
        Some(1) => Err("Huawei ID mismatch.".into()),
        _ => Err("Huawei ID not confirmed.".into()),
    }
}

pub(super) fn validated_account(id: &str) -> Result<(), String> {
    if !(6..=32).contains(&id.len()) || !id.bytes().all(|b| b.is_ascii_digit()) {
        return Err("Huawei ID required.".into());
    }
    Ok(())
}

pub(super) fn post_auth(
    mut exchange: impl FnMut(u8, u8, &Tlv) -> Result<Packet, String>,
    account: impl FnOnce() -> String,
    time_sync: &Tlv,
) -> Result<(ProductInfo, bool, bool), String> {
    let mut request = |s, c, body: &Tlv| -> Result<Packet, String> {
        let p = exchange(s, c, body)?;
        if (p.sid, p.cid) != (s, c) {
            return Err("D3 setup reply out of order.".into());
        }
        check_d3_code(&p)?;
        if p.tlv.as_ref().is_none_or(|t| t.items.is_empty()) {
            return Err(format!("D3 reply {s:02X}/{c:02X} empty"));
        }
        Ok(p)
    };
    let version = request(1, 7, &version_request())?;
    if verified_version(&version)? == Some(1) {
        return Err("Watch D3 setup required.".into());
    }
    let info = ProductInfo::parse(version.tlv.as_ref().ok_or("No device version.")?);
    request(1, 5, time_sync)?;
    let sv = request(1, 2, &service_request())?;
    let services = supported_services(sv.tlv.as_ref().ok_or("Missing service list.")?);
    if services.len() < 2 || !services.contains(&0x1a) {
        return Err("D3 account service unavailable.".into());
    }
    let reply = request(1, 3, &command_request(&services))?;
    let caps = command_support(reply.tlv.as_ref().ok_or("Missing capabilities.")?);
    let has = |s, c| services.contains(&s) && caps.contains(&(s, c));
    // Both account verification and setup status were present on the supported D3.
    // Never treat an empty response as implicit success or invent an unsupported write.
    if !has(1, 49) || !has(26, 5) {
        return Err("D3 verification unavailable.".into());
    }
    if has(1, 55) {
        request(1, 0x37, &Tlv::new().empty(1))?;
    }
    if has(1, 18) {
        request(1, 0x12, &Tlv::new().empty(0x81))?;
    }
    if has(38, 2) {
        request(0x26, 1, &Tlv::new().empty(2).empty(1))?;
    }
    let id = account();
    validated_account(&id)?;
    let binding = request(0x1a, 5, &Tlv::new().str(1, &id).u8(3, 1))?;
    binding_confirmed(&binding)?;
    let done = request(1, 0x31, &setting_request())?;
    // This is a capability query, not acceptance of terms or a completed setup statement.
    let fields = done.tlv.as_ref().ok_or("Missing D3 reply.")?;
    let mut seen = HashSet::new();
    for (tag, value) in &fields.items {
        if (1..=6).contains(tag) && (value.is_empty() || !seen.insert(*tag)) {
            return Err("D3 setup status not confirmed.".into());
        }
    }
    if done.result_code().is_none() && seen.is_empty() {
        return Err("D3 setup status not confirmed.".into());
    }
    // Observe the existing authorization result. No extra capability requests.
    Ok((info, has(0x19, 0x01), has(48, 1)))
}

#[cfg(test)]
mod tests;
