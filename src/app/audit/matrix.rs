//! Study-only, same Canvas/UiState -> Headless -> D3D11 pipeline.
//! Indexed rows use a fixed local matrix; no external paths or host readback.
use super::*;
use crate::{ui::{FaceTab,Key},config::Settings,watch::{LinkState,TransferState}};
use std::fmt::Write as _;
const ROOT: &str = "target/appearance";
pub(super) fn run(before:bool)->Result<(),String>{
    let out=Path::new(ROOT).join(if before{"before"}else{"after"});
    std::fs::create_dir_all(&out).map_err(|e|e.to_string())?;
    unsafe{let _=SetProcessDpiAwarenessContext(-4);}
    let mut surface=native::Surface::new(1220,700,&WorkArea::default(),true)?;
    let mut cv=Canvas::new()?;
    cv.audit_labels=true;
    let data=std::fs::read_to_string("target/appearance/matrix.tsv").map_err(|e|e.to_string())?;
    let started=Instant::now();
    let mut meta=String::new();
    for row in data.lines().skip(1){
        let t:Vec<_>=row.split('\t').collect();
        if t.len()!=13{return Err("Bad fixture format".into());}
        let num=|n:usize| t[n].parse::<i32>().map_err(|_|"Bad fixture value".to_owned());
        let index=num(0)?;
        if !(1..=512).contains(&index){return Err("Bad index".into())}
        if before && t[12]!="pair"{continue}
        let dpi=num(8)?;
        if !matches!(dpi,100|125|150){return Err("Unknown scale".into());}
        let scale=dpi as f32/100.;
        let mut cfg=Settings::parse(&format!("theme={}\nbackground_opacity={}\nbackground_blur={}\nhue_shift={}\nreduce_transparency={}\nreduce_motion={}\n",num(2)?,num(3)?,num(4)?,num(5)?,num(6)?,num(7)?));
        if cfg.theme.index==6{
            cfg.theme.custom=match t[9] {
                "collision"=>[0x777777,0xeeeeee,0x777777,0xffffff],
                "defaults"|"clear-blur"|"system-solid"|"system-contrast"|"fallback"=>Settings::default().theme.custom,
                _=>[0x1d1521,0x2d233a,0xffedf5,0xffb66b],
            };
            if t[9]=="defaults" { cfg=Settings::default(); }
        }
        let state=t[9];
        let (page,tab)=match t[1]{
            "pulse"|"appearance"|"tools"|"picker0"|"picker1"|"picker2"|"picker3"=>(Page::Pulse,StudioTab::Bg),
            "touch"=>(Page::Contacts,StudioTab::Bg),
            "rules"|"source"=>(Page::Rules,StudioTab::Bg),
            "output"=>(Page::Output,StudioTab::Bg),
            "device"=>(Page::Device,StudioTab::Bg),
            "alerts"=>(Page::Alerts,StudioTab::Bg),
            "health"=>(Page::Health,StudioTab::Bg),
            "media"=>(Page::Media,StudioTab::Bg),
            "studio"|"studio-video"=>(Page::Studio,StudioTab::Bg),
            "clock"=>(Page::Studio,StudioTab::Clock),
            "widgets"=>(Page::Studio,StudioTab::Widgets),
            "layers"=>(Page::Studio,StudioTab::Layers),
            "wear"=>(Page::Studio,StudioTab::Wear),
            "faces"|"video"=>(Page::Faces,StudioTab::Bg),
            _=>return Err("Unknown route".into())
        };
        match state {
            "repair"|"repair-confirm"=>{cfg.rules.invalid_file=true;}
            "saved"|"list"|"remove"=>{cfg.rules.rows=(0..8).map(|k|{
                let mut r=crate::rules::Rule::example(k);
                r.source=crate::rules::Source::Zone(k);
                r.enabled=k%2==0;r
            }).collect();}
            "zones"|"preview"|"timing"=>{for (k,z) in cfg.contact.zones.iter_mut().enumerate(){z.enabled=k%2==0;}}
            _=>{}
        }
        let mut model=crate::study::Study::new(cfg.clone());
        let n=match state{"offline"=>1,"watch"|"help"=>2,"timeout"=>3,"waiting"=>4,_=>0};
        for _ in 0..n{model.cycle();}
        let mut s=model.snapshot();
        if state=="transfer" && let Some(w)=s.watch.link.connected_mut(){
            w.transfer=TransferState::Running{label:"Preview · audio".into(),pct:47};
        }
        if state=="windows"{s.watch.link=LinkState::Pairing(crate::watch::AWAIT_WINDOWS.into());s.hr=Default::default();}
        if state=="missing"{s.watch.link=LinkState::Disconnected("No selected D3.".into());s.hr=Default::default();}
        let mut ui=UiState::new(cfg,false);
        ui.page=page;
        ui.studio_tab=tab;
        if t[1]=="video"{ui.face_tab=FaceTab::Video;}
        if t[1]=="studio-video"{ui.set_studio_video("study-loop.mp4".into());}
        if state=="photo"{ui.set_studio_image("study-image.png".into());}
        if state=="package"{ui.hwt_path="Aurora-study.hwt".into();}
        let overlay=match t[1] {
            "appearance"=>Overlay::ThemeMenu,
            "tools"=>Overlay::Tools,
            "source"=>Overlay::RuleSource,
            "picker0"=>Overlay::ColorPicker(0),
            "picker1"=>Overlay::ColorPicker(1),
            "picker2"=>Overlay::ColorPicker(2),
            "picker3"=>Overlay::ColorPicker(3),
            _=>Overlay::None,
        };
        let mut inp=InputState{mx:-311.,my:-22.,pressed:false,down:false,clicked:false,wheel:0.,now:Instant::now()};
        let focus=num(10)?==1;
        cv.rg_fallback=state=="fallback";
        cv.accessibility=crate::canvas::Accessibility {
            solid:state=="system-solid",
            still:state=="system-still",
            high_contrast:state=="system-contrast",
        };
        render(&mut cv,&mut ui,&s,inp,scale,focus);
        ui.overlay=overlay;
        ui.audit_view_state(state,inp.now);
        if state=="reader"{inp.mx=484.;inp.my=362.;}
        if state=="hover"||state=="down"{inp.mx=891.;inp.my=624.;}
        render(&mut cv,&mut ui,&s,inp,scale,focus);
        if state=="blur-focus" {
            inp.mx=714.;inp.my=511.;inp.down=true;inp.pressed=true;
            render(&mut cv,&mut ui,&s,inp,scale,focus);
            inp.down=false;inp.pressed=false;inp.clicked=true;
            render(&mut cv,&mut ui,&s,inp,scale,focus);
            inp.clicked=false;
            let _=ui.on_key(Key::Left,None);
            render(&mut cv,&mut ui,&s,inp,scale,focus);
            let _=ui.on_key(Key::Right,None);
            render(&mut cv,&mut ui,&s,inp,scale,focus);
            // Real app.rs repaints once after a setting changes.
            render(&mut cv,&mut ui,&s,inp,scale,focus);
        }
        if state=="keyboard"{
            let _=ui.on_key(Key::Tab,None);
            render(&mut cv,&mut ui,&s,inp,scale,focus);
        }
        let theme=ui.settings.theme;
        if theme.background_blur as i32!=num(4)? || theme.background_opacity as i32!=num(3)? ||
           theme.index as i32!=num(2)? || theme.hue_shift as i32!=num(5)? ||
           theme.reduce_motion!=(num(7)?!=0) || theme.reduce_transparency!=(num(6)?!=0) ||
           ui.page!=page || ui.overlay!=overlay {
            return Err(format!("Fixture state drift {index}"));
        }
        let steps=super::rust_glass::settle(&mut surface,&cv)?;
        if state=="down"{
            inp.down=true;inp.pressed=true;
            render(&mut cv,&mut ui,&s,inp,scale,focus);
            for _ in 0..7{surface.probe(&cv,false)?;}
        }
        let pixels=surface.probe(&cv,true)?;
        let host=surface.host_status()?;
        let (w,h)=cv.size();
        if (w,h)!=((1220.*scale) as usize,(700.*scale) as usize){return Err("Scale mismatch".into())}
        if !cv.window_active && focus{return Err("Unexpected activation".into())}
        let base=(cv.glass[4]*255.).round() as u32;
        let mut empty=0;
        for (i,&v) in pixels.iter().enumerate(){
            let a=v>>24;
            if a.abs_diff(base)<=1{empty+=1;}
            if a<base.saturating_sub(1) || [v&255,(v>>8)&255,(v>>16)&255].into_iter().any(|c|c>a) || (base==255 && a!=255) ||
                (base==0 && a==255 && cv.pixels()[i]>>24==0) {return Err(format!("invalid premul RGBA {index} {i}"));}
        }
        if empty<pixels.len()/5{return Err(format!("unexpected matte {index}"))}
        for (suffix,frame) in [("",pixels.as_slice()),("-ink",cv.pixels())]{
            let bytes=unsafe{std::slice::from_raw_parts(frame.as_ptr().cast::<u8>(),std::mem::size_of_val(frame))};
            std::fs::write(out.join(format!("{index:03}{suffix}.bgra")),bytes).map_err(|e|e.to_string())?;
        }
        let mut labels=String::new();
        for (r,colour,label) in &cv.audit_text{
            let _=writeln!(labels,"{:.2}\t{:.2}\t{:.2}\t{:.2}\t{:06x}\t{}",r.x,r.y,r.w,r.h,colour,label.replace(['\t','\n','\r']," "));
        }
        std::fs::write(out.join(format!("{index:03}.tsv")),labels).map_err(|e|e.to_string())?;
        let _=writeln!(meta,"{index}\t{w}\t{h}\t{base}\t{empty}\t{steps}\t{host}");
    }
    std::fs::write(out.join("host.tsv"),meta).map_err(|e|e.to_string())?;
    std::fs::write(out.join("render-meta.txt"),format!("Elapsed: {:?}; {:?}\n{}",started.elapsed(),surface.stats(),surface.material_stats())).map_err(|e|e.to_string())?;
    Ok(())
}