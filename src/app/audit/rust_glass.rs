//! Exercise the live paint bridge on test-owned textures only, using fixed
//! 60 Hz spring time. No synthetic HWND input, OS capture or command dispatch.
use super::*;

pub(super) fn settle(win: &mut native::Surface, cv: &Canvas) -> Result<u32, String> {
    for n in 1..=90 {
        win.probe(cv, false)?;
        if !win.material_motion() {
            return Ok(n);
        }
    }
    Err("Material still requests repaint after 90 frames".into())
}
fn summary(m: &mut String, label: &str, times: &mut [f64]) {
    times.sort_by(f64::total_cmp);
    let at = |q: f64| times[(q * times.len() as f64).ceil() as usize - 1];
    let _ = writeln!(
        m,
        "{label}: n={} p50={:.3} p95={:.3} max={:.3} ms",
        times.len(),
        at(0.5),
        at(0.95),
        at(1.)
    );
}
pub(super) fn run() -> Result<(), String> {
    std::fs::create_dir_all(ROOT).map_err(|e| e.to_string())?;
    unsafe {
        let _ = SetProcessDpiAwarenessContext(-4);
    }
    let rt = Runtime::start(study_settings(), Arc::new(|| {}));
    let s = rt.snapshot();
    let mut win = native::Surface::new(1830, 1050, &WorkArea::default(), true)?;
    let mut cv = Canvas::new()?;
    let mut ui = UiState::new(rt.settings(), false);
    let mut inp = InputState {
        mx: -312.,
        my: -22.,
        down: false,
        pressed: false,
        clicked: false,
        wheel: 0.,
        now: Instant::now(),
    };
    let start = Instant::now();
    render(&mut cv, &mut ui, &s, inp, 1.5, true);
    let ready = settle(&mut win, &cv)?;
    let mut metrics = format!(
        "rust-glass 0.4.0, complete raster + step + map + D3D11 submit, excludes monitor/DWM. first={} ms {} draws\n{}\n",
        start.elapsed().as_millis(),
        ready,
        win.material_stats()
    );
    snap("overview", &mut cv, &mut win, true)?;
    bgra("source", &cv.content)?;
    bgra("ink", cv.pixels())?;
    cv.glass[16] = 0.;
    snap("flat", &mut cv, &mut win, true)?;
    cv.glass[16] = 1.;
    render(&mut cv, &mut ui, &s, inp, 1.5, false);
    snap("unfocused", &mut cv, &mut win, true)?;
    let selected = InputState {
        mx: 484.,
        my: 362.,
        ..inp
    };
    render(&mut cv, &mut ui, &s, selected, 1.5, true);
    settle(&mut win, &cv)?;
    snap("reader", &mut cv, &mut win, true)?;
    cv.glass[16] = 0.;
    snap("reader-flat", &mut cv, &mut win, true)?;
    ui.settings.theme.reduce_transparency = true;
    render(&mut cv, &mut ui, &s, inp, 1.5, true);
    snap("solid", &mut cv, &mut win, true)?;
    ui.settings.theme.reduce_transparency = false;
    for (i, key) in [(0, "dark"), (1, "light")] {
        ui.settings.theme.index = i;
        ui.settings.theme.background_opacity = 20;
        render(&mut cv, &mut ui, &s, inp, 1.5, true);
        snap(key, &mut cv, &mut win, true)?;
    }
    ui.settings.theme = study_settings().theme;
    let pages = [
        (Page::Pulse, "pulse"),
        (Page::Contacts, "touch"),
        (Page::Rules, "rules"),
        (Page::Output, "output"),
        (Page::Device, "device"),
        (Page::Alerts, "alerts"),
        (Page::Health, "health"),
        (Page::Studio, "studio"),
        (Page::Faces, "faces"),
        (Page::Media, "media"),
    ];
    for scale in [1.0, 1.25, 1.5] {
        let factor = (scale * 100.) as u32;
        let mut time = vec![];
        for (page, name) in [
            (Page::Pulse, "pulse"),
            (Page::Contacts, "touch"),
            (Page::Rules, "rules"),
        ] {
            for id in 0..=1 {
                ui.page = page;
                ui.settings.theme.index = id;
                ui.settings.theme.reduce_motion = true;
                render(&mut cv, &mut ui, &s, inp, scale, true);
                win.probe(&cv, false)?;
                let k = format!("{name}-theme{id}-{factor}");
                if scale == 1.5 {
                    snap(&format!("{k}-still"), &mut cv, &mut win, true)?;
                }
                ui.settings.theme.reduce_motion = false;
                render(&mut cv, &mut ui, &s, inp, scale, true);
                let n = settle(&mut win, &cv)?;
                snap(&k, &mut cv, &mut win, true)?;
                // Check the actual lower compositor layer too; it isn't
                // represented in the premultiplied swap-chain readback.
                for (j,a) in [20,0,20,100,0].into_iter().enumerate() {
                    ui.settings.theme.background_opacity=a;
                    render(&mut cv,&mut ui,&s,inp,scale,true);
                    if matches!(j,0|1|3){
                        snap(&format!("{k}-a{a}"), &mut cv,&mut win,true)?;
                    }else{win.probe(&cv,false)?;}
                    if j==1 && scale==1.5 && id==1 {bgra(&format!("{name}-ink-a0"),cv.pixels())?;}
                    let host=win.host_status()?;
                    if id==0 && page==Page::Pulse {let _=writeln!(metrics,"{k} a{a}: {host}");}
                }
                ui.settings.theme.background_opacity=70;
                if scale == 1.5 && matches!(page, Page::Contacts | Page::Rules) {
                    let before = ui.settings.clone();
                    // Drive uninterrupted, independent gestures for each
                    // opacity. Rebuilding the branch between hover and press
                    // would discard the widget's ownership of the gesture.
                    for a in [70,0,20] {
                        ui.settings.theme.background_opacity=a;
                        render(&mut cv,&mut ui,&s,inp,scale,true);
                        settle(&mut win,&cv)?;
                        for state in 0..=2 {
                            let test=InputState{
                                mx:891.,my:624.,pressed:state==1,down:state==1,..inp
                            };
                            render(&mut cv,&mut ui,&s,test,scale,true);
                            for _ in 0..10 {win.probe(&cv,false)?;}
                            if state<2 {
                                let phase=if state==0 {"hover"}else{"down"};
                                let suffix=if a==70 {String::new()}else{format!("-a{a}")};
                                snap(&format!("{k}-{phase}{suffix}"),&mut cv,&mut win,true)?;
                                win.host_status()?;
                            }
                        }
                        ui.window_blur();
                    }
                    ui.settings.theme.background_opacity=70;
                    if ui.settings != before {
                        return Err("Action dispatched without release".to_owned());
                    }
                }
                if id == 1 {
                    let _ = writeln!(metrics, "{k} settle={n} {}", win.material_stats());
                }
                ui.settings.theme.background_opacity=0;
                ui.settings.theme.reduce_transparency = true;
                render(&mut cv, &mut ui, &s, inp, scale, true);
                snap(&format!("{k}-solid"), &mut cv, &mut win, true)?;
                let host=win.host_status()?;
                ui.settings.theme.reduce_transparency = false;
                render(&mut cv,&mut ui,&s,inp,scale,true);
                win.probe(&cv,false)?;
                let clear=win.host_status()?;
                if id==0 && page==Page::Pulse {let _=writeln!(metrics,"{k} Solid a0: {host}, restored a0: {clear}");}
                ui.settings.theme.background_opacity=70;
            }
        }
        // Render original Win32-controller input transitions on the first
        // toggle. No actions are externally dispatched by the audit host.
        ui.page = Page::Contacts;
        let before = ui.settings.contact.zones[0].enabled;
        let m = InputState {
            mx: 922.,
            my: 93.,
            ..inp
        };
        for n in 0..=10 {
            let press = InputState {
                mx: m.mx + (n.min(5) as f32),
                pressed: n == 1,
                down: (1..9).contains(&n),
                clicked: n == 9,
                ..m
            };
            render(&mut cv, &mut ui, &s, press, scale, true);
            win.probe(&cv, false)?;
            if ui.settings.contact.zones[0].enabled != (before ^ (n >= 9)) {
                return Err(format!("toggle activation: {n}"));
            }
            if scale==1.5 && matches!(n,0|7) {
                ui.settings.theme.background_opacity=0;
                render(&mut cv,&mut ui,&s,press,scale,true);
                snap(if n==0{"hover-a0"}else{"press-a0"}, &mut cv, &mut win,true)?;
                win.host_status()?;
                ui.settings.theme.background_opacity=70;
                render(&mut cv,&mut ui,&s,press,scale,true);
            }
            if n == 7 {
                snap(&format!("pressed-{factor}"), &mut cv, &mut win, true)?;
            }
        }
        settle(&mut win, &cv)?;
        snap(&format!("released-{factor}"), &mut cv, &mut win, true)?;
        ui.settings.contact.zones[0].enabled = before;
        if scale == 1.5 {
            let mut map = UiState::new(study_settings(), false);
            map.page = Page::Contacts;
            map.settings.theme.background_opacity = 95;
            let mut sample = s.clone();
            sample.feedback.status = crate::contact::ContactStatus::Listening;
            render(&mut cv, &mut map, &sample, inp, scale, true);
            for (name, zone, taps) in [
                ("touch-front-enabled", 4usize, &[(922., 93.), (351., 348.), (922., 93.), (922., 402.)][..]),
                ("touch-back-enabled", 2, &[(380., 93.), (922., 93.)][..]),
            ] {
                for &(mx, my) in taps {
                    for down in [true, false] {
                        let tap = InputState { mx, my, pressed: down, down, clicked: !down, ..inp };
                        render(&mut cv, &mut map, &sample, tap, scale, true);
                    }
                }
                let contact = &map.settings.contact;
                if !contact.active || !contact.zones[zone].enabled || !contact.zones[0].enabled {
                    return Err(format!("{name}: receiver or master switch did not activate"));
                }
                sample.feedback.observed = Some((zone, 0.84, inp.now));
                for (id, theme) in [(0, "dark"), (1, "light")] {
                    map.settings.theme.index = id;
                    render(&mut cv, &mut map, &sample, inp, scale, true);
                    settle(&mut win, &cv)?;
                    snap(&format!("{name}-{theme}"), &mut cv, &mut win, false)?;
                }
            }
        }
        ui.settings.theme = study_settings().theme;
        for n in 0..60 {
            let (page, name) = pages[n % 10];
            ui.page = page;
            inp.now += Duration::from_millis(32);
            let at = Instant::now();
            render(&mut cv, &mut ui, &s, inp, scale, true);
            win.probe(&cv, false)?;
            if n < 10 {
                settle(&mut win, &cv)?;
                if scale == 1.5 {
                    snap(name, &mut cv, &mut win, false)?;
                    ui.settings.theme.background_opacity=0;
                    render(&mut cv,&mut ui,&s,inp,scale,true);
                    snap(&format!("{name}-a0"), &mut cv, &mut win,true)?;
                    win.host_status()?;
                    ui.settings.theme.background_opacity=70;
                }
            } else {
                time.push(at.elapsed().as_secs_f64() * 1000.);
            }
        }
        summary(&mut metrics, &format!("{factor}% switches"), &mut time);
        ui.page = Page::Pulse;
        render(&mut cv, &mut ui, &s, inp, scale, true);
        settle(&mut win, &cv)?;
        let mut hover = vec![];
        for n in 0..40 {
            let at = Instant::now();
            let x = (n * 20 + 52) as f32;
            render(
                &mut cv,
                &mut ui,
                &s,
                InputState {
                    mx: x,
                    my: 312.,
                    ..inp
                },
                scale,
                true,
            );
            win.probe(&cv, false)?;
            hover.push(at.elapsed().as_secs_f64() * 1000.);
        }
        summary(&mut metrics, &format!("{factor}% plot pointer"), &mut hover);
        // Same input path as the user, from pointer-down through a real
        // change to the slider and its immediate-mode settling frame. This
        // measures the UI thread, not scanout or external DWM cost.
        let saved=ui.settings.theme;
        ui.overlay=Overlay::ThemeMenu;
        ui.settings.theme.background_opacity=20;
        ui.settings.theme.background_blur=0;
        render(&mut cv,&mut ui,&s,inp,scale,true);
        settle(&mut win,&cv)?;
        let mut blur_ticks=Vec::new();
        let mut through=Vec::new();
        for n in 0..=50 {
            let percent=2*n;
            let event=InputState{
                mx:528.+310.*percent as f32/100.,my:511.,pressed:n==0,down:true,clicked:false,
                now:inp.now+Duration::from_millis(n*18),..inp
            };
            let at=Instant::now();
            render(&mut cv,&mut ui,&s,event,scale,true);
            win.probe(&cv,false)?;
            let single=at.elapsed().as_secs_f64()*1000.;
            render(&mut cv,&mut ui,&s,InputState{pressed:false,..event},scale,true);
            win.probe(&cv,false)?;
            let both=at.elapsed().as_secs_f64()*1000.;
            if ui.settings.theme.background_blur as u64 != percent ||
               (cv.glass[11]*100.-percent as f32).abs()>0.02 ||
               ui.settings.theme.background_opacity!=20 {
                return Err(format!("Blur drag mismatch at {factor}%: {percent}"));
            }
            if n>0 {blur_ticks.push(single);through.push(both);}
        }
        let release=InputState{mx:838.,my:511.,clicked:true,..inp};
        render(&mut cv,&mut ui,&s,release,scale,true);
        summary(&mut metrics, &format!("{factor}% blur pointer"), &mut blur_ticks);
        summary(&mut metrics, &format!("{factor}% blur settled"), &mut through);
        ui.overlay=Overlay::None;
        ui.settings.theme=saved;
    }
    let _ = writeln!(metrics, "At final DPI: {}", win.material_stats());
    ui.settings.theme.reduce_motion = true;
    ui.page = Page::Studio;
    for (tab, name) in [
        (StudioTab::Clock, "clock"),
        (StudioTab::Widgets, "widgets"),
        (StudioTab::Layers, "layers"),
        (StudioTab::Wear, "wear"),
    ] {
        ui.studio_tab = tab;
        render(&mut cv, &mut ui, &s, inp, 1.5, true);
        snap(name, &mut cv, &mut win, false)?;
    }
    ui.page = Page::Pulse;
    for (over, name) in [
        (Overlay::ThemeMenu, "appearance"),
        (Overlay::Tools, "tools"),
    ] {
        ui.overlay = over;
        render(&mut cv, &mut ui, &s, inp, 1.5, true);
        snap(name, &mut cv, &mut win, false)?;
    }
    ui.settings.theme.reduce_motion=false;
    ui.settings.theme.background_opacity=0;
    for (page,over,name) in [
        (Page::Pulse,Overlay::ThemeMenu,"appearance-a0"),
        (Page::Pulse,Overlay::Tools,"options-a0"),
        (Page::Pulse,Overlay::ColorPicker(3),"picker-a0"),
        (Page::Rules,Overlay::RuleSource,"source-menu-a0"),
    ]{
        ui.page=page;
        ui.overlay=over;
        render(&mut cv,&mut ui,&s,inp,1.5,true);
        snap(name,&mut cv,&mut win,true)?;
        win.host_status()?;
        bgra(&format!("{name}-ink"),cv.pixels())?;
    }
    ui.page=Page::Pulse;
    ui.settings.theme=study_settings().theme;
    ui.overlay = Overlay::None;
    rt.cycle();
    let idle_snap = rt.snapshot();
    render(&mut cv, &mut ui, &idle_snap, inp, 1.5, true);
    settle(&mut win, &cv)?;
    snap("idle", &mut cv, &mut win, false)?;
    let mut gate = frame::Frames::default();
    let mut idle = 0;
    for i in 0..=500 {
        inp.now += Duration::from_millis(16);
        if win.material_motion() || gate.should_paint(&ui, &idle_snap, inp, cv.size(), false) {
            render(&mut cv, &mut ui, &idle_snap, inp, 1.5, true);
            win.probe(&cv, false)?;
            if i > 0 {
                idle += 1;
            }
        }
    }
    let (presents, bands) = win.stats();
    let _ = writeln!(
        metrics,
        "Hidden GPU only. Presents={presents}; native affine bands={bands}; idle={idle}/500; idle material quiescent"
    );
    std::fs::write(Path::new(ROOT).join("metrics.txt"), metrics).map_err(|e| e.to_string())?;
    if idle != 0 {
        return Err("Unexpected idle frame".into());
    }
    Ok(())
}
