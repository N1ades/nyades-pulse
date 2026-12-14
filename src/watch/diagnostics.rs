//! Watch diagnostic boundaries. No device metadata, request body, or error
//! text passes the logger. This module cannot change any D3 decision.
use super::{Packet, WatchCmd, d3};
pub(super) use crate::diagnostics::{Operation as Op, Outcome as Out, Subsystem as Sub, record};

pub(super) type Event = (Sub, Op);

pub(super) fn write(event: Event, outcome: Out) {
    record(event.0, event.1, outcome);
}

/// Match only fixed, locally constructed error categories; never emit the
/// original text, embedded fields, HRESULT, or watch response code.
pub(super) fn failure(e: &str) -> Out {
    if e == "Stopped"
        || e == "Connection cancelled."
        || e.starts_with("Transfer cancelled -")
        || e == "Layout update canceled"
    {
        Out::Cancelled
    } else if e.starts_with("Timeout waiting for watch reply ")
        || e == "Connection timed out. No pairing was removed."
        || e == "RFCOMM send timed out"
        || e == "RFCOMM connection: timed out."
        || e.starts_with("Transfer stalled at ")
        || e == "File upload timed out - Watch D3 screen cleared."
        || e == "HTTPS response timeout"
    {
        Out::Timeout
    } else if e.starts_with("D3 declined ") || e.starts_with("Watch rejected upload (code ") {
        Out::Rejected
    } else {
        Out::Failed
    }
}

pub(super) fn result<T>(r: &Result<T, String>, success: Out) -> Out {
    r.as_ref().map_or_else(|e| failure(e), |_| success)
}

/// A valid data reply may omit 0x7f. That is not an explicit acknowledgement.
/// Older command callers keep their existing semantics; this is observability.
pub(super) fn status(p: &Packet, response_only: bool) -> Out {
    if p.is_encrypted()
        || p.tlv.as_ref().is_none_or(|t| {
            let count = t.items.iter().filter(|(k, _)| *k == 0x7f).count();
            count > 1 || (count == 1 && p.result_code().is_none())
        })
    {
        return Out::Unverified;
    }
    match p.result_code() {
        Some(_) if d3::check_d3_code(p).is_err() => Out::Rejected,
        Some(_) if !response_only => Out::Acknowledged,
        Some(_) => Out::Ok,
        None if response_only => Out::Ok,
        None => Out::Unverified,
    }
}

pub(super) fn exchange(event: Event, r: &Result<Packet, String>, data_reply: bool) {
    write(
        event,
        r.as_ref()
            .map_or_else(|e| failure(e), |p| status(p, data_reply)),
    );
}

/// An explicit allowlist, not a traffic logger. In particular no security,
/// realtime samples, active HR results, unsolicited data or upload chunks.
pub(super) fn read(sid: u8, cid: u8) -> Option<Event> {
    Some(match (sid, cid) {
        (0x01, 0x08) => (Sub::Watch, Op::Read),
        (0x07, 0x03 | 0x0A | 0x0B) => (Sub::Health, Op::Read),
        (0x08, 0x03) => (Sub::Alarms, Op::Read),
        (0x27, 0x02 | 0x06) => (Sub::WatchFaces, Op::Read),
        (0x27, 0x08 | 0x0F) => (Sub::Gallery, Op::Read),
        (0x25, 0x04) => (Sub::WatchMusic, Op::Read),
        (0x2A, 0x03 | 0x06) => (Sub::WatchApps, Op::Read),
        _ => return None,
    })
}

pub(super) fn checked(sid: u8, cid: u8) -> Option<Event> {
    Some(match (sid, cid) {
        (0x01, 0x05) => (Sub::Watch, Op::Sync),
        (0x02, 0x04 | 0x0B) => (Sub::Notifications, Op::Enable),
        (0x02, 0x01) => (Sub::Notifications, Op::Send),
        (0x07, 0x01 | 0x16 | 0x17 | 0x1D | 0x22 | 0x24) => (Sub::Health, Op::Configure),
        (0x08, 0x01) => (Sub::Alarms, Op::Write),
        (0x0C, 0x01) => (Sub::Watch, Op::Configure),
        (0x27, 0x03) => (Sub::WatchFaces, Op::Write),
        _ => return None,
    })
}

/// Record UI operations at the worker boundary. Successful dispatch is
/// Complete (or Sent for Find), never a synthetic protocol ACK.
pub(super) fn command(cmd: &WatchCmd) -> Option<(Event, Out)> {
    let (sub, op) = match cmd {
        WatchCmd::RefreshAll => (Sub::Watch, Op::Refresh),
        WatchCmd::FindWatch(_) => return Some(((Sub::Watch, Op::Find), Out::Sent)),
        WatchCmd::CallPulse(_) => (Sub::CallPulse, Op::Start),
        WatchCmd::RetryCallStop(..) => (Sub::CallPulse, Op::Stop),
        WatchCmd::SyncTime => (Sub::Watch, Op::Sync),
        WatchCmd::SetLanguage { .. } => (Sub::Watch, Op::Configure),
        WatchCmd::SendNotification { .. } => (Sub::Notifications, Op::Send),
        WatchCmd::PushWeather { .. } | WatchCmd::FetchLiveWeather(_) => (Sub::Weather, Op::Send),
        WatchCmd::SyncHealth => (Sub::Health, Op::Refresh),
        WatchCmd::ApplySensors { .. } => (Sub::Health, Op::Configure),
        WatchCmd::RefreshAlarms => (Sub::Alarms, Op::Refresh),
        WatchCmd::SaveAlarms(_) => (Sub::Alarms, Op::Write),
        WatchCmd::RefreshFaces => (Sub::WatchFaces, Op::Refresh),
        WatchCmd::ActivateFace { .. } => (Sub::WatchFaces, Op::Activate),
        WatchCmd::DeleteFace { .. } => (Sub::WatchFaces, Op::Delete),
        WatchCmd::PushStudioPhoto(_) | WatchCmd::PushStudioVideo(_) => (Sub::Studio, Op::Upload),
        WatchCmd::ApplyStudioLayout { .. } => (Sub::Studio, Op::ApplyLayout),
        WatchCmd::DeleteGalleryPhoto(_) | WatchCmd::DeleteGalleryVideo(_) => {
            (Sub::Gallery, Op::Delete)
        }
        WatchCmd::ReorderGalleryPhoto { .. } | WatchCmd::ReorderGalleryVideo { .. } => {
            (Sub::Gallery, Op::Reorder)
        }
        WatchCmd::TogglePresetVideos(_) => (Sub::Gallery, Op::Configure),
        WatchCmd::InstallHwt { .. } => (Sub::WatchFaces, Op::Install),
        WatchCmd::RefreshMusic => (Sub::WatchMusic, Op::Refresh),
        WatchCmd::UploadMusic(_) => (Sub::WatchMusic, Op::Upload),
        WatchCmd::DeleteMusic(_) => (Sub::WatchMusic, Op::Delete),
        WatchCmd::RefreshApps => (Sub::WatchApps, Op::Refresh),
        WatchCmd::InstallApp(_) => (Sub::WatchApps, Op::Install),
        WatchCmd::DeleteApp(_) => (Sub::WatchApps, Op::Delete),
        _ => return None,
    };
    Some(((sub, op), Out::Complete))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::{RESULT_OK, Tlv};

    #[test]
    fn watch_event_ack_needs_a_single_explicit_result_in_a_decrypted_reply() {
        let reply = |body: Tlv| Packet {
            sid: 8,
            cid: 1,
            tlv: Some(body),
        };
        let success = Tlv::new().u32(0x7f, RESULT_OK);
        assert!(matches!(
            status(&reply(success.clone()), false),
            Out::Acknowledged
        ));
        assert!(matches!(
            status(&reply(Tlv::new().u8(1, 0)), false),
            Out::Unverified
        ));
        assert!(matches!(status(&reply(Tlv::new().u8(1, 0)), true), Out::Ok));
        assert!(matches!(
            status(&reply(success.clone().u8(0x7c, 1)), false),
            Out::Unverified
        ));
        assert!(matches!(
            status(&reply(success.u32(0x7f, 0)), false),
            Out::Unverified
        ));
        assert!(matches!(
            status(&reply(Tlv::new().u32(0x7f, 22)), false),
            Out::Rejected
        ));
        assert!(matches!(
            failure("Timeout waiting for watch reply 08/01"),
            Out::Timeout
        ));
        assert!(matches!(failure("a foreign failure message"), Out::Failed));
    }

    #[test]
    fn watch_event_allowlist_excludes_sensitive_transport_and_periodic_payloads() {
        for (sid, cid) in [
            (1, 0x33),
            (1, 0x35),
            (0x19, 1),
            (0x19, 3),
            (0x19, 5),
            (0x30, 1),
            (0x28, 6),
        ] {
            assert!(read(sid, cid).is_none());
            assert!(checked(sid, cid).is_none());
        }
        let cmd = WatchCmd::DeleteFace {
            name: "secret".to_owned(),
            version: "private".to_owned(),
        };
        assert!(matches!(
            command(&cmd),
            Some(((Sub::WatchFaces, Op::Delete), Out::Complete))
        ));
        assert!(matches!(
            command(&WatchCmd::FindWatch(true)),
            Some(((Sub::Watch, Op::Find), Out::Sent))
        ));
    }
}
