use super::*;

#[test]
fn history_panel_restored_values_are_not_live_and_do_not_request_hr() -> Result<(), String> {
    for s in [1., 1.25, 1.5] {
        let mut f = Surface::new(s, Settings::parse("watch_live_hr=0\n"))?;
        f.ui.timeline.fixture();
        let original = f.ui.settings.clone();
        f.settle();
        assert_eq!(f.ui.timeline.probe(), (60, None));
        assert!(!f.snap.hr.live);
        assert!(matches!(f.local(180., 309.), UiAction::None));
        assert!(f.ui.timeline.probe().1.is_some());
        assert!(matches!(f.ui.on_key(Key::Escape, None), UiAction::None));
        f.settle();
        assert_eq!(f.ui.timeline.probe().1, None);
        assert!(matches!(f.local(831., 505.), UiAction::None));
        assert_eq!(f.ui.page, Page::History);
        f.settle();
        assert_eq!(f.ui.history.probe().1, Some(crate::history::Metric::Bpm));
        assert_eq!(f.ui.settings, original);
        f.ui.go(Page::Pulse);
        f.ui.timeline.fixture();
        f.snap.watch.link = LinkState::Connected(Box::new(crate::watch::ConnectedWatch {
            layout_session: 77,
            live_hr_release: crate::watch::LiveHrRelease::Acknowledged,
            ..Default::default()
        }));
        f.settle();
        assert_eq!(f.ui.timeline.probe(), (60, None));
        assert!(matches!(f.local(812., 590.), UiAction::None));
        assert_eq!(f.ui.page, Page::Device);
        assert_eq!(f.ui.settings, original);
    }
    Ok(())
}

#[test]
fn history_panel_selection_and_paging_use_only_local_reads() -> Result<(), String> {
    use crate::history::{Cursor, Metric};
    for (s, fallback) in [(1., false), (1.25, false), (1.5, false), (1.25, true)] {
        let mut f = Surface::new(s, Settings::default())?;
        f.fallback = fallback;
        f.ui.history.fixture("rows");
        let before = f.ui.settings.clone();
        f.nav(Page::History, 213.);
        assert_eq!(f.ui.history.probe(), (4, None, None, false, 10));
        assert!(matches!(f.local(848., 617.), UiAction::None));
        f.settle();
        assert_eq!(f.ui.history.probe().2, Some(Cursor::fixture(8)));
        assert!(matches!(f.local(817., 102.), UiAction::None));
        f.settle();
        assert_eq!(f.ui.history.probe().2, None);
        assert!(matches!(f.local(74., 102.), UiAction::None));
        assert_eq!(f.ui.history.probe().0, 0);
        assert!(matches!(f.local(613., 102.), UiAction::None));
        f.settle();
        assert!(f.ui.history.picker);
        assert!(matches!(f.ui.on_key(Key::Escape, None), UiAction::None));
        f.settle();
        assert!(!f.ui.history.picker);
        for (i, key) in std::iter::once(None)
            .chain(Metric::ALL.into_iter().map(Some))
            .enumerate()
        {
            assert!(matches!(f.local(613., 102.), UiAction::None));
            f.settle();
            assert!(matches!(
                f.local(124. + 296. * (i % 3) as f32, 222. + 78. * (i / 3) as f32),
                UiAction::None
            ));
            f.settle();
            assert_eq!(f.ui.history.probe().1, key);
        }
        f.ui.history.fixture("error");
        f.settle();
        assert!(f.ui.history.probe().3);
        assert!(f.ui.focus.hit(846., 618.).is_none());
        f.ui.history.fixture("empty");
        f.settle();
        assert!(!f.ui.history.probe().3);
        assert_eq!(f.ui.history.probe().4, 0);
        assert_eq!(f.ui.settings, before);
    }
    Ok(())
}

#[test]
fn history_rail_opens_a_tenth_destination_without_device_actions() -> Result<(), String> {
    for s in [1., 1.25, 1.5] {
        let mut f = Surface::new(s, Settings::default())?;
        let original = f.ui.settings.clone();
        let before = f.ui.page;
        assert!(matches!(f.tap(107., 213.), UiAction::None));
        f.settle();
        assert_ne!(before, f.ui.page);
        assert_eq!(format!("{:?}", f.ui.page), "History");
        assert_eq!(PAGES.len(), 10);
        assert!(matches!(
            f.ui.on_key(Key::PreviousPage, None),
            UiAction::None
        ));
        assert_eq!(f.ui.page, Page::Output);
        assert_eq!(f.ui.settings, original);
        f.settle();
        assert!(matches!(f.ui.on_key(Key::NextPage, None), UiAction::None));
        assert_eq!(format!("{:?}", f.ui.page), "History");
        f.settle();
        assert!(matches!(f.ui.on_key(Key::NextPage, None), UiAction::None));
        assert_eq!(f.ui.page, Page::Device);
    }
    Ok(())
}
