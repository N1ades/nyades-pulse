//! Session endpoint identity. Not a discovery, Windows pairing or D3 auth rule.
use super::{ConnectedWatch, LinkState, TransferState};

const OFFLINE: &str = "Connect Watch D3 first";
const BUSY: &str = "Transfer in progress";
const UNKNOWN: &str = "D3 model not confirmed";
const DIFFERENT: &str = "Different watch model";

/// A typed verdict is made once from this connection, never from a saved
/// alias or by re-parsing display text on a mouse-up or a worker tick.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ContactDevice {
    #[default]
    Unconfirmed,
    CurrentD3,
    Conflict,
}

impl ContactDevice {
    pub(crate) fn authenticated(verified_endpoint: bool, info: &crate::proto::ProductInfo) -> Self {
        if info.is_d3_product() {
            return Self::CurrentD3;
        }
        // A genuine contradictory hardware identity overrides a generic label.
        // Firmware strings, app package names, absent tags and other incidental
        // text are not negative evidence against an authenticated D3 endpoint.
        let model = info.model.trim().to_ascii_uppercase();
        let other_watch = |s: &str| {
            matches!(
                s.trim().to_ascii_uppercase().as_str(),
                "H9D30"
                    | "D30"
                    | "HUAWEI WATCH D30"
                    | "WATCH D30"
                    | "RIV-B10B"
                    | "RIVA-B10B"
                    | "HUAWEI WATCH H9D30"
            )
        };
        if other_watch(&model) || other_watch(&info.name) {
            Self::Conflict
        } else if verified_endpoint {
            Self::CurrentD3
        } else {
            Self::Unconfirmed
        }
    }
}

impl LinkState {
    /// Compare the generation captured by the click while holding the runtime
    /// snapshot lock. Even a reconnect to the same address invalidates the click.
    pub(crate) fn check_contact_session(&self, expected: u64) -> Result<(), &'static str> {
        if expected == 0 || self.contact_target()?.layout_session != expected {
            return Err("Watch connection changed. Try again.");
        }
        Ok(())
    }

    pub(crate) fn contact_target(&self) -> Result<&ConnectedWatch, &'static str> {
        let w = self.connected().ok_or(OFFLINE)?;
        if !matches!(w.transfer, TransferState::Idle) {
            return Err(BUSY);
        }
        if w.finding { return Err("Use Stop Ring first"); }
        if w.call_id.is_some() {
            return Err("Finish the call test first");
        }
        match w.contact_device {
            ContactDevice::Conflict => Err(DIFFERENT),
            ContactDevice::CurrentD3 if w.layout_session != 0 => Ok(w),
            _ => Err(UNKNOWN),
        }
    }
}

#[cfg(all(test, not(feature = "study")))]
mod tests {
    use super::*;
    use crate::proto::ProductInfo;

    fn session(model: &str, windows: &str) -> LinkState {
        LinkState::Connected(Box::new(ConnectedWatch {
            layout_session: 71,
            contact_device: ContactDevice::authenticated(
                crate::win::is_watch_d3(windows),
                &ProductInfo {
                    model: model.into(),
                    ..Default::default()
                },
            ),
            // Friendly names from storage must neither block nor grant permission.
            name: "HUAWEI WATCH D3".into(),
            info: ProductInfo {
                model: model.into(),
                ..Default::default()
            },
            ..Default::default()
        }))
    }

    #[test]
    fn accepts_the_same_authorized_endpoint_as_the_windows_selector() {
        for name in [
            "HUAWEI WATCH D3",
            "HUAWEI WATCH D3-A1F",
            "WATCH D3",
            "WATCH D3-A1F",
            "huawei watch d3-0cc",
        ] {
            assert!(session("", name).contact_target().is_ok());
            assert!(session("WATCH D3", name).contact_target().is_ok());
        }
        for name in [
            "",
            "HUAWEI WATCH D30",
            "HUAWEI WATCH H9D30",
            "X HUAWEI WATCH D3-A1F",
            "HUAWEI WATCH D3x",
            "Smartwatch D3",
        ] {
            assert_eq!(session("", name).contact_target().err(), Some(UNKNOWN));
        }
    }

    #[test]
    fn product_readback_outranks_name() {
        for sku in [
            "RIV-B10",
            "RIV-B11",
            "RIV-B12",
            "riv-b12",
            "Riva-B10",
            "  rIvA-b10  ",
        ] {
            assert!(session(sku, "").contact_target().is_ok());
        }
        for sku in ["RIV-B10B", "H9D30", "D30", "HUAWEI WATCH D30", "Riva-B10B"] {
            assert_eq!(
                session(sku, "HUAWEI WATCH D3-A1F").contact_target().err(),
                Some(DIFFERENT)
            );
        }
        let mut link = session("", "HUAWEI WATCH D3-A1F");
        if let Some(w) = link.connected_mut() {
            w.info.name = "HUAWEI WATCH D30".into();
            w.contact_device = ContactDevice::authenticated(true, &w.info);
        }
        assert_eq!(link.contact_target().err(), Some(DIFFERENT));
    }

    #[test]
    fn authenticated_endpoint_survives_unknown_secondary_labels() {
        for label in [
            "",
            "06D",
            "Unknown firmware label",
            "com.huawei.example",
            "RIV-B10-OTHER",
            "Riva-B11",
            "Riva-B12",
        ] {
            assert!(
                session(label, "HUAWEI WATCH D3-A1F")
                    .check_contact_session(71)
                    .is_ok()
            );
            assert!(session(label, "unrelated").contact_target().is_err());
        }
        let info = ProductInfo::parse(
            &crate::proto::Tlv::new()
                .str(0x0a, "Riva-B10")
                .str(0x0f, "arbitrary alias"),
        );
        assert_eq!(
            ContactDevice::authenticated(false, &info),
            ContactDevice::CurrentD3
        );
        let mut link = session("Riva-B10", "HUAWEI WATCH D3-A1F");
        link.connected_mut().unwrap().layout_session = 0;
        assert!(link.contact_target().is_err());
    }
    #[test]
    fn admission_rejects_reconnect_even_when_the_mac_is_unchanged() {
        let mut link = session("", "HUAWEI WATCH D3-A1F");
        if let Some(w) = link.connected_mut() {
            w.layout_session = 74;
        }
        assert!(link.check_contact_session(74).is_ok());
        assert!(link.check_contact_session(0).is_err());
        if let Some(w) = link.connected_mut() {
            w.layout_session = 75;
        }
        assert!(link.check_contact_session(74).is_err());
        assert!(link.check_contact_session(75).is_ok());
    }
    #[test]
    fn disconnected_unverified_and_transfer_are_distinct() {
        for state in [
            LinkState::Connecting(String::new()),
            LinkState::Pairing(String::new()),
            LinkState::default(),
        ] {
            assert_eq!(state.contact_target().err(), Some(OFFLINE));
        }
        let mut link = session("", "HUAWEI WATCH D3-A1F");
        if let Some(w) = link.connected_mut() {
            w.transfer = TransferState::Running {
                label: "fixture".into(),
                pct: 1,
            };
        }
        assert_eq!(link.contact_target().err(), Some(BUSY));
        if let Some(w) = link.connected_mut() {
            w.transfer = TransferState::Idle;
            w.contact_device = ContactDevice::Unconfirmed;
        }
        assert_eq!(link.contact_target().err(), Some(UNKNOWN));
    }
}
