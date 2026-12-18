//! Only the transport knows when a request has actually left the PC.
//! An OS pairing ceremony and an app confirmation are different actions.
use super::*;
use crate::watch::WatchPrompt;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(super) enum Phase {
    #[default]
    Idle,
    Opening,
    Windows,
    Confirmation,
    Timeout,
    RadioError,
    PairRequired,
    WindowsError,
    Missing,
    AccountMissing,
    AccountMismatch,
    Setup,
    Locked,
    Session,
    Unverified,
    Connected,
}

impl Phase {
    fn from(link: &LinkState) -> Self {
        if let LinkState::Disconnected(reason) = link {
            if reason.contains("Huawei ID required.") {
                return Self::AccountMissing;
            }
            if reason.contains("Huawei ID mismatch.") {
                return Self::AccountMismatch;
            }
            if reason.contains("Watch D3 setup required.") {
                return Self::Setup;
            }
            if reason.contains("Watch D3 locked.") {
                return Self::Locked;
            }
            if reason.contains("Saved Pulse session")
                || reason.contains("Could not save Pulse session")
            {
                return Self::Session;
            }
            if [
                "Huawei ID not confirmed.",
                "D3 reply",
                "D3 declined",
                "Watch D3 declined",
                "Unprotected D3",
                "D3 verification",
                "D3 account service",
                "D3 authentication",
                "Missing D3",
                "HiChain",
                "Could not verify protected",
                "Timeout waiting for watch reply",
                "D3 setup",
                "D3 security",
            ]
            .iter()
            .any(|needle| reason.contains(needle))
            {
                return Self::Unverified;
            }
        }
        if let LinkState::Disconnected(reason) = link
            && (reason.contains("No selected D3.")
                || reason
                    .to_ascii_lowercase()
                    .contains("in windows bluetooth first.")
                || reason.contains("the selected D3 is unavailable.")
                || reason.contains("No paired Huawei Watch found."))
        {
            return Self::Missing;
        }
        match link.prompt() {
            Some(WatchPrompt::AwaitConfirmation) => Self::Confirmation,
            Some(WatchPrompt::AwaitWindowsPair) => Self::Windows,
            Some(WatchPrompt::ConfirmationTimeout) => Self::Timeout,
            Some(WatchPrompt::TransportFailed) => Self::RadioError,
            Some(WatchPrompt::PairRequired) => Self::PairRequired,
            Some(WatchPrompt::WindowsPairFailed) => Self::WindowsError,
            None => match link {
                LinkState::Connecting(_) | LinkState::Pairing(_) => Self::Opening,
                LinkState::Connected(_) => Self::Connected,
                LinkState::Disconnected(_) => Self::Idle,
            },
        }
    }
    pub(super) fn busy(self) -> bool {
        matches!(self, Self::Opening | Self::Windows | Self::Confirmation)
    }
    pub(super) fn title(self) -> &'static str {
        match self {
            Self::AccountMissing => "Add your Huawei ID",
            Self::AccountMismatch => "The Huawei ID doesn’t match",
            Self::Setup => "Finish setup on Watch D3",
            Self::Locked => "Unlock Watch D3",
            Self::Session => "Check your Pulse session",
            Self::Unverified => "Couldn’t verify Watch D3",
            Self::Missing => "Add your D3 in Windows",
            Self::Idle => "Watch D3 is offline",
            Self::Opening => "Connecting to Watch D3",
            Self::Windows => "Pairing with Windows",
            Self::Confirmation => "Confirm on Watch D3",
            Self::Timeout => "No reply from Watch D3",
            Self::RadioError => "Couldn’t reach Watch D3",
            Self::PairRequired => "Pair Watch D3 with Pulse",
            Self::WindowsError => "Windows couldn’t pair",
            Self::Connected => "Watch D3 connected",
        }
    }
    pub(super) fn tip(self) -> &'static str {
        match self {
            Self::Missing => {
                "Choose Add device, then Bluetooth and Watch D3. Return here when paired."
            }
            Self::AccountMissing => {
                "Save the numeric ID used on your D3, then return to Connection."
            }
            Self::AccountMismatch => {
                "Use the ID for the account on your D3. Pulse won’t switch accounts."
            }
            Self::Setup => "Finish setup in Huawei Health and on the watch, then reconnect.",
            Self::Locked => "Unlock your watch, keep it near the PC and try again.",
            Self::Session => "Check Connection details. Pulse kept your Windows pairing.",
            Self::Unverified => {
                "Check Connection details and retry. Pulse didn’t reset your watch."
            }
            Self::Idle => "Keep your watch nearby with Bluetooth on.",
            Self::Opening => "Checking the connection. No action needed yet.",
            Self::Windows => {
                "Check Windows for a Bluetooth prompt. Pulse hasn’t sent a watch request yet."
            }
            Self::Confirmation => {
                "Pulse sent a request. Unlock your D3 and tap the checkmark within 60 seconds."
            }
            Self::Timeout => {
                "No reply in 60 seconds. Pulse kept your Windows pairing. Unlock your D3 and retry."
            }
            Self::RadioError => {
                "Bring your watch closer, or use Repair Bluetooth if Windows keeps flashing."
            }
            Self::PairRequired => {
                "Unlock your watch, then choose Pair watch to allow Pulse to connect."
            }
            Self::WindowsError => {
                "No Pulse request was sent. Unlock the D3 and check Bluetooth on both devices."
            }
            Self::Connected => "Pulse receives watch data over Bluetooth.",
        }
    }
    pub(super) fn screen_title(self) -> &'static str {
        if !cfg!(feature = "study") {
            return self.title();
        }
        match self {
            Self::Idle => "Demo watch is offline",
            Self::Opening => "Connecting the demo watch",
            Self::Windows => "Windows pairing preview",
            Self::Confirmation => "Watch confirmation preview",
            Self::Timeout => "Demo confirmation timed out",
            Self::RadioError => "Demo watch is unavailable",
            Self::PairRequired => "Pair the demo watch",
            Self::WindowsError => "Pairing failed in the demo",
            Self::Missing => "No demo watch selected",
            Self::Connected => "Demo watch connected",
            _ => "Demo connection needs attention",
        }
    }
    pub(super) fn screen_tip(self) -> &'static str {
        if !cfg!(feature = "study") {
            return self.tip();
        }
        match self {
            Self::Idle => "Connect the demo watch to explore sample data.",
            Self::Opening => "This is a simulation. Your watch won’t receive a request.",
            Self::Windows | Self::Confirmation => {
                "No real request was sent. Change the demo state in the sidebar or cancel."
            }
            Self::Timeout => {
                "Retry to preview the pairing steps. Nothing will appear on your watch."
            }
            Self::Connected => "These are sample readings. The preview doesn’t use Bluetooth.",
            _ => "This is a simulation. Your devices and saved pairing are unchanged.",
        }
    }
    pub(super) fn screen_help(self) -> &'static str {
        if cfg!(feature = "study") {
            "Use the Simulation control in the sidebar to switch between demo states."
        } else {
            self.help()
        }
    }
    pub(super) fn primary(self) -> &'static str {
        match self {
            Self::Windows | Self::Opening | Self::Confirmation => "Cancel",
            Self::AccountMissing | Self::AccountMismatch => "Open Huawei ID",
            Self::Locked | Self::Setup | Self::Session | Self::Unverified => "Retry connection",
            Self::Missing => "Open Bluetooth",
            Self::Timeout => "Retry confirmation",
            Self::RadioError => "Reconnect",
            Self::PairRequired => "Pair watch",
            Self::WindowsError => "Pair watch",
            Self::Idle | Self::Connected => "Connect watch",
        }
    }
    pub(super) fn pairs(self) -> bool {
        matches!(
            self,
            Self::PairRequired | Self::WindowsError | Self::Timeout
        )
    }
    pub(super) fn help(self) -> &'static str {
        match self {
            Self::Windows => {
                "If Windows shows nothing, cancel, check Bluetooth on your PC and D3, then retry pairing."
            }
            Self::Confirmation => {
                "Wake your D3. If nothing appears, cancel and choose Connection > Pair watch."
            }
            _ => {
                "Pulse is still connecting. If it stalls, cancel, wake the D3 and try connecting again."
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum StepState {
    Pending,
    Active,
    Done,
    Failed,
}

/// Derives the 5-stage visual connection pipeline directly from live transport state.
///
/// Stages:
/// 0. Find Watch D3 in Windows Bluetooth
/// 1. Windows Bluetooth pairing / link key
/// 2. Watch RFCOMM channel
/// 3. Watch D3 confirmation & HiChain auth
/// 4. Sync watch telemetry & ready
pub(super) fn connection_steps(link: &LinkState, phase: Phase) -> ([StepState; 5], usize) {
    use StepState::{Active, Done, Failed, Pending};
    match phase {
        Phase::Connected => ([Done, Done, Done, Done, Done], 5),
        Phase::Idle => ([Pending, Pending, Pending, Pending, Pending], 0),
        Phase::Missing => ([Failed, Pending, Pending, Pending, Pending], 1),
        Phase::Windows => ([Done, Active, Pending, Pending, Pending], 2),
        Phase::WindowsError => ([Done, Failed, Pending, Pending, Pending], 2),
        Phase::RadioError => ([Done, Done, Failed, Pending, Pending], 3),
        Phase::PairRequired => ([Done, Done, Pending, Failed, Pending], 4),
        Phase::Confirmation => ([Done, Done, Done, Active, Pending], 4),
        Phase::Timeout
        | Phase::Locked
        | Phase::Setup
        | Phase::AccountMissing
        | Phase::AccountMismatch
        | Phase::Session
        | Phase::Unverified => ([Done, Done, Done, Failed, Pending], 4),
        Phase::Opening => {
            let msg = link.status_text().to_ascii_lowercase();
            if msg.contains("syncing") {
                ([Done, Done, Done, Done, Active], 5)
            } else if msg.contains("saved pulse")
                || msg.contains("authenticat")
                || msg.contains("verif")
                || msg.contains("session")
            {
                ([Done, Done, Done, Active, Pending], 4)
            } else if msg.contains("rfcomm") {
                ([Done, Done, Active, Pending, Pending], 3)
            } else if msg.contains("searching") || msg.contains("resolving") {
                ([Active, Pending, Pending, Pending, Pending], 1)
            } else {
                ([Done, Active, Pending, Pending, Pending], 2)
            }
        }
    }
}

#[derive(Default)]
pub(super) struct Flow {
    pub(super) phase: Phase,
    pub(super) help: bool,
    pub(super) cancelling: bool,
}
impl Flow {
    pub(super) fn observe(&mut self, link: &LinkState) -> bool {
        let next = Phase::from(link);
        if self.phase == next {
            return false;
        }
        self.phase = next;
        self.help = false;
        self.cancelling &= next.busy();
        true
    }
    pub(super) fn cancel(&mut self) -> UiAction {
        if self.cancelling || !self.phase.busy() {
            return UiAction::None;
        }
        self.cancelling = true;
        self.help = false;
        UiAction::Watch(WatchCmd::Disconnect)
    }
    pub(super) fn primary(&mut self) -> UiAction {
        if self.phase.busy() {
            self.cancel()
        } else if self.phase == Phase::Missing {
            UiAction::OpenBluetooth
        } else if self.phase.pairs() {
            UiAction::Watch(WatchCmd::PairWatch)
        } else {
            UiAction::Watch(WatchCmd::Connect)
        }
    }
}

impl UiState {
    pub(super) fn connection_primary(&mut self) -> UiAction {
        if matches!(
            self.connection.phase,
            Phase::AccountMissing | Phase::AccountMismatch
        ) {
            self.go(Page::Media);
            self.account_draft.clear();
            self.begin_edit(EditField::AccountId, "");
            return UiAction::None;
        }
        self.connection.primary()
    }
    pub(super) fn observe_connection(&mut self, link: &LinkState) {
        if self.connection.observe(link)
            && matches!(self.page, Page::Pulse | Page::Device | Page::Alerts)
            && self.overlay == Overlay::None
            && self.active_edit.is_none()
        {
            // In particular, a press on Cancel must never become a retry if
            // the device times out before mouse-up or a key is dispatched.
            self.focus.cancel();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(feature = "study")]
    #[test]
    fn preview_never_prompts_the_user_to_act_on_a_real_watch() {
        use Phase::*;
        for p in [
            Idle,
            Opening,
            Windows,
            Confirmation,
            Timeout,
            RadioError,
            PairRequired,
            WindowsError,
            Missing,
            Connected,
        ] {
            let description = format!(
                "{} {} {}",
                p.screen_title(),
                p.screen_tip(),
                p.screen_help()
            )
            .to_lowercase();
            assert!(description.contains("demo") || description.contains("preview"));
            for unsafe_text in [
                "sent a request",
                "tap the checkmark",
                "unlock",
                "wake your",
                "receives watch data",
                "rfcomm",
            ] {
                assert!(!description.contains(unsafe_text));
            }
        }
    }
    #[test]
    fn protected_failures_never_become_an_automatic_pair() {
        for (msg, phase) in [
            ("Huawei ID mismatch.", Phase::AccountMismatch),
            ("Huawei ID required.", Phase::AccountMissing),
            ("Watch D3 setup required.", Phase::Setup),
            ("Watch D3 locked.", Phase::Locked),
            ("Saved Pulse session rejected.", Phase::Session),
            ("D3 reply 01/31 empty", Phase::Unverified),
            ("Huawei ID not confirmed.", Phase::Unverified),
        ] {
            for reason in [
                msg.into(),
                format!("Watch idle ({msg})"),
                format!("Pair failed: {msg}"),
            ] {
                let mut f = Flow::default();
                f.observe(&LinkState::Disconnected(reason));
                assert_eq!(f.phase, phase);
                assert!(!f.phase.pairs() && !f.phase.busy());
                assert!(!matches!(f.primary(), UiAction::Watch(WatchCmd::PairWatch)));
            }
        }
    }
    #[test]
    fn unavailable_watch_points_to_windows_instead_of_pairing_in_a_loop() {
        let mut f = Flow::default();
        for message in [
            "Windows pairing failed: no Watch D3. Add it in Windows Bluetooth first.",
            "Windows pairing failed: No selected D3. Add it in Windows Bluetooth first.",
            "No paired Huawei Watch found. Pair Watch D3 in Windows first.",
            "Windows pairing failed: add Watch D3 in Windows Bluetooth first.",
        ] {
            f.observe(&LinkState::Disconnected(message.into()));
            assert!(matches!(f.primary(), UiAction::OpenBluetooth));
            assert!(f.phase.tip().contains("Add device"));
        }
    }
    #[test]
    fn only_a_sent_request_asks_for_the_checkmark_and_its_retry_is_explicit() {
        use Phase::*;
        let mut f = Flow::default();
        for (link,phase) in [
            (LinkState::Connecting("Opening RFCOMM.".into()),Opening),
            (LinkState::Pairing("Checking saved session.".into()),Opening),
            (LinkState::Pairing("Windows Bluetooth: awaiting pairing.".into()),Windows),
            (LinkState::Pairing("Windows connected. Confirm on Watch D3 within 60 seconds.".into()),Confirmation),
            (LinkState::Disconnected("Pair failed: Watch D3 did not confirm within 60 seconds. Windows pairing was kept.".into()),Timeout),
            (LinkState::Disconnected("Pair failed: Windows pairing failed: authentication failed (9).".into()),WindowsError),
            (LinkState::Disconnected("Watch idle (RFCOMM connect failed (WSA 10051))".into()),RadioError),
            (LinkState::Disconnected("Watch idle (Pair watch to authorize Pulse on your D3.)".into()),PairRequired),
            (LinkState::Disconnected("Cancelled.".into()),Idle)
        ] {
            f.observe(&link);
            assert_eq!(f.phase,phase);
            assert_eq!(phase.tip().contains("checkmark"),phase==Confirmation);
            assert!(!phase.tip().contains("WSA"));
            if phase.busy(){
                assert!(matches!(f.primary(),UiAction::Watch(WatchCmd::Disconnect)));
                assert!(matches!(f.primary(),UiAction::None));
                f.observe(&LinkState::default());
            }else if matches!(phase,PairRequired|Timeout|WindowsError){
                assert!(matches!(f.primary(),UiAction::Watch(WatchCmd::PairWatch)));
            }else{
                assert!(matches!(f.primary(),UiAction::Watch(WatchCmd::Connect)));
            }
        }
    }

    #[test]
    fn five_stage_connection_stepper_tracks_every_live_phase() {
        use StepState::{Active, Done, Failed, Pending};
        assert_eq!(
            connection_steps(&LinkState::Disconnected("Idle".into()), Phase::Idle),
            ([Pending, Pending, Pending, Pending, Pending], 0)
        );
        assert_eq!(
            connection_steps(&LinkState::Disconnected("No paired Huawei Watch found.".into()), Phase::Missing),
            ([Failed, Pending, Pending, Pending, Pending], 1)
        );
        assert_eq!(
            connection_steps(&LinkState::Connecting("Searching for Watch D3 in Windows Bluetooth…".into()), Phase::Opening),
            ([Active, Pending, Pending, Pending, Pending], 1)
        );
        assert_eq!(
            connection_steps(&LinkState::Connecting("Resetting old Windows Bluetooth pairing…".into()), Phase::Opening),
            ([Done, Active, Pending, Pending, Pending], 2)
        );
        assert_eq!(
            connection_steps(&LinkState::Pairing(crate::watch::AWAIT_WINDOWS.into()), Phase::Windows),
            ([Done, Active, Pending, Pending, Pending], 2)
        );
        assert_eq!(
            connection_steps(&LinkState::Connecting("Opening RFCOMM (attempt 2)…".into()), Phase::Opening),
            ([Done, Done, Active, Pending, Pending], 3)
        );
        assert_eq!(
            connection_steps(&LinkState::Connecting("Checking the saved Pulse connection.".into()), Phase::Opening),
            ([Done, Done, Done, Active, Pending], 4)
        );
        assert_eq!(
            connection_steps(&LinkState::Pairing(crate::watch::AWAIT_WATCH.into()), Phase::Confirmation),
            ([Done, Done, Done, Active, Pending], 4)
        );
        assert_eq!(
            connection_steps(&LinkState::Connecting("Syncing watch telemetry…".into()), Phase::Opening),
            ([Done, Done, Done, Done, Active], 5)
        );
        assert_eq!(
            connection_steps(&LinkState::Disconnected("RFCOMM connect failed (WSA 10051)".into()), Phase::RadioError),
            ([Done, Done, Failed, Pending, Pending], 3)
        );
        assert_eq!(
            connection_steps(&LinkState::Connected(Box::default()), Phase::Connected),
            ([Done, Done, Done, Done, Done], 5)
        );
    }
}
