//! Synthetic controls, no files, hardware or decoder.
use super::*;

const BODY: Rect = Rect::new(0., 0., 538., 450.);

fn fixture() -> (UiState, Paint, InputState) {
    let mut ui = UiState::new(Settings::default(), false);
    ui.studio = studio::ScreenDesign::default();
    ui.studio.mode = ScreenMode::Video;
    ui.studio.bg_kind = BgKind::Video;
    ui.studio.bg_path.clear();
    ui.studio.sticker.path.clear();
    let p = Paint::from(ui.settings.theme);
    let input = InputState {
        mx: -1.,
        my: -1.,
        down: false,
        pressed: false,
        clicked: false,
        wheel: 0.,
        now: Instant::now(),
    };
    (ui, p, input)
}

#[test]
fn studio_engine_range_all_nine_durations_are_clickable_without_a_push() -> Result<(), String> {
    let mut cv = Canvas::new()?;
    for scale in [1.0, 1.25, 1.5] {
        let (mut ui, p, idle) = fixture();
        cv.begin(820, 700, scale, 0);
        cv.controls.clear();
        let _ = ui.draw_studio_bg_tab(&mut cv, p, BODY, idle);
        let caps: Vec<_> = cv
            .controls
            .iter()
            .copied()
            .filter(|r| r.y == 334.)
            .collect();
        assert_eq!(caps.len(), 9);
        assert!(caps.windows(2).all(|p| p[0].x + p[0].w <= p[1].x));
        for (seconds, button) in (2u8..=10).zip(caps) {
            assert!(button.x >= BODY.x && button.x + button.w <= BODY.w + 0.01);
            let label = format!("{seconds} s");
            assert!(cv.measure(Font::Semibold, 13., &label) + 10. <= button.w);
            let hit = InputState {
                mx: button.x + button.w / 2.,
                my: 350.,
                clicked: true,
                ..idle
            };
            assert!(matches!(
                ui.draw_studio_bg_tab(&mut cv, p, BODY, hit),
                UiAction::None
            ));
            assert_eq!(ui.studio.clip_secs, seconds);
            assert_eq!(ui.studio.speed_pct, 100);
        }
    }
    Ok(())
}

#[test]
fn studio_engine_range_zoom_track_and_wheel_match_the_crop() -> Result<(), String> {
    let mut cv = Canvas::new()?;
    for scale in [1.0, 1.25, 1.5] {
        let (mut ui, p, idle) = fixture();
        cv.begin(820, 800, scale, 0);
        for (mx, expected) in [(BODY.w - 10., 4.), (BODY.w / 2., 2.5), (10., 1.)] {
            let press = InputState {
                mx,
                my: 150.,
                pressed: true,
                down: true,
                ..idle
            };
            let _ = ui.draw_studio_bg_tab(&mut cv, p, BODY, press);
            assert_eq!(ui.studio.crop.zoom, expected);
            ui.drag_slider = None;
        }
        // A real press sets keyboard focus. The next arrow must not jump an entire 1x.
        ui.focus.end(&mut cv, p, false);
        let _ = ui.focus.start(InputState {
            mx: 10.,
            my: 150.,
            pressed: true,
            down: true,
            ..idle
        });
        let _ = ui.on_key(Key::Right, None);
        let _ = ui.draw_studio_bg_tab(&mut cv, p, BODY, idle);
        assert!((ui.studio.crop.zoom - 1.01).abs() < 0.0001);
        ui.focus.end(&mut cv, p, false);
        let stage = Rect::new(0., 0., 356., 500.);
        for (wheel, expected) in [(40., 4.), (f32::NEG_INFINITY, 4.), (-40., 1.)] {
            let scroll = InputState {
                mx: 178.,
                my: 224.,
                wheel,
                ..idle
            };
            assert!(matches!(
                ui.draw_studio_stage(&mut cv, p, stage, None, scroll),
                UiAction::None
            ));
            assert_eq!(ui.studio.crop.zoom, expected);
            let (_, _, w, h) = crate::win::compute_crop_box(408, 480, 408, 480, ui.studio.crop);
            assert_eq!(
                (w, h),
                if expected == 4. {
                    (102, 120)
                } else {
                    (408, 480)
                }
            );
        }
    }
    Ok(())
}
