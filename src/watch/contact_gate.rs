//! Contact alerts only. This is not a discovery, Windows pairing or D3 auth rule.
use super::{ConnectedWatch, LinkState, TransferState};

const OFFLINE: &str = "Connect Watch D3 first";
const BUSY: &str = "Transfer in progress";
const UNKNOWN: &str = "D3 model not confirmed";
const DIFFERENT: &str = "Different watch model";

/// Recognise a full Classic endpoint name, never a service child, alias or substring.
/// The platform check separately verifies that this is the selected paired address.
pub(crate) fn exact_name(name: &str) -> bool {
    const D3: &str = "HUAWEI WATCH D3";
    name.eq_ignore_ascii_case(D3)
        || name.rsplit_once('-').is_some_and(|(base, suffix)| {
            base.eq_ignore_ascii_case(D3)
                && suffix.len() == 3
                && suffix.bytes().all(|c| c.is_ascii_hexdigit())
        })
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

    /// Production constructs Connected only after Windows pairing, encrypted
    /// post-auth and account verification. A stored/display name is not proof.
    pub(crate) fn contact_target(&self) -> Result<&ConnectedWatch, &'static str> {
        let w = self.connected().ok_or(OFFLINE)?;
        if !matches!(w.transfer, TransferState::Idle) {
            return Err(BUSY);
        }
        let model = w.info.model.trim();
        if ["RIV-B10", "RIV-B11", "RIV-B12"]
            .iter()
            .any(|id| model.eq_ignore_ascii_case(id))
        {
            return Ok(w);
        }
        // A contradictory product ID (including RIV-B10B / H9D30) wins
        // over a plausible name. A marketing name alone is not a model.
        if !model.is_empty() && !exact_name(model) && !model.eq_ignore_ascii_case("WATCH D3") {
            return Err(DIFFERENT);
        }
        let reported = w.info.name.trim();
        if !reported.is_empty()
            && !reported.starts_with("com.")
            && !reported.eq_ignore_ascii_case("WATCH D3")
            && !exact_name(reported)
        {
            return Err(DIFFERENT);
        }
        if !w.paired_d3_name {
            return Err(UNKNOWN);
        }
        Ok(w)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::ProductInfo;

    fn session(model: &str, windows: &str) -> LinkState {
        LinkState::Connected(Box::new(ConnectedWatch {
            paired_d3_name: exact_name(windows),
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
    fn exact_authorized_names_only_without_a_model() {
        for name in [
            "HUAWEI WATCH D3",
            "HUAWEI WATCH D3-A1F",
            "huawei watch d3-0cc",
        ] {
            assert!(session("", name).contact_target().is_ok());
            assert!(session("WATCH D3", name).contact_target().is_ok());
        }
        for name in [
            "",
            "WATCH D3",
            "HUAWEI WATCH D30",
            "HUAWEI WATCH H9D30",
            "X HUAWEI WATCH D3-A1F",
            "HUAWEI WATCH D3-ZZZ",
            "HUAWEI WATCH D3-FF",
            "HUAWEI WATCH D3-0000",
            "HUAWEI WATCH D3-A1F Service",
            "HUAWEI WATCH D3-A1F\0",
            "HUAWEI WATCH D3-Ａ1F",
            "HUAWEI WATCH D3-A1F ",
            "HUAWEI WATCH D3-\n11",
        ] {
            assert_eq!(session("", name).contact_target().err(), Some(UNKNOWN));
        }
    }

    #[test]
    fn product_readback_outranks_name() {
        for sku in ["RIV-B10", "RIV-B11", "RIV-B12", "riv-b12"] {
            assert!(session(sku, "").contact_target().is_ok());
        }
        for sku in [
            "RIV-B10B",
            "H9D30",
            "D30",
            "HUAWEI WATCH D30",
            "RIV-B10-OTHER",
            "Other",
        ] {
            assert_eq!(
                session(sku, "HUAWEI WATCH D3-A1F").contact_target().err(),
                Some(DIFFERENT)
            );
        }
        let mut link = session("", "HUAWEI WATCH D3-A1F");
        if let Some(w) = link.connected_mut() {
            w.info.name = "HUAWEI WATCH D30".into();
        }
        assert_eq!(link.contact_target().err(), Some(DIFFERENT));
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
            w.paired_d3_name = false;
        }
        assert_eq!(link.contact_target().err(), Some(UNKNOWN));
    }
}
