//! Stillmirror-grade frameless `HiDPI` UI for Nyades Pulse.
//! Zero boxes-in-boxes (max 1 surface nesting level), integrated 54px draggable studio titlebar,
//! generous readable typography (13.5–14px body, 20px Brand headlines), strict discriminated unions.

mod focus;
mod liquid;
mod home;
mod shell;
mod connection;
mod account;
mod touch;
mod rules_view;
use crate::canvas::{Canvas, Font, Rect};
use crate::config::{OscFlags, RouteMode, Settings, WATCH_LOCALES, WatchFlags};
use crate::contact::{BODY_ZONES, ContactStatus};
use crate::proto::{GalleryWidget, NotifStyle, WatchAlarm, WatchFaceLayout};
use crate::runtime::AppSnapshot;
use crate::studio::{self, BgKind, COLOR_SWATCHES, FrameKind, ScreenDesign, ScreenMode};
use crate::theme::{self, NAMES};
use crate::watch::{LinkState, TransferState, WatchCmd};
use crate::win::{CropSpec, HwtPreview};
use std::time::{Duration, Instant};

pub const LOGICAL_W:f32=980.;
pub const RAIL:f32=240.;
pub const OUTER_W:f32=LOGICAL_W+RAIL;
pub const LOGICAL_H: f32 = 700.0;
const PAGES:[Page;10]=[Page::Pulse,Page::Contacts,Page::Rules,Page::Output,Page::Device,Page::Alerts,Page::Health,Page::Media,Page::Studio,Page::Faces];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Pulse,
    Contacts,
    Rules,
    Device,
    Output,
    Alerts,
    Health,
    Studio,
    Faces,
    Media,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StudioTab {
    Bg,
    Clock,
    Widgets,
    Layers,
    Wear,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditField {
    OscDest,
    ContactPort,
    ContactCooldown,
    ContactThreshold,
    ContactHold,
    ContactAddress(usize),
    RuleAddress,
    RulePort,
    RuleCooldown,
    RuleThreshold,
    RuleLiteral,
    ChatboxTpl,
    NotifTitle,
    NotifBody,
    WeatherCity,
    AlarmTime,
    AlarmLabel,
    AccountId,
    CustomHex,
    ScreenName,
    ClockHex,
    StudioText,
}

impl EditField {
    fn strict(self)->bool {
        matches!(self,Self::AccountId|Self::ContactAddress(_)|Self::ContactPort|Self::ContactCooldown
            |Self::ContactThreshold|Self::ContactHold|Self::OscDest|Self::CustomHex|Self::ClockHex
            |Self::RuleAddress|Self::RulePort|Self::RuleCooldown|Self::RuleThreshold|Self::RuleLiteral)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Overlay {
    None,
    ThemeMenu,
    Tools,
    RuleSource,
    ColorPicker(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FaceTab {
    Photo,
    Video,
}

#[derive(Clone, Debug)]
pub enum UiAction {
    None,
    DragWindow,
    Minimize,
    Hide,
    Quit,
    Save,
    ToggleStartup,
    ResetStats,
    OpenFolder,
    OpenBluetooth,
    PickStudioImage,
    PickStudioVideo,
    PickStudioSticker,
    PickHwt,
    PickMusic,
    PickApp,
    Watch(WatchCmd),
    TestTouch(usize),
    RepairRules,
    #[cfg(feature="study")]StudyCycle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Backspace,
    Enter,
    Escape,
    Tab,
    Paste,
    BackTab,
    SelectAll,
    Space,
    NextPage,
    PreviousPage,
    Left,
    Right,
    Home,
    End,
    AudioSpeaker,
    AudioMic,
    AudioRefresh,
}

#[derive(Clone, Copy, Debug)]
pub struct InputState {
    pub mx: f32,
    pub my: f32,
    pub down: bool,
    pub pressed: bool,
    pub clicked: bool,
    pub wheel: f32,
    pub now: Instant,
}

#[derive(Clone, Copy)]
struct Paint {
    bg: u32,
    panel: u32,
    raised: u32,
    fg: u32,
    muted: u32,
    accent: u32,
    on_accent: u32,
    secondary: u32,
    line: u32,
    edge: u32,
    ok: u32,
    warn: u32,
    err: u32,
    solid:bool,
    still:bool,
}

impl From<theme::Theme> for Paint {
    fn from(t: theme::Theme) -> Self {
        let [bg, panel, fg, accent] = t.palette();
        let dark=theme::is_dark(panel);
        let raised=theme::blend(panel,fg,if dark {0.078}else{0.055});
        let layers=[panel,bg,raised];
        let read=|c|theme::legible(c,&layers);
        let accent=read(accent);
        Self {
            bg,panel,raised,fg:read(fg),
            muted:read(theme::blend(panel,fg,0.70)),
            accent,on_accent:theme::ink(accent),
            secondary:read(t.secondary()),
            line:theme::blend(panel,fg,if dark{0.115}else{0.132}),
            edge:theme::blend(panel,fg,0.34),
            ok:read(if dark {0x69e1ac}else{0x086742}),
            warn:read(if dark {0xffcc75}else{0x834500}),
            err:read(if dark {0xff949d}else{0xb01937}),
            solid:t.reduce_transparency,still:t.reduce_motion,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub enum Notice {
    #[default]
    Idle,
    Info(String),
    Ok(String),
    Err(String),
}

pub struct UiState {
    pub page: Page,
    pub settings: Settings,
    pub startup: bool,
    pub overlay: Overlay,
    audio: crate::audio::Panel,
    connection:connection::Flow,
    pub active_edit: Option<EditField>,
    pub edit_buf: String,
    pub hover_input: bool,
    pub hover_button:bool,
    focus:focus::Focus,
    header_controls:Vec<Rect>,
    expanded:bool,
    rail_folded:u8,
    read_index:Option<usize>,
    pin_index:Option<usize>,
    inspected:Vec<(u16,u16)>,
    lens_at:Instant,
    lens_pos:f32,
    touch_zone:usize,
    test_capture:Option<(usize,String)>,
    touch_demo:Option<String>,
    editor:rules_view::Editor,
    pub notice: Notice,
    pub last_notice_seq: u64,
    pub confirm: Option<(String, Instant)>,

    // Draft fields
    pub notif_style: NotifStyle,
    pub notif_title: String,
    pub notif_body: String,
    pub alarm_time: String,
    pub alarm_label: String,
    pub alarm_repeat: u8,
    pub alarms_local: Vec<WatchAlarm>,
    pub alarms_dirty: bool,
    pub selected_face: usize,
    pub face_tab: FaceTab,
    pub presets: Vec<ScreenDesign>,
    pub preset_idx: usize,
    pub studio: ScreenDesign,
    pub studio_tab: StudioTab,
    wear: crate::wear_layout::Design,
    pub studio_corner: usize, // 0=TL, 1=TR, 2=BL, 3=BR
    pub studio_media_src: (String, u32, u32, Vec<Vec<u8>>),
    pub studio_sticker_src: (String, u32, u32, Vec<u8>),
    pub studio_preview: (u64, usize, Vec<u8>),
    pub anim_start: Instant,
    pub hwt_path: String,
    pub hwt_preview: (String, Option<HwtPreview>),
    pub account_draft: String,

    // Scroll & pointer state
    pub face_scroll: i32,
    pub gallery_scroll: i32,
    pub music_scroll: i32,
    pub app_scroll: i32,
    pub drag_slider: Option<&'static str>,
    pub drag_crop: Option<(f32, f32, f32, f32)>,
}

impl UiState {
    pub fn set_info(&mut self, msg: impl Into<String>) {
        self.notice = Notice::Info(msg.into());
    }
    pub fn set_ok(&mut self, msg: impl Into<String>) {
        self.notice = Notice::Ok(msg.into());
    }
    pub fn set_err(&mut self, msg: impl Into<String>) {
        self.notice = Notice::Err(msg.into());
    }

    pub fn set_studio_image(&mut self, path: String) {
        self.studio.mode = ScreenMode::Photo;
        self.studio.bg_kind = BgKind::Image;
        self.studio.bg_path = path;
        self.studio.crop = CropSpec::default();
        self.studio_preview.0 = 0;
    }

    pub fn set_studio_video(&mut self, path: String) {
        self.studio.mode = ScreenMode::Video;
        self.studio.bg_kind = BgKind::Video;
        self.studio.bg_path = path;
        self.studio.crop = CropSpec::default();
        self.studio_preview.0 = 0;
    }

    pub fn set_studio_sticker(&mut self, path: String) {
        self.studio.sticker.path = path;
        self.studio_preview.0 = 0;
    }

    fn studio_render_hash(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.studio.bg_kind.key().hash(&mut h);
        self.studio.bg_path.hash(&mut h);
        self.studio.bg_color_a.hash(&mut h);
        self.studio.bg_color_b.hash(&mut h);
        self.studio.bg_dim.hash(&mut h);
        self.studio.crop.zoom.to_bits().hash(&mut h);
        self.studio.crop.pan_x.to_bits().hash(&mut h);
        self.studio.crop.pan_y.to_bits().hash(&mut h);
        self.studio.frame_kind.key().hash(&mut h);
        self.studio.frame_color.hash(&mut h);
        self.studio.text.text.hash(&mut h);
        self.studio.text.brand_font.hash(&mut h);
        self.studio.text.size.hash(&mut h);
        self.studio.text.x_pct.hash(&mut h);
        self.studio.text.y_pct.hash(&mut h);
        self.studio.text.color.hash(&mut h);
        self.studio.text.shadow.hash(&mut h);
        self.studio.sticker.path.hash(&mut h);
        self.studio.sticker.scale_pct.hash(&mut h);
        self.studio.sticker.x_pct.hash(&mut h);
        self.studio.sticker.y_pct.hash(&mut h);
        h.finish().max(1)
    }

    fn ensure_studio_preview(&mut self, now: Instant) {
        if matches!(self.studio.bg_kind, BgKind::Image | BgKind::Video) && !self.studio.bg_path.is_empty() {
            if self.studio_media_src.0 != self.studio.bg_path || self.studio_media_src.3.is_empty() {
                let is_anim = self.studio.bg_kind == BgKind::Video
                    || std::path::Path::new(&self.studio.bg_path)
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("gif"));
                let loaded = if is_anim {
                    crate::win::extract_animated_frames_bgra(std::path::Path::new(&self.studio.bg_path))
                } else {
                    crate::win::load_image_bgra_source(std::path::Path::new(&self.studio.bg_path))
                        .map(|(w, h, b)| (w, h, vec![b]))
                };
                let (sw, sh, frames) = loaded.unwrap_or_else(|_| (408, 480, vec![crate::win::generate_nyades_bgra(408, 480)]));
                self.studio_media_src = (self.studio.bg_path.clone(), sw, sh, frames);
                self.studio_preview.0 = 0;
                self.anim_start = now;
            }
        } else if !self.studio_media_src.0.is_empty() {
            self.studio_media_src = (String::new(), 0, 0, Vec::new());
        }

        if !self.studio.sticker.path.is_empty() {
            if self.studio_sticker_src.0 != self.studio.sticker.path {
                let (sw, sh, raw) = crate::win::load_image_bgra_source(std::path::Path::new(&self.studio.sticker.path))
                    .unwrap_or_else(|_| (0, 0, Vec::new()));
                self.studio_sticker_src = (self.studio.sticker.path.clone(), sw, sh, raw);
                self.studio_preview.0 = 0;
            }
        } else if !self.studio_sticker_src.0.is_empty() {
            self.studio_sticker_src = (String::new(), 0, 0, Vec::new());
        }

        let fcnt = self.studio_media_src.3.len().max(1);
        let fidx = if matches!(self.studio.bg_kind, BgKind::Image | BgKind::Video) && fcnt > 1 {
            ((now.saturating_duration_since(self.anim_start).as_millis() / 125) as usize) % fcnt
        } else {
            0
        };
        let hash = self.studio_render_hash();
        if self.studio_preview.0 == hash && self.studio_preview.1 == fidx && !self.studio_preview.2.is_empty() {
            return;
        }
        let media = self.studio_media_src.3.get(fidx).map(|b| (self.studio_media_src.1, self.studio_media_src.2, b.as_slice()));
        let sticker = (!self.studio_sticker_src.3.is_empty())
            .then_some((self.studio_sticker_src.1, self.studio_sticker_src.2, self.studio_sticker_src.3.as_slice()));
        let bgra = studio::render_screen_bgra(&self.studio, media, sticker, 238, 280);
        self.studio_preview = (hash, fidx, bgra);
    }

    fn ensure_hwt_preview(&mut self) {
        if self.hwt_preview.0 == self.hwt_path {
            return;
        }
        let prev = if self.hwt_path.is_empty() {
            None
        } else {
            crate::win::extract_hwt_preview(std::path::Path::new(&self.hwt_path))
        };
        self.hwt_preview = (self.hwt_path.clone(), prev);
    }

    pub fn new(settings: Settings, startup: bool) -> Self {
        let presets = studio::load_presets();
        let studio = presets.first().cloned().unwrap_or_default();
        Self {
            page: Page::Pulse,
            settings,
            startup,
            overlay: Overlay::None,
            audio: crate::audio::Panel::default(),
            connection:Default::default(),
            active_edit: None,
            edit_buf: String::new(),
            hover_input: false,
            hover_button:false,
            focus:Default::default(),
            header_controls:Vec::new(),expanded:false,rail_folded:0,read_index:None,pin_index:None,inspected:Vec::new(),
            lens_at:Instant::now(),
            lens_pos:-1.,
            touch_zone:0,
            test_capture:None,
            touch_demo:None,
            editor:Default::default(),
            notice: Notice::Idle,
            last_notice_seq: 0,
            confirm: None,
            notif_style: NotifStyle::App,
            notif_title: "Nyades Pulse".into(),
            notif_body: String::new(),
            alarm_time: "08:00".into(),
            alarm_label: "Alarm".into(),
            alarm_repeat: 0x1F,
            alarms_local: Vec::new(),
            alarms_dirty: false,
            selected_face: 0,
            face_tab: FaceTab::Photo,
            presets,
            preset_idx: 0,
            studio,
            studio_tab: StudioTab::Bg,
            wear: crate::wear_layout::Design::default(),
            studio_corner: 0,
            studio_media_src: (String::new(), 0, 0, Vec::new()),
            studio_sticker_src: (String::new(), 0, 0, Vec::new()),
            studio_preview: (0, 0, Vec::new()),
            anim_start: Instant::now(),
            hwt_path: String::new(),
            hwt_preview: (String::new(), None),
            account_draft: String::new(),
            face_scroll: 0,
            gallery_scroll: 0,
            music_scroll: 0,
            app_scroll: 0,
            drag_slider: None,
            drag_crop: None,
        }
    }

    pub fn sync(&mut self, snap: &AppSnapshot) {
        if snap.notice_seq != self.last_notice_seq && !snap.notice.is_empty() {
            self.last_notice_seq = snap.notice_seq;
            self.notice = if snap.notice.contains("error") || snap.notice.contains("failed") {
                Notice::Err(snap.notice.clone())
            } else if snap.notice.contains("confirmed") || snap.notice.contains("Delivered") || snap.notice.contains("saved") {
                Notice::Ok(snap.notice.clone())
            } else {
                Notice::Info(snap.notice.clone())
            };
        }
        if let Some(w) = snap.watch.link.connected() {
            if self.alarms_dirty && self.alarms_local==w.alarms { self.alarms_dirty=false; }
            if !self.alarms_dirty {
                self.alarms_local.clone_from(&w.alarms);
            }
            if !w.faces.is_empty() && self.selected_face >= w.faces.len() {
                self.selected_face = 0;
            }
        }
    }

    pub fn on_char(&mut self, ch: char) {
        let Some(field) = self.active_edit else { return };
        if ch.is_control() {
            return;
        }
        if std::mem::take(&mut self.focus.selected){self.edit_buf.clear();}
        // Keep the entire attempted value. Silently dropping letters or a sixth
        // digit turns an invalid port or path into a *different*, valid target.
        if field.strict() {
            if self.edit_buf.len()<256 {self.edit_buf.push(ch);}
            else {self.set_err("Input is too long. Use Ctrl+A to replace it.");}
            return;
        }
        let ok = match field {
            EditField::CustomHex | EditField::ClockHex => ch.is_ascii_hexdigit() || (ch == '#' && self.edit_buf.is_empty()),
            EditField::OscDest => ch.is_ascii_alphanumeric() || matches!(ch, '.' | ':' | '-'),
            EditField::ContactPort | EditField::ContactCooldown | EditField::ContactThreshold => ch.is_ascii_digit(),
            EditField::ContactAddress(_) => ch.is_ascii(),
            EditField::AlarmTime => ch.is_ascii_digit() || ch == ':',
            _ => true,
        };
        let max_len = match field {
            EditField::CustomHex | EditField::ClockHex => 7,
            EditField::AlarmTime => 5,
            EditField::AlarmLabel | EditField::ScreenName => 24,
            EditField::StudioText => 32,
            EditField::NotifTitle | EditField::WeatherCity => 40,
            EditField::OscDest => 48,
            EditField::ContactPort | EditField::ContactCooldown => 5,
            EditField::ContactThreshold => 2,
            _ => 140,
        };
        if ok && self.edit_buf.chars().count() < max_len {
            let c = if matches!(field, EditField::CustomHex | EditField::ClockHex) { ch.to_ascii_uppercase() } else { ch };
            self.edit_buf.push(c);
        }
    }

    pub fn on_key(&mut self, key: Key, clip: Option<&str>) -> UiAction {
        if self.page==Page::Media && self.overlay==Overlay::None && self.active_edit.is_none() {
            match key {
                Key::AudioSpeaker=>self.audio_request(crate::audio::Direction::Speaker, Instant::now()),
                Key::AudioMic=>self.audio_request(crate::audio::Direction::Mic, Instant::now()),
                Key::AudioRefresh=>self.audio.run(None), _=>{}
            }
        }
        match key {
            Key::Escape => {
                if self.active_edit.is_some() {
                    self.active_edit = None;
                    self.focus.edit_rect=None;
                    self.focus.selected=false;
                    self.edit_buf.clear();
                } else if self.overlay != Overlay::None {
                    self.focus.cancel();
                    self.overlay = Overlay::None;
                } else if self.page==Page::Pulse && self.pin_index.take().is_some(){
                    self.read_index=None;
                } else if self.confirm.as_ref().is_some_and(|(key,_)|key==account::CLEAR){
                    self.confirm=None;
                    self.focus.cancel();
                } else if self.connection.phase.busy() && matches!(self.page,Page::Pulse|Page::Device|Page::Alerts) {
                    return self.connection.cancel();
                } else {
                    return UiAction::Hide;
                }
            }
            Key::Enter | Key::Space if self.active_edit.is_none() => self.focus.activate=true,
            Key::Enter => self.commit_edit(),
            Key::SelectAll if self.active_edit.is_some()=>self.focus.selected=true,
            Key::Backspace if self.active_edit.is_some() => {
                if std::mem::take(&mut self.focus.selected){ self.edit_buf.clear(); }else{ self.edit_buf.pop(); }
            }
            Key::Paste if self.active_edit.is_some() => {
                if let Some(txt)=clip {
                    let txt=if self.active_edit==Some(EditField::AccountId){txt.trim()}else{txt};
                    if txt.chars().count()>140 || txt.chars().any(char::is_control) {
                        if self.active_edit==Some(EditField::AccountId){self.account_draft.clear();self.edit_buf.clear();self.focus.selected=true;}
                        self.set_err("Paste one line, up to 140 characters.");
                    } else if let Some(field)=self.active_edit {
                        let proposed=if self.focus.selected {txt.to_owned()}else{format!("{}{txt}",self.edit_buf)};
                        if field.strict() {
                            if proposed.len()>256 {self.set_err("Too long. Use Ctrl+A to replace this field."); return UiAction::None;}
                            self.edit_buf=proposed;
                            self.focus.selected=false;
                        } else {
                            for ch in txt.chars(){self.on_char(ch);}
                        }
                    }
                }
            }
            Key::NextPage | Key::PreviousPage if self.overlay==Overlay::None => {
                self.commit_edit();
                if self.active_edit.is_none(){
                    if let Some(i)=PAGES.iter().position(|&p|p==self.page){
                        let index=if key==Key::NextPage{(i+1)%PAGES.len()}else{(i+PAGES.len()-1)%PAGES.len()};
                        self.go(PAGES[index]);
                    }
                }
            }
            Key::Tab | Key::BackTab => {
                self.commit_edit();
                if self.active_edit.is_none(){self.focus.delta=if key==Key::Tab{1}else{-1};}
            }
            Key::Left | Key::Right if self.active_edit.is_none()=>{
                self.focus.by_keyboard=true;
                self.focus.nudge=if key==Key::Right{1}else{-1};
            }
            Key::Home|Key::End if self.active_edit.is_none() && self.overlay==Overlay::ThemeMenu=>{
                self.focus.by_keyboard=true; self.focus.endpoint=Some(key==Key::End);
            }
            _ => {}
        }
        UiAction::None
    }

    fn begin_edit(&mut self, field: EditField, current: &str) {
        if self.active_edit == Some(field) {
            return;
        }
        self.commit_edit();
        if self.active_edit.is_some(){return;}
        self.focus.selected=true;
        self.active_edit = Some(field);
        current.clone_into(&mut self.edit_buf);
    }

    pub(crate) fn pointer_target(&self,input:InputState)->Option<(i32,i32)> {
        if self.expanded && input.mx>=-RAIL&&input.my>=0.&&input.my<LOGICAL_H {
            if (!self.settings.theme.reduce_motion&&input.mx<0.) || (self.page==Page::Pulse&&self.overlay==Overlay::None&&shell::PLOT.contains(input.mx,input.my)){
                return Some(((input.mx*2.).round()as i32,(input.my*2.).round()as i32));
            }
        }
        if input.down {return Some((input.mx.round() as i32,input.my.round() as i32));}
        self.focus.hit(input.mx,input.my).map(|r| (r.x.round() as i32,r.y.round() as i32))
    }
    pub(crate) fn animating(&self)->bool {
        let target=self.nav_target();
        !self.settings.theme.reduce_motion && !self.focus.by_keyboard && self.lens_pos>=0. && (self.lens_pos-target).abs()>0.002
    }
    pub(crate) fn settle_key(&self)->bool { self.focus.activate }
    pub fn window_blur(&mut self){
        self.focus.blur();
        self.test_capture=None;
        self.drag_slider=None;
        self.drag_crop=None;
        self.confirm=None;
    }

    fn edit_error(&self,field:EditField,value:&str)->Option<&'static str>{
        let val=value.trim();
        if field.strict() && value.len()>140 {return Some("Use at most 140 characters.");}
        match field {
            EditField::AccountId if !val.is_empty() && (!(6..=32).contains(&val.len()) || !val.bytes().all(|b|b.is_ascii_digit()))=>
                Some("Use 6 to 32 digits for the Huawei ID. Esc cancels."),
            EditField::CustomHex|EditField::ClockHex=>{
                let code=val.strip_prefix('#').unwrap_or(val);
                if code.len()==6 && code.as_bytes().iter().all(u8::is_ascii_hexdigit){None}
                else {Some("Use six hex digits, for example #6DDBDA. Esc cancels.")}
            },
            EditField::RuleAddress|EditField::RulePort|EditField::RuleLiteral|EditField::RuleCooldown|EditField::RuleThreshold=>
                self.rule_error(field,val),
            EditField::ContactPort=>match val.parse::<u16>() {
                Ok(n @ 1..) if n!=self.settings.osc.port && (n!=self.settings.rules.port || !self.settings.rules.live)=>None,
                Ok(1..)=>Some("Use a different port for touch input and OSC output."),
                _=>Some("Enter a port from 1 to 65535."),
            },
            EditField::ContactCooldown if !matches!(val.parse::<u16>(),Ok(1000..=15000))=>Some("Use a watch cooldown of 1000 to 15000 ms."),
            EditField::ContactHold if !matches!(val.parse::<u16>(),Ok(0..=2000))=>Some("Use a minimum hold from 0 to 2000 ms."),
            EditField::ContactThreshold if !matches!(val.parse::<u8>(),Ok(25..=90))=>Some("Use a touch threshold of 25 to 90%."),
            EditField::ContactAddress(i)=>{
                let mut cfg=self.settings.contact.clone();
                if !cfg.set_address(i,val) {Some("Use a unique, exact /avatar/parameters/... address. Esc cancels.")}
                else if crate::osc::legacy_writes(&self.settings.osc,val) {Some("A Pulse pack writes this path. Use a different receiver.")}
                else if self.settings.rules.rows.iter().any(|r|r.enabled && r.address==val) {Some("This is an OSC rule output. Use another receiver.")}
                else {None}
            },
            EditField::OscDest=>{
                let Some((host,port))=val.rsplit_once(':') else {return Some("Enter host:port, for example 127.0.0.1:9000.")};
                if host.is_empty() || host.len()>48 || !host.bytes().all(|b|b.is_ascii_alphanumeric()||matches!(b,b'.'|b'-'))
                    || !matches!(port.parse::<u16>(),Ok(1..)) { Some("Enter host:port, for example 127.0.0.1:9000.") }
                else if port.parse::<u16>().ok()==Some(self.settings.contact.port){Some("Use an OSC output port different from touch input.")}
                else {None}
            },
            _=>None,
        }
    }

    pub fn commit_edit(&mut self) {
        let Some(field) = self.active_edit else { return };
        if let Some(reason)=self.edit_error(field,&self.edit_buf){
            self.set_err(reason);
            return;
        }
        self.active_edit=None;
        self.focus.edit_rect=None;
        self.focus.selected=false;
        let val = std::mem::take(&mut self.edit_buf);
        let val=if field.strict(){val.trim().to_owned()}else{val};
        if matches!(field,EditField::ContactPort|EditField::ContactThreshold|EditField::ContactHold|EditField::ContactCooldown|EditField::ContactAddress(_)){
            self.touch_demo=None;
        }
        if matches!(self.notice,Notice::Err(_)){self.notice=Notice::Idle;}
        match field {
            EditField::OscDest => {
                if let Some((h, p)) = val.trim().rsplit_once(':')
                    && let Ok(port) = p.parse::<u16>()
                    && port > 0
                {
                    if !h.is_empty() { h.clone_into(&mut self.settings.osc.host); }
                    self.settings.osc.port = port;
                }
            }
            EditField::RuleAddress|EditField::RulePort|EditField::RuleLiteral|EditField::RuleCooldown|EditField::RuleThreshold=>
                self.edit_rule_field(field,val),
            EditField::ContactPort => match val.parse::<u16>() {
                Ok(port @ 1..) => self.settings.contact.port = port,
                _ => self.set_err("Enter an OSC port from 1 to 65535."),
            },
            EditField::ContactCooldown => match val.parse::<u16>() {
                Ok(ms @ 1000..=15000) => self.settings.contact.cooldown_ms = ms,
                _ => self.set_err("Enter a cooldown from 1000 to 15000 ms."),
            },
            EditField::ContactHold => if let Ok(ms @ 0..=2000)=val.parse(){self.settings.contact.hold_ms=ms;},
            EditField::ContactThreshold => match val.parse::<u8>() {
                Ok(pct @ 25..=90) => self.settings.contact.threshold_pct = pct,
                _ => self.set_err("Enter a contact threshold from 25 to 90%."),
            },
            EditField::ContactAddress(i) => {
                if !self.settings.contact.set_address(i, val.trim()) {
                    self.set_err("Use a unique, exact /avatar/parameters/... address.");
                }
            }
            EditField::ChatboxTpl if !val.trim().is_empty() => self.settings.osc.chatbox_tpl = val,
            EditField::NotifTitle => self.notif_title = val,
            EditField::NotifBody => self.notif_body = val,
            EditField::WeatherCity if !val.trim().is_empty() => val.trim().clone_into(&mut self.settings.watch.weather_city),
            EditField::AlarmTime => self.alarm_time = val,
            EditField::AlarmLabel => self.alarm_label = val,
            EditField::AccountId => val.trim().clone_into(&mut self.account_draft),
            EditField::CustomHex => {
                if let Overlay::ColorPicker(slot) = self.overlay
                    && let Ok(c) = u32::from_str_radix(val.trim().trim_start_matches('#'), 16)
                    && let Some(dst) = self.settings.theme.custom.get_mut(slot)
                {
                    *dst = c & 0x00FF_FFFF;
                    self.settings.theme.index = 6;
                }
            }
            EditField::ScreenName if !val.trim().is_empty() => val.trim().clone_into(&mut self.studio.name),
            EditField::ClockHex => {
                if let Ok(c) = u32::from_str_radix(val.trim().trim_start_matches('#'), 16) {
                    self.studio.set_clock_rgb(c & 0x00FF_FFFF);
                }
            }
            EditField::StudioText => {
                self.studio.text.text = val.trim().to_owned();
            }
            _ => {}
        }
    }

    fn arm(&mut self, key: &str, prompt: &str, now: Instant) -> bool {
        if self.confirm.as_ref().is_some_and(|(k, until)| k == key && now < *until) {
            self.confirm = None;
            true
        } else {
            self.confirm = Some((key.to_owned(), now + Duration::from_secs(4)));
            self.set_info(prompt);
            false
        }
    }

    fn armed(&self, key: &str, now: Instant) -> bool {
        self.confirm.as_ref().is_some_and(|(k, until)| k == key && now < *until)
    }

    pub fn render_and_update(&mut self, cv: &mut Canvas, snap: &AppSnapshot, inp: InputState) -> UiAction {
        self.observe_connection(&snap.watch.link);
        let owner=(self.page,self.overlay);
        cv.controls.clear();
        let mut inp=self.focus.start(inp);
        if inp.clicked && self.active_edit.is_some() && self.focus.edit_rect.is_none_or(|r|!r.contains(inp.mx,inp.my)) {
            self.commit_edit();
            // An invalid draft must never prevent stopping an active route.
            let stop=self.overlay==Overlay::None && (
                (self.page==Page::Rules && self.settings.rules.live && rules_view::LIVE.contains(inp.mx,inp.my))
                || (self.page==Page::Contacts && self.settings.contact.active && touch::ALERT_SWITCH.contains(inp.mx,inp.my)));
            if self.active_edit.is_some()&&!stop{inp.clicked=false;}
        }
        let p = Paint::from(self.settings.theme);
        #[cfg(feature="rust-glass-study")]
        let p=if cv.rg_fallback {Paint{solid:true,still:true,..p}}else{p};
        let (w, h) = cv.logical_size();
        if !inp.down {
            self.drag_slider = None;
            self.drag_crop = None;
        }
        self.hover_input = false;
        let blocked = self.overlay != Overlay::None;
        if blocked { self.confirm=None; self.test_capture=None; }
        let main_inp = InputState {
            clicked: inp.clicked && !blocked,
            wheel: if blocked {0.}else{inp.wheel},
            pressed: inp.pressed && !blocked,
            down: inp.down && !blocked,
            ..inp
        };
        let mut act = UiAction::None;

        self.expanded=cv.origin>0.;
        let (header_act,theme_anchor)=if self.expanded{
            self.workspace(cv,p,w,snap,main_inp)
        }else{
            if !p.solid {cv.backdrop(p.bg,p.panel,p.accent,self.settings.theme.background_opacity,matches!(self.page,Page::Contacts|Page::Rules));}
            let h=self.draw_header(cv,p,w,snap,main_inp);
            self.draw_tabs(cv,p,home::navigation(w),snap,main_inp);
            h
        };
        if !matches!(header_act,UiAction::None){act=header_act;}

        // ── 3. Full-Width Open Workspace (1-level flat cards on bg, ZERO boxes-in-boxes) ──
        let work = Rect::new(16.0, 114.0, w - 32.0, (h - 114.0 - 44.0).max(200.0));
        if !self.expanded && matches!(self.page,Page::Contacts|Page::Rules){
            cv.rounded(Rect::new(16.,71.,948.,585.),18.,p.bg,255);
        }
        let work_act = match self.page {
            Page::Pulse => self.page_pulse(cv, p, work, snap, main_inp),
            Page::Device => self.device(cv,p,work,snap,main_inp),
            Page::Output => self.output(cv,p,work,snap,main_inp),
            Page::Contacts => self.page_contacts(cv, p, work, snap, main_inp),
            Page::Rules => self.page_rules(cv, p, work, snap, main_inp),
            Page::Alerts => self.page_alerts(cv, p, work, snap, main_inp),
            Page::Health => self.page_health(cv, p, work, snap, main_inp),
            Page::Studio => self.page_studio(cv, p, work, snap, main_inp),
            Page::Faces => self.page_faces(cv, p, work, snap, main_inp),
            Page::Media => self.page_media(cv, p, work, snap, main_inp),
        };
        if !matches!(work_act, UiAction::None) {
            act = work_act;
        }

        if !self.expanded||self.page==Page::Output{self.page_context(cv,p,main_inp,snap);}
        // Commit active text input when clicking outside any text box
        if main_inp.clicked && !self.hover_input && self.active_edit.is_some() {
            self.commit_edit();
        }

        // ── 4. Quiet Bottom Footer Strip (status/live transfer progress left, utility actions right) ──
        let xfer = snap.watch.link.connected().and_then(|c| match &c.transfer {
            TransferState::Running { label, pct } => Some((label.as_str(), *pct)),
            TransferState::Idle => None,
        });
        if let Some((xlbl, xpct)) = xfer {
            let pr = Rect::new(18.0, h - 32.0, (w - 376.0).max(160.0), 26.0);
            cv.surface(pr, p.raised, p.line);
            cv.fill(Rect::new(pr.x, pr.y, pr.w * f32::from(xpct) / 100.0, pr.h), p.accent, 140);
            cv.text_clip(Font::Semibold, 12.5, pr, p.fg, &format!("{xlbl} {xpct}%"), true);
            if draw_btn(cv, p, Rect::new(w - 344.0, h - 32.0, 128.0, 26.0), "Cancel Transfer", false, true, main_inp) {
                act = UiAction::Watch(WatchCmd::CancelTransfer);
            }
        } else {
            if let Some((text,ink))=self.message(p,snap) {
                cv.rounded(Rect::new(22.,h-37.,w-44.,32.),15.,p.panel,255);
                cv.text_clip(Font::Regular,13.5,Rect::new(36.,h-37.,w-72.,32.),ink,text,true);
            }
        }
        if self.expanded{self.prioritize(cv);}else{self.promote_actions(cv);}
        cv.controls.append(&mut self.header_controls);
        // ── 5. Modal overlays ──
        if self.overlay != Overlay::None {
            cv.controls.clear();
            let modal=InputState{clicked:blocked&&inp.clicked, ..inp};
            if self.overlay==Overlay::Tools {act=self.tools(cv,p,modal);}
            else {self.draw_overlay(cv, p, theme_anchor,modal);}
        }
        self.hover_button=cv.controls.iter().any(|r|r.contains(inp.mx,inp.my));
        self.focus.end(cv,p,owner!=(self.page,self.overlay));
        act
    }

    // -----------------------------------------------------------------------
    // Legacy channels remain reachable via OSC and Tools.
        fn draw_pulse_osc(&mut self, cv: &mut Canvas, p: Paint, r: Rect, snap: &AppSnapshot, inp: InputState) -> UiAction {
        let lw = 550.0;
        let osc_r = Rect::new(r.x, r.y, lw, r.h);
        cv.surface(osc_r, p.panel, p.line);
        cv.text(Font::Semibold, 12.0, osc_r.x + 18.0, osc_r.y + 14.0, p.muted, "VRCHAT OSC OUTPUT");

        let pw = (osc_r.w - 36.0 - 40.0) / 5.0;
        for (i, (lbl, bit)) in [
            ("VRCOSC", OscFlags::VRCOSC),
            ("Nyades", OscFlags::NYADES),
            ("Classic", OscFlags::CLASSIC),
            ("Digits", OscFlags::DIGITS),
            ("Chatbox", OscFlags::CHATBOX),
        ]
        .into_iter()
        .enumerate()
        {
            if liquid::selection(cv, p, Rect::new(osc_r.x + 18.0 + (i as f32) * (pw + 10.0), osc_r.y + 42.0, pw, 36.0), lbl, self.settings.osc.flags.has(bit), inp) {
                self.settings.osc.flags.toggle(bit);
            }
        }

        let dest = format!("{}:{}", self.settings.osc.host, self.settings.osc.port);
        self.input(cv, p, EditField::OscDest, Rect::new(osc_r.x + 18.0, osc_r.y + 90.0, 174.0, 36.0), &dest, "127.0.0.1:9000", inp);
        let q_on = self.settings.osc.flags.has(OscFlags::OSCQUERY);
        if liquid::selection(cv, p, Rect::new(osc_r.x + 202.0, osc_r.y + 90.0, 130.0, 36.0), if q_on { "OSCQuery · On" } else { "OSCQuery · Off" }, q_on, inp) {
            self.settings.osc.flags.toggle(OscFlags::OSCQUERY);
        }
        let is_auto = self.settings.osc.mode == RouteMode::Auto;
        if draw_btn(cv, p, Rect::new(osc_r.x + 342.0, osc_r.y + 90.0, 106.0, 36.0), if is_auto { "Mode · Auto" } else { "Mode · All" }, false, false, inp) {
            self.settings.osc.mode = if is_auto { RouteMode::All } else { RouteMode::Auto };
        }
        if draw_btn(cv, p, Rect::new(osc_r.x + 458.0, osc_r.y + 90.0, osc_r.w - 476.0, 36.0), "Save", true, false, inp) {
            self.commit_edit();
            return UiAction::Save;
        }

        let half = (osc_r.w - 46.0) * 0.5;
        let mut nm = f32::from(self.settings.osc.norm_max);
        if self.slider(cv, p, "norm", Rect::new(osc_r.x + 18.0, osc_r.y + 140.0, half, 36.0), "Norm max", &format!("{} BPM", self.settings.osc.norm_max), &mut nm, 120.0, 260.0, inp) {
            self.settings.osc.norm_max = nm.round() as u16;
        }
        let mut sm = f32::from(self.settings.osc.smooth_pct);
        if self.slider(cv, p, "smooth", Rect::new(osc_r.x + 28.0 + half, osc_r.y + 140.0, half, 36.0), "Smoothing", &format!("{}%", self.settings.osc.smooth_pct), &mut sm, 0.0, 85.0, inp) {
            self.settings.osc.smooth_pct = sm.round() as u8;
        }

        // Right Card: Live Stream telemetry + Chatbox template (hairline rows, zero nested boxes!)
        let st_r = Rect::new(osc_r.x + osc_r.w + 14.0, r.y, r.w - lw - 14.0, r.h);
        cv.surface(st_r, p.panel, p.line);
        let active_n = snap.channels.iter().filter(|c| c.active).count();
        cv.text(Font::Semibold, 12.0, st_r.x + 18.0, st_r.y + 14.0, p.muted, if cfg!(feature="study"){"CHATBOX PREVIEW"}else{"LIVE STREAM & CHATBOX"});
        let rate_s = if cfg!(feature="study"){format!("{active_n} channels · UDP off")}else{format!("{active_n} ch · {:.1} pkt/s", snap.pkt_per_sec)};
        let rtw = cv.measure(Font::Regular, 12.0, &rate_s);
        cv.text(Font::Regular, 12.0, st_r.x + st_r.w - rtw - 18.0, st_r.y + 14.0, if snap.vrchat_running { p.ok } else { p.muted }, &rate_s);

        let tpl = self.settings.osc.chatbox_tpl.clone();
        self.input(cv, p, EditField::ChatboxTpl, Rect::new(st_r.x + 18.0, st_r.y + 42.0, st_r.w - 36.0, 34.0), &tpl, "Chatbox template", inp);

        let norm = if snap.hr.live && self.settings.osc.norm_max > 0 {
            format!("{:.3}", (snap.hr.smoothed_bpm / f32::from(self.settings.osc.norm_max)).clamp(0.0, 1.0))
        } else {
            "0.000".into()
        };
        let vrc_st = if cfg!(feature="study"){"Simulation only"}else if snap.legacy_error {"Check the OSC host or port"}else if snap.vrchat_running { "VRChat Live" } else { "Standby (UDP)" };
        let mode_s = if is_auto { "Auto (OSCQuery)" } else { "Broadcast All" };
        for (i, (k, v)) in [("VRChat", vrc_st), ("HRPercent", norm.as_str()), ("Routing", mode_s)].into_iter().enumerate() {
            let ry = st_r.y + 90.0 + (i as f32) * 32.0;
            if i > 0 {
                cv.fill(Rect::new(st_r.x + 18.0, ry - 4.0, st_r.w - 36.0, 1.0), p.line, 150);
            }
            cv.text_clip(Font::Regular, 12.5, Rect::new(st_r.x + 18.0, ry, 92.0, 24.0), p.muted, k, false);
            let col = if i==0 && snap.legacy_error{p.err}else if i == 0 && snap.vrchat_running { p.ok } else { p.fg };
            cv.text_clip(Font::Semibold, 13.0, Rect::new(st_r.x + 114.0, ry, st_r.w - 132.0, 24.0), col, v, false);
        }

        UiAction::None
    }

    // -----------------------------------------------------------------------
    // Page 2: Alerts, Weather, Find & PC Bridge (clean 2-column full width)
    // -----------------------------------------------------------------------

    #[allow(clippy::too_many_lines)]
    fn page_alerts(&mut self, cv: &mut Canvas, p: Paint, w: Rect, snap: &AppSnapshot, inp: InputState) -> UiAction {
        let cw = snap.watch.link.connected();
        let col_w = (w.w - 14.0) * 0.5;
        let lx = w.x;
        let rx = w.x + col_w + 14.0;

        // Left Top: Watch D3 Connection & Quick Actions
        let c1 = Rect::new(lx, w.y, col_w, 174.0);
        cv.surface(c1, p.panel, p.line);
        cv.text(Font::Semibold, 12.0, c1.x + 18.0, c1.y + 15.0, p.muted, "WATCH D3 LINK");
        let busy=self.connection.phase.busy();
        draw_status_pill(cv, p, Rect::new(c1.x + c1.w - 142.0, c1.y + 10.0, 124.0, 26.0), if cw.is_some() { p.ok } else { p.muted }, if cw.is_some() { "Connected" } else if busy {"Connecting"} else { "Offline" });
        let meta = cw.map_or_else(
            || self.connection.phase.screen_title().to_owned(),
            |c| format!("{} · {} · {}", c.info.model, c.info.firmware, c.wear.label()),
        );
        cv.text_clip(Font::Regular, 13.5, Rect::new(c1.x + 18.0, c1.y + 44.0, c1.w - 36.0, 24.0), p.fg, &meta, false);

        let hw = (c1.w - 46.0) * 0.5;
        let main=Rect::new(c1.x + 18.0, c1.y + 78.0, hw, 36.0);
        if self.connection.cancelling {
            liquid::muted_button(cv,p,main,"Cancelling…");
        }else if draw_btn(cv,p,main,if cw.is_some() { "Disconnect" } else {self.connection.phase.primary()},cw.is_none(),cw.is_some(),inp) {
            if cw.is_some(){ return UiAction::Watch(WatchCmd::Disconnect); }
            if !busy {self.go(Page::Pulse);}
            return self.connection.primary();
        }
        if draw_btn(cv,p,Rect::new(c1.x + 28.0 + hw,c1.y + 78.0,hw,36.0),"Watch connection",false,false,inp){
            self.go(Page::Device);
            return UiAction::None;
        }
        if let Some(device)=cw {
            if draw_btn(cv, p, Rect::new(c1.x + 18.0, c1.y + 124.0, hw, 36.0), if device.finding { "Stop Ring" } else { "Find Watch" }, device.finding, false, inp) {
                return UiAction::Watch(WatchCmd::FindWatch(!device.finding));
            }
            if draw_btn(cv, p, Rect::new(c1.x + 28.0 + hw, c1.y + 124.0, hw, 36.0), "Refresh All", false, false, inp) {
                return UiAction::Watch(WatchCmd::RefreshAll);
            }
        }else if busy{
            if draw_btn(cv,p,Rect::new(c1.x + 18.0,c1.y + 124.0,c1.w-36.,36.),"View progress on Pulse",false,false,inp) {
                self.go(Page::Pulse);
                return UiAction::None;
            }
        }

        // Left Bottom: Send Notification (10 Watch D3 Native App Icons)
        let c2 = Rect::new(lx, c1.y + c1.h + 14.0, col_w, w.h - c1.h - 14.0);
        cv.surface(c2, p.panel, p.line);
        cv.text(Font::Semibold, 12.0, c2.x + 18.0, c2.y + 15.0, p.muted, "SEND NOTIFICATION TO WATCH");
        let sw = (c2.w - 36.0 - 24.0) / 5.0;
        for (i, st) in NotifStyle::ALL.into_iter().enumerate() {
            let col = (i % 5) as f32;
            let row = (i / 5) as f32;
            let r = Rect::new(c2.x + 18.0 + col * (sw + 6.0), c2.y + 42.0 + row * 36.0, sw, 30.0);
            if draw_btn(cv, p, r, st.label(), self.notif_style == st, false, inp) {
                self.notif_style = st;
            }
        }
        let nt = self.notif_title.clone();
        let nb = self.notif_body.clone();
        self.input(cv, p, EditField::NotifTitle, Rect::new(c2.x + 18.0, c2.y + 124.0, c2.w - 36.0, 38.0), &nt, "Title (e.g. Nyades Pulse)", inp);
        self.input(cv, p, EditField::NotifBody, Rect::new(c2.x + 18.0, c2.y + 174.0, c2.w - 36.0, 38.0), &nb, "Type message to send to watch wrist…", inp);

        if draw_btn(cv, p, Rect::new(c2.x + 18.0, c2.y + 228.0, c2.w - 36.0, 42.0), "Send Notification to Watch", true, false, inp) {
            self.commit_edit();
            if self.notif_body.trim().is_empty() {
                self.set_err("Type a notification message first.");
            } else {
                let title = self.notif_title.clone();
                let text = std::mem::take(&mut self.notif_body);
                return UiAction::Watch(WatchCmd::SendNotification { style: self.notif_style, title, text });
            }
        }
        cv.text_clip(Font::Regular, 12.0, Rect::new(c2.x + 18.0, c2.y + 284.0, c2.w - 36.0, 22.0), p.muted, "Native watch icon selected by app · SMS pops full banner.", false);
        let calling = cw.is_some_and(|c| c.call_id.is_some());
        if draw_btn(
            cv,
            p,
            Rect::new(c2.x + 18.0, c2.y + 312.0, c2.w - 36.0, 36.0),
            if calling { "Stop Call Vibrate" } else { "Test Call Vibrate" },
            calling,
            calling,
            inp,
        ) {
            return UiAction::Watch(WatchCmd::CallVibrate(!calling));
        }

        // Right Top: Live Open-Meteo Weather & 8-Day Forecast (+ Manual Override)
        let c3 = Rect::new(rx, w.y, col_w, 274.0);
        cv.surface(c3, p.panel, p.line);
        cv.text(Font::Semibold, 12.0, c3.x + 18.0, c3.y + 15.0, p.muted, "WEATHER & 8-DAY FORECAST");
        let aw = self.settings.watch.flags.has(WatchFlags::AUTO_WEATHER);
        if draw_btn(cv, p, Rect::new(c3.x + c3.w - 130.0, c3.y + 8.0, 112.0, 28.0), if aw { "Auto 30m · On" } else { "Auto 30m · Off" }, aw, false, inp) {
            self.settings.watch.flags.toggle(WatchFlags::AUTO_WEATHER);
        }
        let wc = self.settings.watch.weather_city.clone();
        self.input(cv, p, EditField::WeatherCity, Rect::new(c3.x + 18.0, c3.y + 44.0, c3.w - 36.0, 36.0), &wc, "City (Москва, Moscow, Tokyo…)", inp);
        if draw_btn(cv, p, Rect::new(c3.x + 18.0, c3.y + 90.0, c3.w - 36.0, 38.0), "Fetch Live Weather & Push to Watch D3", true, false, inp) {
            self.commit_edit();
            return UiAction::Watch(WatchCmd::FetchLiveWeather(self.settings.watch.weather_city.clone()));
        }
        cv.fill(Rect::new(c3.x + 18.0, c3.y + 138.0, c3.w - 36.0, 1.0), p.line, 160);
        let mut wt = f32::from(self.settings.watch.weather_temp_c);
        if self.slider(cv, p, "wtemp", Rect::new(c3.x + 18.0, c3.y + 148.0, c3.w - 168.0, 34.0), "Manual", &format!("{}°C", self.settings.watch.weather_temp_c), &mut wt, -35.0, 45.0, inp) {
            self.settings.watch.weather_temp_c = wt.round() as i8;
        }
        if draw_btn(cv, p, Rect::new(c3.x + c3.w - 142.0, c3.y + 148.0, 124.0, 34.0), self.settings.watch.weather_cond.label(), false, false, inp) {
            self.settings.watch.weather_cond = self.settings.watch.weather_cond.next();
        }
        if draw_btn(cv, p, Rect::new(c3.x + 18.0, c3.y + 190.0, c3.w - 36.0, 34.0), "Push Manual Override", false, false, inp) {
            self.commit_edit();
            return UiAction::Watch(WatchCmd::PushWeather {
                city: self.settings.watch.weather_city.clone(),
                temp_c: self.settings.watch.weather_temp_c,
                icon: self.settings.watch.weather_cond.icon_code(),
            });
        }
        let winfo = cw.map_or("Live 24h hourly & 8-day forecast via Open-Meteo.", |c| {
            if c.last_weather.is_empty() { "Live 24h hourly & 8-day forecast via Open-Meteo." } else { &c.last_weather }
        });
        cv.text_clip(Font::Regular, 12.0, Rect::new(c3.x + 18.0, c3.y + 234.0, c3.w - 36.0, 24.0), p.muted, winfo, false);

        // Right Bottom: PC Media Bridge, Windows Notifications Mirror, Find-PC & Watch Locale
        let c4 = Rect::new(rx, c3.y + c3.h + 14.0, col_w, w.h - c3.h - 14.0);
        self.alerts_pc_bridge(cv, p, c4, hw, cw, inp)
    }

    fn alerts_pc_bridge(
        &mut self,
        cv: &mut Canvas,
        p: Paint,
        c4: Rect,
        hw: f32,
        cw: Option<&crate::watch::ConnectedWatch>,
        inp: InputState,
    ) -> UiAction {
        cv.surface(c4, p.panel, p.line);
        cv.text(Font::Semibold, 12.0, c4.x + 18.0, c4.y + 15.0, p.muted, "PC BRIDGE & WATCH SETTINGS");
        let wn_on = self.settings.watch.flags.has(WatchFlags::WIN_NOTIFS);
        if draw_btn(cv, p, Rect::new(c4.x + c4.w - 150.0, c4.y + 8.0, 132.0, 28.0), if wn_on { "Win Notifs · On" } else { "Win Notifs · Off" }, wn_on, false, inp) {
            self.settings.watch.flags.toggle(WatchFlags::WIN_NOTIFS);
        }
        let mb = self.settings.watch.flags.has(WatchFlags::MEDIA_BRIDGE);
        let fp = self.settings.watch.flags.has(WatchFlags::FIND_PC);
        let imp = self.settings.watch.flags.has(WatchFlags::IMPERIAL);
        if draw_btn(cv, p, Rect::new(c4.x + 18.0, c4.y + 44.0, hw, 34.0), if mb { "Media Remote · On" } else { "Media Remote · Off" }, mb, false, inp) {
            self.settings.watch.flags.toggle(WatchFlags::MEDIA_BRIDGE);
        }
        if draw_btn(cv, p, Rect::new(c4.x + 28.0 + hw, c4.y + 44.0, hw, 34.0), if fp { "Find-PC · On" } else { "Find-PC · Off" }, fp, false, inp) {
            self.settings.watch.flags.toggle(WatchFlags::FIND_PC);
        }
        if draw_btn(cv, p, Rect::new(c4.x + 18.0, c4.y + 86.0, hw, 34.0), &format!("Lang · {}", self.settings.watch.locale), false, false, inp) {
            let idx = WATCH_LOCALES.iter().position(|&l| l == self.settings.watch.locale).unwrap_or(0);
            let next = *WATCH_LOCALES.get((idx + 1) % WATCH_LOCALES.len()).unwrap_or(&"en-US");
            next.clone_into(&mut self.settings.watch.locale);
            return UiAction::Watch(WatchCmd::SetLanguage { locale: self.settings.watch.locale.clone(), imperial: imp });
        }
        if draw_btn(cv, p, Rect::new(c4.x + 28.0 + hw, c4.y + 86.0, hw, 34.0), if imp { "Units · Imperial" } else { "Units · Metric" }, false, false, inp) {
            self.settings.watch.flags.toggle(WatchFlags::IMPERIAL);
            return UiAction::Watch(WatchCmd::SetLanguage { locale: self.settings.watch.locale.clone(), imperial: !imp });
        }
        cv.fill(Rect::new(c4.x + 18.0, c4.y + 128.0, c4.w - 36.0, 1.0), p.line, 200);
        cv.text(Font::Semibold, 11.5, c4.x + 18.0, c4.y + 138.0, p.muted, "NOW PLAYING ON PC (SYNCED TO WATCH)");
        let np = cw.map_or("Idle", |c| if c.now_playing.is_empty() { "Idle" } else { &c.now_playing });
        cv.text_clip(Font::Regular, 13.0, Rect::new(c4.x + 18.0, c4.y + 156.0, c4.w - 36.0, 24.0), p.fg, np, false);
        cv.text(Font::Semibold, 11.5, c4.x + 18.0, c4.y + 188.0, p.muted, "WINDOWS NOTIFICATIONS → WATCH");
        let wn_status = if wn_on {
            cw.map_or("Waiting for Watch D3 connection…", |c| {
                if c.last_win_notif.is_empty() { "Listening for Windows toasts…" } else { &c.last_win_notif }
            })
        } else {
            "Off · enable Win Notifs above to mirror PC toasts"
        };
        cv.text_clip(Font::Regular, 13.0, Rect::new(c4.x + 18.0, c4.y + 206.0, c4.w - 36.0, 24.0), if wn_on { p.fg } else { p.muted }, wn_status, false);

        UiAction::None
    }

    // -----------------------------------------------------------------------
    // Page 3: Health, Sensors & Watch Alarms (top 4 KPIs + 2 clean columns)
    // -----------------------------------------------------------------------

    #[allow(clippy::too_many_lines, clippy::cognitive_complexity)]
    fn page_health(&mut self, cv: &mut Canvas, p: Paint, w: Rect, snap: &AppSnapshot, inp: InputState) -> UiAction {
        let cw = snap.watch.link.connected();
        let tot = cw.map_or(crate::proto::FitnessTotals::default(), |c| c.totals);
        let steps_s = tot.steps.to_string();
        let kcal_s = format!("{} kcal", tot.calories);
        let dist_s = if tot.distance_m >= 1000 { format!("{:.1} km", tot.distance_m as f32 / 1000.0) } else { format!("{} m", tot.distance_m) };
        let (l4, v4) = cw.and_then(|c| c.spo2).map_or_else(
            || ("REST HR", cw.and_then(|c| c.rest_hr).map_or_else(|| "—".into(), |r| format!("{r} bpm"))),
            |sp| ("SPO2", format!("{sp}%")),
        );
        draw_metric_tiles(cv, p, Rect::new(w.x, w.y, w.w, 72.0), &[("STEPS", &steps_s, p.fg), ("CALORIES", &kcal_s, p.fg), ("DISTANCE", &dist_s, p.fg), (l4, &v4, p.fg)]);

        let by = w.y + 86.0;
        let bh = w.h - 86.0;
        let lw = 434.0;

        // Left Card: Sensors & Goals
        let c1 = Rect::new(w.x, by, lw, bh);
        cv.surface(c1, p.panel, p.line);
        cv.text(Font::Semibold, 12.0, c1.x + 18.0, c1.y + 16.0, p.muted, "SENSORS & HEALTH GOALS");
        if draw_btn(cv, p, Rect::new(c1.x + c1.w - 118.0, c1.y + 9.0, 100.0, 28.0), "Sync Health", false, false, inp) {
            return UiAction::Watch(WatchCmd::SyncHealth);
        }
        cv.fill(Rect::new(c1.x + 16.0, c1.y + 46.0, c1.w - 32.0, 1.0), p.line, 255);

        let sensor_rows = [
            ("HRV Mode (Watch UI)", "Raw RR beats for HRV · shows \"Measuring…\" on watch", WatchFlags::HRV_RRI),
            ("Continuous HR", "24/7 automatic optical heart-rate monitoring", WatchFlags::AUTO_HR),
            ("TruSleep", "Automatic sleep stages & breathing quality tracking", WatchFlags::TRUSLEEP),
            ("Auto SpO2", "Periodic blood oxygen saturation measurement", WatchFlags::AUTO_SPO2),
        ];
        for (i, (title, desc, bit)) in sensor_rows.into_iter().enumerate() {
            let ry = c1.y + 52.0 + (i as f32) * 46.0;
            if i > 0 {
                cv.fill(Rect::new(c1.x + 18.0, ry - 3.0, c1.w - 36.0, 1.0), p.line, 160);
            }
            let on = self.settings.watch.flags.has(bit);
            cv.text_clip(Font::Semibold, 13.5, Rect::new(c1.x + 18.0, ry, c1.w - 114.0, 20.0), p.fg, title, false);
            cv.text_clip(Font::Regular, 11.5, Rect::new(c1.x + 18.0, ry + 20.0, c1.w - 114.0, 18.0), p.muted, desc, false);
            if draw_btn(cv, p, Rect::new(c1.x + c1.w - 86.0, ry + 4.0, 68.0, 30.0), if on { "On" } else { "Off" }, on, false, inp) {
                self.settings.watch.flags.toggle(bit);
            }
        }
        cv.fill(Rect::new(c1.x + 18.0, c1.y + 238.0, c1.w - 36.0, 1.0), p.line, 180);

        let hi_on = self.settings.watch.flags.has(WatchFlags::HIGH_HR);
        if draw_btn(cv, p, Rect::new(c1.x + 18.0, c1.y + 248.0, 132.0, 34.0), if hi_on { "High HR · On" } else { "High HR · Off" }, hi_on, false, inp) {
            self.settings.watch.flags.toggle(WatchFlags::HIGH_HR);
        }
        let mut hiv = f32::from(self.settings.watch.high_hr_bpm);
        if self.slider(cv, p, "hihr", Rect::new(c1.x + 160.0, c1.y + 248.0, c1.w - 178.0, 34.0), "Alert above", &format!("{} BPM", self.settings.watch.high_hr_bpm), &mut hiv, 100.0, 180.0, inp) {
            self.settings.watch.high_hr_bpm = hiv.round() as u8;
        }
        let lo_on = self.settings.watch.flags.has(WatchFlags::LOW_HR);
        if draw_btn(cv, p, Rect::new(c1.x + 18.0, c1.y + 290.0, 132.0, 34.0), if lo_on { "Low HR · On" } else { "Low HR · Off" }, lo_on, false, inp) {
            self.settings.watch.flags.toggle(WatchFlags::LOW_HR);
        }
        let mut lov = f32::from(self.settings.watch.low_hr_bpm);
        if self.slider(cv, p, "lohr", Rect::new(c1.x + 160.0, c1.y + 290.0, c1.w - 178.0, 34.0), "Alert below", &format!("{} BPM", self.settings.watch.low_hr_bpm), &mut lov, 40.0, 70.0, inp) {
            self.settings.watch.low_hr_bpm = lov.round() as u8;
        }
        let mut goal = self.settings.watch.step_goal as f32;
        if self.slider(cv, p, "goal", Rect::new(c1.x + 18.0, c1.y + 332.0, c1.w - 36.0, 34.0), "Daily step goal", &format!("{} steps", self.settings.watch.step_goal), &mut goal, 1000.0, 30_000.0, inp) {
            self.settings.watch.step_goal = ((goal / 500.0).round() as u32) * 500;
        }

        if draw_btn(cv, p, Rect::new(c1.x + 18.0, c1.y + c1.h - 54.0, c1.w - 36.0, 40.0), "Apply Sensor Settings to Watch D3", true, false, inp) {
            return UiAction::Watch(WatchCmd::ApplySensors {
                flags: self.settings.watch.flags,
                high_hr: self.settings.watch.high_hr_bpm,
                low_hr: self.settings.watch.low_hr_bpm,
                step_goal: self.settings.watch.step_goal,
            });
        }

        // Right Card: Watch Alarms (flat hairline rows — NO inner box!)
        let c2 = Rect::new(w.x + lw + 14.0, by, w.w - lw - 14.0, bh);
        cv.surface(c2, p.panel, p.line);
        cv.text(Font::Semibold, 12.0, c2.x + 18.0, c2.y + 16.0, p.muted, "WATCH ALARMS (MAX 5)");
        if draw_btn(cv, p, Rect::new(c2.x + c2.w - 208.0, c2.y + 9.0, 86.0, 28.0), "Refresh", false, false, inp) {
            self.alarms_dirty = false;
            return UiAction::Watch(WatchCmd::RefreshAlarms);
        }
        if draw_btn(cv, p, Rect::new(c2.x + c2.w - 114.0, c2.y + 9.0, 96.0, 28.0), "Save Alarms", self.alarms_dirty, false, inp) {
            // The worker is asynchronous. A stale snapshot cannot acknowledge a write.
            return UiAction::Watch(WatchCmd::SaveAlarms(self.alarms_local.clone()));
        }
        cv.fill(Rect::new(c2.x + 16.0, c2.y + 46.0, c2.w - 32.0, 1.0), p.line, 255);

        if self.alarms_local.is_empty() {
            cv.text(Font::Regular, 13.5, c2.x + 18.0, c2.y + 64.0, p.muted, "No alarms on Watch D3 · Add one below and click Save Alarms.");
        } else {
            let mut rem = None;
            for (i, a) in self.alarms_local.iter_mut().take(5).enumerate() {
                let row = Rect::new(c2.x + 18.0, c2.y + 56.0 + (i as f32) * 44.0, c2.w - 36.0, 38.0);
                if i > 0 {
                    cv.fill(Rect::new(row.x, row.y - 3.0, row.w, 1.0), p.line, 180);
                }
                if draw_btn(cv, p, Rect::new(row.x + row.w - 32.0, row.y + 4.0, 30.0, 28.0), "×", false, true, inp) {
                    rem = Some(i);
                } else if inp.clicked && row.contains(inp.mx, inp.my) {
                    a.enabled = !a.enabled;
                    self.alarms_dirty = true;
                }
                cv.dot(row.x + 8.0, row.y + 19.0, 4.0, if a.enabled { p.ok } else { p.muted });
                let fg = if a.enabled { p.fg } else { p.muted };
                cv.text_clip(Font::Semibold, 14.5, Rect::new(row.x + 22.0, row.y, 70.0, row.h), fg, &format!("{:02}:{:02}", a.hour, a.minute), false);
                cv.text_clip(Font::Regular, 13.5, Rect::new(row.x + 96.0, row.y, row.w - 220.0, row.h), fg, if a.name.is_empty() { "Alarm" } else { &a.name }, false);
                cv.text_clip(Font::Regular, 12.5, Rect::new(row.x + row.w - 118.0, row.y, 76.0, row.h), p.muted, repeat_label(a.repeat), false);
            }
            if let Some(i) = rem {
                self.alarms_local.remove(i);
                for (j,a) in self.alarms_local.iter_mut().enumerate(){a.index=(j+1)as u8;}
                self.alarms_dirty = true;
            }
        }

        let ay = c2.y + c2.h - 54.0;
        let at = self.alarm_time.clone();
        let al = self.alarm_label.clone();
        self.input(cv, p, EditField::AlarmTime, Rect::new(c2.x + 18.0, ay, 82.0, 38.0), &at, "08:00", inp);
        self.input(cv, p, EditField::AlarmLabel, Rect::new(c2.x + 108.0, ay, c2.w - 306.0, 38.0), &al, "Alarm label", inp);
        if draw_btn(cv, p, Rect::new(c2.x + c2.w - 190.0, ay, 82.0, 38.0), repeat_label(self.alarm_repeat), false, false, inp) {
            self.alarm_repeat = match self.alarm_repeat { 0x1F => 0x7F, 0x7F => 0x60, 0x60 => 0x00, _ => 0x1F };
        }
        if draw_btn(cv, p, Rect::new(c2.x + c2.w - 100.0, ay, 82.0, 38.0), "+ Add", false, false, inp) {
            self.commit_edit();
            if self.alarms_local.len() < 5 {
                let (h, m) = parse_hm(&self.alarm_time);
                self.alarms_local.push(WatchAlarm {
                    index: (self.alarms_local.len() + 1) as u8,
                    enabled: true,
                    hour: h,
                    minute: m,
                    repeat: self.alarm_repeat,
                    name: self.alarm_label.trim().to_owned(),
                });
                self.alarms_dirty = true;
                self.set_info("Alarm added · click Save Alarms to sync to Watch D3.");
            }
        }

        UiAction::None
    }

    // -----------------------------------------------------------------------
    // Page 4: Screen Studio — Custom Watch D3 Screen Constructor
    // -----------------------------------------------------------------------

    fn studio_preset_bar(&mut self, cv: &mut Canvas, p: Paint, r: Rect, inp: InputState) {
        let count = self.presets.len().max(1);
        if draw_btn(cv, p, Rect::new(r.x, r.y, 26.0, r.h), "<", false, false, inp) {
            self.commit_edit();
            self.preset_idx = (self.preset_idx + count - 1) % count;
            if let Some(d) = self.presets.get(self.preset_idx).cloned() {
                self.studio = d;
                self.studio_preview.0 = 0;
            }
        }
        let name_val = self.studio.name.clone();
        self.input(cv, p, EditField::ScreenName, Rect::new(r.x + 30.0, r.y, 142.0, r.h), &name_val, "Screen name", inp);
        if draw_btn(cv, p, Rect::new(r.x + 176.0, r.y, 26.0, r.h), ">", false, false, inp) {
            self.commit_edit();
            self.preset_idx = (self.preset_idx + 1) % count;
            if let Some(d) = self.presets.get(self.preset_idx).cloned() {
                self.studio = d;
                self.studio_preview.0 = 0;
            }
        }
        if draw_btn(cv, p, Rect::new(r.x + 208.0, r.y, 52.0, r.h), "Save", false, false, inp) {
            self.commit_edit();
            if self.studio.name.trim().is_empty() {
                self.studio.name = format!("Screen #{}", self.preset_idx + 1);
            }
            if let Some(slot) = self.presets.get_mut(self.preset_idx) {
                *slot = self.studio.clone();
            } else {
                self.presets.push(self.studio.clone());
                self.preset_idx = self.presets.len().saturating_sub(1);
            }
            if let Err(e) = studio::save_presets(&self.presets) {
                self.set_err(format!("Preset save failed: {e}"));
            } else {
                self.set_ok(format!("Saved preset '{}'.", self.studio.name));
            }
        }
        if draw_btn(cv, p, Rect::new(r.x + 264.0, r.y, 26.0, r.h), "+", false, false, inp) {
            self.commit_edit();
            let mut copy = self.studio.clone();
            copy.name = format!("Custom #{}", self.presets.len() + 1);
            self.presets.push(copy.clone());
            self.preset_idx = self.presets.len().saturating_sub(1);
            self.studio = copy;
            let _ = studio::save_presets(&self.presets);
            self.set_ok(format!("Created preset '{}'.", self.studio.name));
        }
        let can_del = self.presets.len() > 1;
        if draw_btn(cv, p, Rect::new(r.x + 294.0, r.y, 26.0, r.h), "×", false, can_del, inp) && can_del {
            self.commit_edit();
            if self.preset_idx < self.presets.len() {
                self.presets.remove(self.preset_idx);
            }
            self.preset_idx = self.preset_idx.min(self.presets.len().saturating_sub(1));
            if let Some(d) = self.presets.get(self.preset_idx).cloned() {
                self.studio = d;
                self.studio_preview.0 = 0;
            }
            let _ = studio::save_presets(&self.presets);
            self.set_info("Removed screen preset.");
        }
    }

    fn draw_studio_clock_and_corners(&mut self, cv: &mut Canvas, p: Paint, prev_r: Rect, inp: InputState) -> bool {
        let lay = self.studio.layout.normalized();
        let clk_col = self.studio.clock_rgb();
        let font = match lay.font {
            3 | 4 | 6 | 7 => Font::Brand,
            _ => Font::Semibold,
        };
        let sz = match lay.size {
            1 => 30.0,
            2 => 38.0,
            _ => 46.0,
        };

        let draw_sh = |cv: &mut Canvas, f: Font, s: f32, r: Rect, txt: &str| {
            cv.text_clip(f, s, Rect::new(r.x + 1.5, r.y + 1.5, r.w, r.h), 0x00_0000, txt, true);
            cv.text_clip(f, s, r, clk_col, txt, true);
        };

        match lay.style {
            1 | 8 | 9 => {
                let x = if lay.pos == 4 { prev_r.x + prev_r.w - 86.0 } else { prev_r.x + 12.0 };
                let cy = prev_r.y + prev_r.h * 0.5;
                let step = sz * 0.96;
                draw_sh(cv, font, sz, Rect::new(x, cy - step, 74.0, step), "08");
                draw_sh(cv, font, sz, Rect::new(x, cy + 2.0, 74.0, step), "00");
            }
            3 | 4 => {
                let w_box = 112.0;
                let h_box = if lay.style == 4 { sz * 1.75 } else { sz + 8.0 };
                let x = if matches!(lay.pos, 7 | 9) { prev_r.x + prev_r.w - w_box - 10.0 } else { prev_r.x + 10.0 };
                let y = if matches!(lay.pos, 8 | 9) { prev_r.y + prev_r.h - h_box - 38.0 } else { prev_r.y + 38.0 };
                if lay.style == 4 {
                    let half = h_box * 0.5;
                    draw_sh(cv, font, sz * 0.88, Rect::new(x, y, w_box, half), "08");
                    draw_sh(cv, font, sz * 0.88, Rect::new(x, y + half - 2.0, w_box, half), "00");
                } else {
                    draw_sh(cv, font, sz * 0.84, Rect::new(x, y, w_box, h_box), "08:00");
                }
            }
            _ => {
                let h_box = sz + 10.0;
                let y = if lay.pos == 2 { prev_r.y + prev_r.h - h_box - 42.0 } else { prev_r.y + 42.0 };
                let txt = match lay.style {
                    5 => "08 : 00",
                    10 => "08·00",
                    _ => "08:00",
                };
                draw_sh(cv, font, sz, Rect::new(prev_r.x + 8.0, y, prev_r.w - 16.0, h_box), txt);
            }
        }

        // 4 clickable Watch D3 corner complication zones (TL, TR, BL, BR)
        let cw = 96.0;
        let ch = 26.0;
        let corners = [
            (Rect::new(prev_r.x + 8.0, prev_r.y + 8.0, cw, ch), "TL"),
            (Rect::new(prev_r.x + prev_r.w - cw - 8.0, prev_r.y + 8.0, cw, ch), "TR"),
            (Rect::new(prev_r.x + 8.0, prev_r.y + prev_r.h - ch - 8.0, cw, ch), "BL"),
            (Rect::new(prev_r.x + prev_r.w - cw - 8.0, prev_r.y + prev_r.h - ch - 8.0, cw, ch), "BR"),
        ];
        let mut hit_corner = false;
        for (i, &(cr, tag)) in corners.iter().enumerate() {
            let hov = cr.contains(inp.mx, inp.my);
            let active = self.studio_tab == StudioTab::Widgets && self.studio_corner == i;
            if hov && (inp.pressed || inp.clicked) {
                hit_corner = true;
            }
            if hov && inp.clicked {
                self.studio_corner = i;
                self.studio_tab = StudioTab::Widgets;
            }
            let wdg = lay.widgets.get(i).copied().unwrap_or(GalleryWidget::None);
            let txt = wdg.preview();
            if active || hov {
                cv.fill(cr, p.accent, if active { 46 } else { 26 });
                cv.border(cr, p.accent);
            }
            if !txt.is_empty() {
                cv.text_clip(Font::Semibold, 12.0, Rect::new(cr.x + 1.0, cr.y + 1.0, cr.w, cr.h), 0x00_0000, txt, true);
                cv.text_clip(Font::Semibold, 12.0, cr, 0xF5_F7FA, txt, true);
            } else if active || hov || self.studio_tab == StudioTab::Widgets {
                cv.text_clip(Font::Semibold, 10.5, cr, p.muted, &format!("+ {tag}"), true);
            }
        }
        hit_corner
    }

    #[allow(clippy::too_many_lines)]
    fn draw_studio_stage(
        &mut self,
        cv: &mut Canvas,
        p: Paint,
        c1: Rect,
        cw: Option<&crate::watch::ConnectedWatch>,
        inp: InputState,
    ) -> UiAction {
        cv.surface(c1, p.panel, p.line);

        // Mode selector: Photo Screen (2183837713) vs Video Screen (2183837673)
        let mw = (c1.w - 44.0) * 0.5;
        if draw_btn(cv, p, Rect::new(c1.x + 18.0, c1.y + 12.0, mw, 30.0), "Photo Screen", self.studio.mode == ScreenMode::Photo, false, inp) {
            self.studio.mode = ScreenMode::Photo;
            if self.studio.bg_kind == BgKind::Video {
                self.studio.bg_kind = BgKind::StudioGrid;
                self.studio_preview.0 = 0;
            }
        }
        if draw_btn(cv, p, Rect::new(c1.x + 26.0 + mw, c1.y + 12.0, mw, 30.0), "Video Screen", self.studio.mode == ScreenMode::Video, false, inp) {
            self.studio.mode = ScreenMode::Video;
            if !self.studio.bg_path.is_empty() {
                self.studio.bg_kind = BgKind::Video;
                self.studio_preview.0 = 0;
            }
        }

        // Preset selector + rename + save/new/delete
        self.studio_preset_bar(cv, p, Rect::new(c1.x + 18.0, c1.y + 50.0, c1.w - 36.0, 28.0), inp);

        // Centered 238×280 (exact 408:480) Watch D3 WYSIWYG stage + subtle side crown accent
        let prev_r = Rect::new(c1.x + (c1.w - 238.0) * 0.5, c1.y + 88.0, 238.0, 280.0);
        self.ensure_studio_preview(inp.now);
        cv.blit_bgra(prev_r, 238, 280, &self.studio_preview.2);
        let hit_corner = self.draw_studio_clock_and_corners(cv, p, prev_r, inp);

        // Interactive crop pan & scroll zoom for Photo/Video backgrounds
        if !hit_corner && matches!(self.studio.bg_kind, BgKind::Image | BgKind::Video) {
            if prev_r.contains(inp.mx, inp.my) && inp.wheel.abs() > 0.1 {
                self.studio.crop.zoom = (self.studio.crop.zoom + inp.wheel * 0.15).clamp(1.0, 3.0);
            }
            if inp.pressed && prev_r.contains(inp.mx, inp.my) && self.drag_slider.is_none() {
                self.drag_crop = Some((inp.mx, inp.my, self.studio.crop.pan_x, self.studio.crop.pan_y));
            }
            if inp.down
                && let Some((sx, sy, px0, py0)) = self.drag_crop
            {
                let sens = 2.0 / prev_r.w.max(1.0);
                self.studio.crop.pan_x = (px0 - (inp.mx - sx) * sens).clamp(-1.0, 1.0);
                self.studio.crop.pan_y = (py0 - (inp.my - sy) * sens).clamp(-1.0, 1.0);
            }
        }

        // Crisp 0px studio bezel frame + hardware side crown ticks
        cv.border(prev_r, if self.drag_crop.is_some() { p.accent } else { p.edge });
        cv.fill(Rect::new(prev_r.x + prev_r.w + 1.0, prev_r.y + 72.0, 4.0, 40.0), p.edge, 255);
        cv.fill(Rect::new(prev_r.x + prev_r.w + 1.0, prev_r.y + 170.0, 3.0, 28.0), p.line, 255);

        let hint = if matches!(self.studio.bg_kind, BgKind::Image | BgKind::Video) {
            "408×480 · Drag/scroll crop · Click corners for widgets"
        } else {
            "408×480 live preview · Click any corner to assign widget"
        };
        cv.text_clip(Font::Regular, 11.5, Rect::new(c1.x + 12.0, c1.y + 372.0, c1.w - 24.0, 18.0), p.muted, hint, true);
        cv.fill(Rect::new(c1.x + 18.0, c1.y + 396.0, c1.w - 36.0, 1.0), p.line, 255);

        // Primary Push CTA / Cancel
        let running = cw.and_then(|c| match &c.transfer {
            TransferState::Running { label, pct } => Some((label.as_str(), *pct)),
            TransferState::Idle => None,
        });
        let py = c1.y + 406.0;
        if let Some((label, pct)) = running {
            if draw_btn(cv, p, Rect::new(c1.x + 18.0, py, c1.w - 36.0, 38.0), &format!("Cancel ({label} {pct}%)"), false, true, inp) {
                return UiAction::Watch(WatchCmd::CancelTransfer);
            }
        } else {
            let cta = match self.studio.mode {
                ScreenMode::Photo => "Push Photo Screen to Watch D3",
                ScreenMode::Video => "Push Video Screen to Watch D3",
            };
            if draw_btn(cv, p, Rect::new(c1.x + 18.0, py, c1.w - 36.0, 38.0), cta, true, false, inp) {
                self.commit_edit();
                return match self.studio.mode {
                    ScreenMode::Photo => UiAction::Watch(WatchCmd::PushStudioPhoto(Box::new(self.studio.clone()))),
                    ScreenMode::Video => {
                        if self.studio.bg_path.is_empty() {
                            self.studio_tab = StudioTab::Bg;
                            self.set_err("Choose a video (.mp4 / .gif / .webm) in Background first.");
                            UiAction::None
                        } else {
                            UiAction::Watch(WatchCmd::PushStudioVideo(Box::new(self.studio.clone())))
                        }
                    }
                };
            }
        }

        // Instant <1s layout sync + Load from Watch
        let qy = c1.y + 452.0;
        let qw = (c1.w - 44.0) * 0.5;
        if draw_btn(cv, p, Rect::new(c1.x + 18.0, qy, qw, 34.0), "Apply Layout (<1s)", false, false, inp) {
            self.commit_edit();
            return UiAction::Watch(WatchCmd::ApplyStudioLayout {
                is_video: self.studio.mode == ScreenMode::Video,
                layout: Box::new(self.studio.layout.normalized()),
            });
        }
        if draw_btn(cv, p, Rect::new(c1.x + 26.0 + qw, qy, qw, 34.0), "Load from Watch", false, false, inp) {
            if let Some(w) = cw {
                self.studio.layout = match self.studio.mode {
                    ScreenMode::Photo => w.gallery_layout.normalized(),
                    ScreenMode::Video => w.video_layout.normalized(),
                };
                self.set_ok("Loaded active clock & 4-widget layout from Watch D3.");
            } else {
                self.set_err("Connect Watch D3 first to load its live layout.");
            }
        }

        // Slot summary + quick jump to Faces manager
        let sy = c1.y + 494.0;
        let slot_txt = match self.studio.mode {
            ScreenMode::Photo => {
                let n = cw.map_or(0, |c| c.gallery_photos.len());
                let m = cw.map_or(20, |c| c.gallery_max.max(1));
                format!("Photo {n}/{m} · {}", WatchFaceLayout::style_name(self.studio.layout.style))
            }
            ScreenMode::Video => {
                let n = cw.map_or(0, |c| c.gallery_videos.iter().filter(|v| v.is_custom()).count());
                let m = cw.map_or(11, |c| c.video_max.max(1));
                format!("Video {n}/{m} · {}", WatchFaceLayout::style_name(self.studio.layout.style))
            }
        };
        cv.text_clip(Font::Regular, 12.5, Rect::new(c1.x + 18.0, sy, c1.w - 148.0, 32.0), p.muted, &slot_txt, false);
        if draw_btn(cv, p, Rect::new(c1.x + c1.w - 122.0, sy, 104.0, 32.0), "Manage Slots", false, false, inp) {
            self.face_tab = if self.studio.mode == ScreenMode::Video { FaceTab::Video } else { FaceTab::Photo };
            self.page = Page::Faces;
        }

        UiAction::None
    }

    fn draw_studio_bg_tab(&mut self, cv: &mut Canvas, p: Paint, r: Rect, inp: InputState) -> UiAction {
        cv.text(Font::Semibold, 11.5, r.x, r.y, p.muted, "BACKDROP SOURCE");
        let bw = (r.w - 16.0) / 3.0;
        let is_proc = !matches!(self.studio.bg_kind, BgKind::Image | BgKind::Video);
        if draw_btn(cv, p, Rect::new(r.x, r.y + 22.0, bw, 34.0), "Photo / GIF…", self.studio.bg_kind == BgKind::Image, false, inp) {
            return UiAction::PickStudioImage;
        }
        if draw_btn(cv, p, Rect::new(r.x + bw + 8.0, r.y + 22.0, bw, 34.0), "Video / GIF…", self.studio.bg_kind == BgKind::Video, false, inp) {
            return UiAction::PickStudioVideo;
        }
        if draw_btn(cv, p, Rect::new(r.x + (bw + 8.0) * 2.0, r.y + 22.0, bw, 34.0), "Procedural", is_proc, false, inp) && !is_proc {
            self.studio.mode = ScreenMode::Photo;
            self.studio.bg_kind = BgKind::StudioGrid;
            self.studio_preview.0 = 0;
        }

        if is_proc {
            cv.text(Font::Semibold, 11.5, r.x, r.y + 72.0, p.muted, "PROCEDURAL PATTERN (7 GENERATORS)");
            let gw = (r.w - 24.0) * 0.25;
            for (i, &kind) in BgKind::PROCEDURAL.iter().enumerate() {
                let col = (i % 4) as f32;
                let row = (i / 4) as f32;
                let br = Rect::new(r.x + col * (gw + 8.0), r.y + 94.0 + row * 40.0, gw, 32.0);
                if draw_btn(cv, p, br, kind.label(), self.studio.bg_kind == kind, false, inp) {
                    self.studio.mode = ScreenMode::Photo;
                    self.studio.bg_kind = kind;
                }
            }
            cv.text(Font::Semibold, 11.5, r.x, r.y + 188.0, p.muted, "PRIMARY COLOR (BASE / TOP)");
            if let Some(c) = draw_color_swatches(cv, p, Rect::new(r.x, r.y + 210.0, r.w, 30.0), self.studio.bg_color_a, inp) {
                self.studio.bg_color_a = c;
            }
            cv.text(Font::Semibold, 11.5, r.x, r.y + 256.0, p.muted, "ACCENT / SECONDARY COLOR");
            if let Some(c) = draw_color_swatches(cv, p, Rect::new(r.x, r.y + 278.0, r.w, 30.0), self.studio.bg_color_b, inp) {
                self.studio.bg_color_b = c;
            }
            cv.text(Font::Semibold, 11.5, r.x, r.y + 324.0, p.muted, "CONTRAST SCRIM (DARKEN FOR CLOCK READABILITY)");
            let mut dim = f32::from(self.studio.bg_dim);
            if self.slider(cv, p, "st_dim", Rect::new(r.x, r.y + 346.0, r.w, 32.0), "Backdrop dim", &format!("{}%", dim.round() as u8), &mut dim, 0.0, 85.0, inp) {
                self.studio.bg_dim = dim.round() as u8;
            }
            cv.text_clip(Font::Regular, 12.5, Rect::new(r.x, r.y + 394.0, r.w, 24.0), p.muted, "Renders at native 408×480 · Combine with HUD frames, text & stickers in Layers.", false);
        } else {
            let fname = if self.studio.bg_path.is_empty() {
                "No media selected yet · click Choose Photo or Choose Video above.".to_owned()
            } else {
                let base = std::path::Path::new(&self.studio.bg_path).file_name().map_or_else(|| self.studio.bg_path.clone(), |s| s.to_string_lossy().into_owned());
                format!("Media: {base}")
            };
            cv.text(Font::Semibold, 11.5, r.x, r.y + 72.0, p.muted, "MEDIA FRAMING & SCRIM");
            cv.text_clip(Font::Semibold, 13.0, Rect::new(r.x, r.y + 94.0, r.w - 110.0, 30.0), p.fg, &fname, false);
            if draw_btn(cv, p, Rect::new(r.x + r.w - 102.0, r.y + 94.0, 102.0, 30.0), "Reset Crop", false, false, inp) {
                self.studio.crop = CropSpec::default();
            }
            let mut z = self.studio.crop.zoom;
            if self.slider(cv, p, "st_zoom", Rect::new(r.x, r.y + 136.0, r.w, 32.0), "Zoom (or scroll preview)", &format!("{z:.2}×"), &mut z, 1.0, 3.0, inp) {
                self.studio.crop.zoom = z;
            }
            let mut px = self.studio.crop.pan_x;
            if self.slider(cv, p, "st_panx", Rect::new(r.x, r.y + 178.0, r.w, 32.0), "Horizontal pan", &format!("{:+.0}%", px * 100.0), &mut px, -1.0, 1.0, inp) {
                self.studio.crop.pan_x = px;
            }
            let mut py = self.studio.crop.pan_y;
            if self.slider(cv, p, "st_pany", Rect::new(r.x, r.y + 220.0, r.w, 32.0), "Vertical pan", &format!("{:+.0}%", py * 100.0), &mut py, -1.0, 1.0, inp) {
                self.studio.crop.pan_y = py;
            }
            let mut dim = f32::from(self.studio.bg_dim);
            if self.slider(cv, p, "st_dim2", Rect::new(r.x, r.y + 262.0, r.w, 32.0), "Darken scrim", &format!("{}%", dim.round() as u8), &mut dim, 0.0, 85.0, inp) {
                self.studio.bg_dim = dim.round() as u8;
            }
            if self.studio.mode == ScreenMode::Video {
                cv.text(Font::Semibold, 11.5, r.x, r.y + 312.0, p.muted, "VIDEO CLIP DURATION (30 FPS H.264)");
                let dw = (r.w - 24.0) * 0.25;
                for (i, &secs) in [3u8, 4, 6, 8].iter().enumerate() {
                    let dr = Rect::new(r.x + (i as f32) * (dw + 8.0), r.y + 334.0, dw, 32.0);
                    if draw_btn(cv, p, dr, &format!("{secs} sec"), self.studio.clip_secs == secs, false, inp) {
                        self.studio.clip_secs = secs;
                    }
                }
                cv.text_clip(Font::Regular, 12.5, Rect::new(r.x, r.y + 382.0, r.w, 24.0), p.muted, "HUD frames, custom text & PNG stickers bake directly onto your Watch D3 video.", false);
            } else {
                cv.text_clip(Font::Regular, 12.5, Rect::new(r.x, r.y + 316.0, r.w, 24.0), p.muted, "Drag on watch preview to frame · Switch to Video Screen for animated MP4/GIF.", false);
            }
        }
        UiAction::None
    }

    fn draw_studio_clock_tab(&mut self, cv: &mut Canvas, p: Paint, r: Rect, inp: InputState) {
        cv.text(Font::Semibold, 11.5, r.x, r.y, p.muted, "CLOCK STYLE (10 OFFICIAL WATCH D3 STYLES)");
        let sw = (r.w - 32.0) / 5.0;
        for style in 1u8..=10 {
            let idx = usize::from(style - 1);
            let col = (idx % 5) as f32;
            let row = (idx / 5) as f32;
            let br = Rect::new(r.x + col * (sw + 8.0), r.y + 22.0 + row * 38.0, sw, 30.0);
            if draw_btn(cv, p, br, WatchFaceLayout::style_name(style), self.studio.layout.style == style, false, inp) {
                self.studio.layout.style = style;
                self.studio.layout = self.studio.layout.normalized();
            }
        }

        cv.text(Font::Semibold, 11.5, r.x, r.y + 106.0, p.muted, "NATIVE WATCH FONT (1–8)");
        let fw = (r.w - 42.0) / 8.0;
        for f in 1u8..=8 {
            let fr = Rect::new(r.x + f32::from(f - 1) * (fw + 6.0), r.y + 128.0, fw, 30.0);
            if draw_btn(cv, p, fr, &format!("Font {f}"), self.studio.layout.font == f, false, inp) {
                self.studio.layout.font = f;
            }
        }

        let left_w = 236.0;
        let right_x = r.x + left_w + 18.0;
        let right_w = r.w - left_w - 18.0;
        cv.text(Font::Semibold, 11.5, r.x, r.y + 174.0, p.muted, "CLOCK SIZE");
        cv.text(Font::Semibold, 11.5, right_x, r.y + 174.0, p.muted, "CLOCK POSITION");

        let valid_sizes = WatchFaceLayout::valid_sizes(self.studio.layout.style);
        let sz_w = (left_w - 8.0 * (valid_sizes.len().saturating_sub(1) as f32)) / (valid_sizes.len().max(1) as f32);
        for (i, &sz) in valid_sizes.iter().enumerate() {
            let lbl = match sz { 1 => "Small", 2 => "Medium", _ => "Large" };
            let sr = Rect::new(r.x + (i as f32) * (sz_w + 8.0), r.y + 196.0, sz_w, 32.0);
            if draw_btn(cv, p, sr, lbl, self.studio.layout.size == sz, false, inp) {
                self.studio.layout.size = sz;
            }
        }

        let valid_pos = WatchFaceLayout::valid_positions(self.studio.layout.style);
        let pos_w = (right_w - 8.0 * (valid_pos.len().saturating_sub(1) as f32)) / (valid_pos.len().max(1) as f32);
        for (i, &pos) in valid_pos.iter().enumerate() {
            let pr = Rect::new(right_x + (i as f32) * (pos_w + 8.0), r.y + 196.0, pos_w, 32.0);
            if draw_btn(cv, p, pr, WatchFaceLayout::pos_name(pos), self.studio.layout.pos == pos, false, inp) {
                self.studio.layout.pos = pos;
            }
        }

        cv.text(Font::Semibold, 11.5, r.x, r.y + 244.0, p.muted, "CLOCK COLOR (#FFRRGGBB)");
        let rgb = self.studio.clock_rgb();
        if let Some(c) = draw_color_swatches(cv, p, Rect::new(r.x, r.y + 266.0, r.w, 30.0), rgb, inp) {
            self.studio.set_clock_rgb(c);
        }
        let hex_str = format!("#{rgb:06X}");
        self.input(cv, p, EditField::ClockHex, Rect::new(r.x, r.y + 306.0, 146.0, 34.0), &hex_str, "#FFFFFF", inp);
        cv.surface(Rect::new(r.x + 154.0, r.y + 306.0, 42.0, 34.0), rgb, p.line);
        if draw_btn(cv, p, Rect::new(r.x + 204.0, r.y + 306.0, 112.0, 34.0), "Reset White", false, false, inp) {
            self.studio.set_clock_rgb(0xFF_FFFF);
        }

        cv.text(Font::Semibold, 11.5, r.x, r.y + 356.0, p.muted, "WRIST GESTURE");
        let w_on = self.studio.layout.wrist_switch;
        if draw_btn(cv, p, Rect::new(r.x, r.y + 378.0, 240.0, 34.0), if w_on { "Wrist-Raise Switch · On" } else { "Wrist-Raise Switch · Off" }, w_on, false, inp) {
            self.studio.layout.wrist_switch = !w_on;
        }
        cv.text_clip(Font::Regular, 12.5, Rect::new(r.x + 254.0, r.y + 378.0, r.w - 254.0, 34.0), p.muted, "Apply Layout (<1s) syncs clock & widgets live.", false);
    }

    fn draw_studio_widgets_tab(&mut self, cv: &mut Canvas, p: Paint, r: Rect, inp: InputState) {
        cv.text(Font::Semibold, 11.5, r.x, r.y, p.muted, "CORNER SLOT (OR CLICK DIRECTLY ON WATCH PREVIEW)");
        let cw = (r.w - 24.0) * 0.25;
        let corner_short = ["TL", "TR", "BL", "BR"];
        let corner_full = ["TOP-LEFT (C1)", "TOP-RIGHT (C2)", "BOTTOM-LEFT (C3)", "BOTTOM-RIGHT (C4)"];
        for (i, &tag) in corner_short.iter().enumerate() {
            let cur = self.studio.layout.widgets.get(i).copied().unwrap_or(GalleryWidget::None);
            let cr = Rect::new(r.x + (i as f32) * (cw + 8.0), r.y + 22.0, cw, 36.0);
            if draw_btn(cv, p, cr, &format!("{tag} · {}", cur.short_label()), self.studio_corner == i, false, inp) {
                self.studio_corner = i;
            }
        }

        let cname = corner_full.get(self.studio_corner).copied().unwrap_or("CORNER");
        cv.text(Font::Semibold, 11.5, r.x, r.y + 74.0, p.muted, &format!("HARDWARE COMPLICATION FOR {cname}"));
        let active_w = self.studio.layout.widgets.get(self.studio_corner).copied().unwrap_or(GalleryWidget::None);
        for (i, &wdg) in GalleryWidget::ALL.iter().enumerate() {
            let col = (i % 4) as f32;
            let row = (i / 4) as f32;
            let wr = Rect::new(r.x + col * (cw + 8.0), r.y + 96.0 + row * 40.0, cw, 32.0);
            if draw_btn(cv, p, wr, wdg.short_label(), active_w == wdg, false, inp)
                && let Some(slot) = self.studio.layout.widgets.get_mut(self.studio_corner)
            {
                *slot = wdg;
            }
        }

        cv.text(Font::Semibold, 11.5, r.x, r.y + 232.0, p.muted, "ONE-CLICK 4-CORNER PRESETS");
        let presets: [(&str, [GalleryWidget; 4]); 4] = [
            ("Health Quad", [GalleryWidget::HeartRate, GalleryWidget::Battery, GalleryWidget::Steps, GalleryWidget::Weather]),
            ("Vitals Pro", [GalleryWidget::HeartRate, GalleryWidget::SpO2, GalleryWidget::BloodPressure, GalleryWidget::Stress]),
            ("Clean Minimal", [GalleryWidget::Date, GalleryWidget::Battery, GalleryWidget::None, GalleryWidget::None]),
            ("Clear All", [GalleryWidget::None; 4]),
        ];
        for (i, &(lbl, arr)) in presets.iter().enumerate() {
            let pr = Rect::new(r.x + (i as f32) * (cw + 8.0), r.y + 254.0, cw, 34.0);
            if draw_btn(cv, p, pr, lbl, self.studio.layout.widgets == arr, false, inp) {
                self.studio.layout.widgets = arr;
            }
        }

        // Clean 2×2 flat readout (hairline rules only — zero boxes-in-boxes)
        cv.fill(Rect::new(r.x, r.y + 306.0, r.w, 1.0), p.line, 255);
        cv.text(Font::Semibold, 11.5, r.x, r.y + 318.0, p.muted, "ACTIVE WATCH D3 CORNER MAP");
        let half_w = (r.w - 16.0) * 0.5;
        for (i, &tag) in corner_full.iter().enumerate() {
            let col = (i % 2) as f32;
            let row = (i / 2) as f32;
            let rx = r.x + col * (half_w + 16.0);
            let ry = r.y + 342.0 + row * 38.0;
            let wdg = self.studio.layout.widgets.get(i).copied().unwrap_or(GalleryWidget::None);
            let preview = if wdg == GalleryWidget::None { "Empty" } else { wdg.preview() };
            cv.text(Font::Semibold, 11.5, rx, ry, if self.studio_corner == i { p.accent } else { p.muted }, tag);
            cv.text_clip(Font::Semibold, 13.5, Rect::new(rx, ry + 15.0, half_w, 20.0), p.fg, &format!("{}  ·  {preview}", wdg.short_label()), false);
        }
        cv.text_clip(Font::Regular, 12.0, Rect::new(r.x, r.y + 426.0, r.w, 20.0), p.muted, "Real Watch D3 hardware widgets · Apply Layout (<1s) updates all 4 corners live.", false);
    }

    fn draw_studio_layers_tab(&mut self, cv: &mut Canvas, p: Paint, r: Rect, inp: InputState) -> UiAction {
        // 1. Baked HUD Frame
        cv.text(Font::Semibold, 11.5, r.x, r.y, p.muted, "HUD FRAME OVERLAY (BAKED AT 408×480)");
        let fw = (r.w - 30.0) / 6.0;
        let frame_short = ["None", "Hairline", "Brackets", "Reticle", "Scrim", "Split"];
        for (i, &fk) in FrameKind::ALL.iter().enumerate() {
            let lbl = frame_short.get(i).copied().unwrap_or(fk.label());
            let fr = Rect::new(r.x + (i as f32) * (fw + 6.0), r.y + 20.0, fw, 30.0);
            if draw_btn(cv, p, fr, lbl, self.studio.frame_kind == fk, false, inp) {
                self.studio.frame_kind = fk;
            }
        }
        if let Some(c) = draw_color_swatches(cv, p, Rect::new(r.x, r.y + 58.0, r.w, 24.0), self.studio.frame_color, inp) {
            self.studio.frame_color = c;
        }

        cv.fill(Rect::new(r.x, r.y + 94.0, r.w, 1.0), p.line, 255);

        // 2. Custom Cyrillic/Latin Text / Watermark Layer
        cv.text(Font::Semibold, 11.5, r.x, r.y + 106.0, p.muted, "CUSTOM TEXT / WATERMARK (CYRILLIC & LATIN)");
        let txt_val = self.studio.text.text.clone();
        self.input(cv, p, EditField::StudioText, Rect::new(r.x, r.y + 128.0, 242.0, 34.0), &txt_val, "Type badge / title…", inp);
        let brand = self.studio.text.brand_font;
        if draw_btn(cv, p, Rect::new(r.x + 250.0, r.y + 128.0, 126.0, 34.0), if brand { "Font · Brand" } else { "Font · Clean" }, brand, false, inp) {
            self.studio.text.brand_font = !brand;
        }
        let sh = self.studio.text.shadow;
        if draw_btn(cv, p, Rect::new(r.x + 384.0, r.y + 128.0, 108.0, 34.0), if sh { "Shadow · On" } else { "Shadow · Off" }, sh, false, inp) {
            self.studio.text.shadow = !sh;
        }
        if draw_btn(cv, p, Rect::new(r.x + 500.0, r.y + 128.0, 38.0, 34.0), "×", false, !self.studio.text.text.is_empty(), inp) {
            self.studio.text.text.clear();
        }
        if let Some(c) = draw_color_swatches(cv, p, Rect::new(r.x, r.y + 170.0, r.w, 24.0), self.studio.text.color, inp) {
            self.studio.text.color = c;
        }
        let sw3 = (r.w - 16.0) / 3.0;
        let mut tsz = f32::from(self.studio.text.size);
        if self.slider(cv, p, "st_tsz", Rect::new(r.x, r.y + 204.0, sw3, 30.0), "Size", &format!("{}px", tsz.round() as u16), &mut tsz, 14.0, 48.0, inp) {
            self.studio.text.size = tsz.round() as u16;
        }
        let mut tx = f32::from(self.studio.text.x_pct);
        if self.slider(cv, p, "st_tx", Rect::new(r.x + sw3 + 8.0, r.y + 204.0, sw3, 30.0), "Pos X", &format!("{:+}%", tx.round() as i8), &mut tx, -80.0, 80.0, inp) {
            self.studio.text.x_pct = tx.round() as i8;
        }
        let mut ty = f32::from(self.studio.text.y_pct);
        if self.slider(cv, p, "st_ty", Rect::new(r.x + (sw3 + 8.0) * 2.0, r.y + 204.0, sw3, 30.0), "Pos Y", &format!("{:+}%", ty.round() as i8), &mut ty, -80.0, 80.0, inp) {
            self.studio.text.y_pct = ty.round() as i8;
        }

        cv.fill(Rect::new(r.x, r.y + 248.0, r.w, 1.0), p.line, 255);

        // 3. Alpha PNG Sticker / Logo Layer
        cv.text(Font::Semibold, 11.5, r.x, r.y + 260.0, p.muted, "ALPHA PNG STICKER / LOGO LAYER");
        if draw_btn(cv, p, Rect::new(r.x, r.y + 282.0, 176.0, 34.0), "Choose PNG Sticker…", !self.studio.sticker.path.is_empty(), false, inp) {
            return UiAction::PickStudioSticker;
        }
        if draw_btn(cv, p, Rect::new(r.x + 184.0, r.y + 282.0, 114.0, 34.0), "Clear Sticker", false, !self.studio.sticker.path.is_empty(), inp) {
            self.studio.sticker.path.clear();
            self.studio_preview.0 = 0;
        }
        let st_lbl = if self.studio.sticker.path.is_empty() {
            "No PNG sticker selected".to_owned()
        } else {
            std::path::Path::new(&self.studio.sticker.path).file_name().map_or_else(|| self.studio.sticker.path.clone(), |s| s.to_string_lossy().into_owned())
        };
        cv.text_clip(Font::Regular, 12.5, Rect::new(r.x + 308.0, r.y + 282.0, r.w - 308.0, 34.0), p.muted, &st_lbl, false);

        let mut sc = f32::from(self.studio.sticker.scale_pct);
        if self.slider(cv, p, "st_sc", Rect::new(r.x, r.y + 326.0, sw3, 30.0), "Scale", &format!("{}%", sc.round() as u8), &mut sc, 15.0, 100.0, inp) {
            self.studio.sticker.scale_pct = sc.round() as u8;
        }
        let mut sx = f32::from(self.studio.sticker.x_pct);
        if self.slider(cv, p, "st_sx", Rect::new(r.x + sw3 + 8.0, r.y + 326.0, sw3, 30.0), "Pos X", &format!("{:+}%", sx.round() as i8), &mut sx, -80.0, 80.0, inp) {
            self.studio.sticker.x_pct = sx.round() as i8;
        }
        let mut sy = f32::from(self.studio.sticker.y_pct);
        if self.slider(cv, p, "st_sy", Rect::new(r.x + (sw3 + 8.0) * 2.0, r.y + 326.0, sw3, 30.0), "Pos Y", &format!("{:+}%", sy.round() as i8), &mut sy, -80.0, 80.0, inp) {
            self.studio.sticker.y_pct = sy.round() as i8;
        }

        cv.text_clip(Font::Regular, 12.0, Rect::new(r.x, r.y + 374.0, r.w, 22.0), p.muted, "HUD frames, text & PNG stickers bake onto both Photo (.bin) & Video (.mp4) screens.", false);
        UiAction::None
    }

    fn wear_preview(&self,cv:&mut Canvas,p:Paint,r:Rect) {
        use crate::wear_layout::Style;
        cv.surface(r,p.panel,p.line);
        cv.text(Font::Semibold,12.0,r.x+20.0,r.y+15.0,p.muted,"LOCAL LAYOUT PREVIEW");
        let body=Rect::new(r.x+(r.w-246.)*0.5,r.y+65.,246.,289.);
        cv.surface(body,p.bg,p.edge);
        let vibrant=self.wear.style==Style::Vibrant;
        let small=if vibrant {p.accent}else{p.muted};
        if vibrant{ cv.text(Font::Semibold,12.,body.x+12.,body.y+14.,small,"STEPS"); }
        cv.text_clip(Font::Semibold,46.,Rect::new(body.x+8.,body.y+40.,body.w-16.,66.),p.fg,"10:08",true);
        let metric=Rect::new(body.x+10.,body.y+146.,136.,130.);
        cv.surface(metric,p.raised,small);cv.text_clip(Font::Semibold,15.,metric,p.fg,self.wear.large_name(),true);
        for (i,s) in ["Steps","Workout"].iter().enumerate(){
            let b=Rect::new(body.x+153.,body.y+146.+i as f32*68.,82.,62.);
            cv.surface(b,p.raised,p.line);cv.text_clip(Font::Regular,13.,b,p.fg,s,true);
        }
        cv.text_clip(Font::Semibold,15.,Rect::new(r.x+12.,body.y+302.,r.w-24.,32.),p.fg,self.wear.style.label(),true);
        cv.text_clip(Font::Regular,12.,Rect::new(r.x+12.,body.y+339.,r.w-24.,24.),p.muted,"Schematic layout, not a watch screenshot.",true);
    }
    fn wear_controls(&mut self,cv:&mut Canvas,p:Paint,r:Rect,inp:InputState) {
        use crate::wear_layout::Style;
        cv.text(Font::Semibold,21.,r.x,r.y+3.,p.fg,"Native templates");
        cv.text(Font::Regular,13.,r.x,r.y+35.,p.muted,"Configure a documented Huawei Wear Engine layout.");
        for (i,style) in [Style::Classic,Style::Vibrant].into_iter().enumerate(){
            let b=Rect::new(r.x+i as f32*(r.w/2.+2.),r.y+78.,(r.w-8.)/2.,36.);
            if draw_btn(cv,p,b,style.label(),self.wear.style==style,false,inp){self.wear.style=style;}
        }
        cv.text(Font::Semibold,12.,r.x,r.y+142.,p.muted,"LARGE WIDGET / LOWER LEFT");
        if draw_btn(cv,p,Rect::new(r.x,r.y+165.,r.w,36.),&format!("{}  /  change widget",self.wear.large_name()),false,false,inp) {self.wear.cycle_large();}
        cv.text_clip(Font::Regular,13.,Rect::new(r.x,r.y+220.,r.w,26.),p.fg,"The export is a configuration for a compatible HarmonyOS app.",false);
        cv.text_clip(Font::Regular,13.,Rect::new(r.x,r.y+248.,r.w,26.),p.muted,"Windows cannot install this JSON. No existing watch face is changed.",false);
        if draw_btn(cv,p,Rect::new(r.x,r.y+306.,175.,36.),"Export config (.json)",true,false,inp){
            #[cfg(feature="study")]
            self.set_info(format!("Simulated JSON export · {} bytes · not written to disk.",self.wear.json().len()));
            #[cfg(not(feature="study"))]
            match crate::config::data_dir().and_then(|p|self.wear.export(&p.join("WearLayouts"))){
                Ok(path)=>self.set_ok(format!("Exported {}",path.file_name().unwrap_or_default().to_string_lossy())),
                Err(e)=>self.set_err(format!("Export failed: {e}")),
            }
        }
        if draw_btn(cv,p,Rect::new(r.x+185.,r.y+306.,140.,36.),"Open exports",false,false,inp){
            #[cfg(feature="study")]self.set_info("Simulation · exports stay in memory.");
            #[cfg(not(feature="study"))]
            if let Err(e)=crate::config::data_dir().and_then(|p|{let d=p.join("WearLayouts");std::fs::create_dir_all(&d).map_err(|e|e.to_string())?;
                std::process::Command::new("explorer.exe").arg(d).spawn().map(|_|()).map_err(|e|e.to_string())}){self.set_err(e)}
        }
        cv.text_clip(Font::Regular,12.,Rect::new(r.x,r.y+355.,r.w,26.),p.muted,"%LOCALAPPDATA% / NyadesPulse / WearLayouts",false);
    }

    fn page_studio(&mut self, cv: &mut Canvas, p: Paint, w: Rect, snap: &AppSnapshot, inp: InputState) -> UiAction {
        let cw = snap.watch.link.connected();
        let lw = 356.0;

        // Left Card: Interactive 408×480 Watch D3 Stage & Quick Sync
        let stage = Rect::new(w.x, w.y, lw, w.h);
        let stage_act = if self.studio_tab == StudioTab::Wear { self.wear_preview(cv,p,stage); UiAction::None } else { self.draw_studio_stage(cv,p,stage,cw,inp) };
        if !matches!(stage_act, UiAction::None) {
            return stage_act;
        }

        // Right Card: 4-Tab Layer Inspector (Background / Clock / Widgets / Layers)
        let c2 = Rect::new(w.x + lw + 14.0, w.y, w.w - lw - 14.0, w.h);
        cv.surface(c2, p.panel, p.line);

        let tabs = [
            (StudioTab::Bg, "Background"),
            (StudioTab::Clock, "Clock"),
            (StudioTab::Widgets, "Widgets (4)"),
            (StudioTab::Layers, "Layers"),
            (StudioTab::Wear, "Wear Engine"),
        ];
        let tw = (c2.w - 40.0 - 32.0) / 5.0;
        for (i, &(tab, lbl)) in tabs.iter().enumerate() {
            let tr = Rect::new(c2.x + 20.0 + (i as f32) * (tw + 8.0), c2.y + 12.0, tw, 30.0);
            if draw_btn(cv, p, tr, lbl, self.studio_tab == tab, false, inp) {
                self.studio_tab = tab;
            }
        }
        cv.fill(Rect::new(c2.x + 18.0, c2.y + 50.0, c2.w - 36.0, 1.0), p.line, 255);

        let body = Rect::new(c2.x + 20.0, c2.y + 62.0, c2.w - 40.0, c2.h - 74.0);
        match self.studio_tab {
            StudioTab::Bg => self.draw_studio_bg_tab(cv, p, body, inp),
            StudioTab::Clock => {
                self.draw_studio_clock_tab(cv, p, body, inp);
                UiAction::None
            }
            StudioTab::Widgets => {
                self.draw_studio_widgets_tab(cv, p, body, inp);
                UiAction::None
            }
            StudioTab::Layers => self.draw_studio_layers_tab(cv, p, body, inp),
            StudioTab::Wear => { self.wear_controls(cv,p,body,inp); UiAction::None },
        }
    }

    // -----------------------------------------------------------------------
    // Page 5: Watch Faces — On-Watch Photo/Video Slots + Installed .hwt Faces
    // -----------------------------------------------------------------------

    fn page_faces(&mut self, cv: &mut Canvas, p: Paint, w: Rect, snap: &AppSnapshot, inp: InputState) -> UiAction {
        let cw = snap.watch.link.connected();
        let lw = 438.0;

        // Left Card: On-Watch Photo & Video Slot Manager (Reorder ↑/↓, Delete ×, Built-in Toggle)
        let c1 = Rect::new(w.x, w.y, lw, w.h);
        cv.surface(c1, p.panel, p.line);

        let p_cnt = cw.map_or(0, |c| c.gallery_photos.len());
        let p_max = cw.map_or(20, |c| c.gallery_max.max(1));
        let v_cnt = cw.map_or(0, |c| c.gallery_videos.iter().filter(|v| v.is_custom()).count());
        let v_max = cw.map_or(11, |c| c.video_max.max(1));
        let tw = (c1.w - 44.0) * 0.5;
        if draw_btn(cv, p, Rect::new(c1.x + 18.0, c1.y + 12.0, tw, 30.0), &format!("Photo Slots ({p_cnt}/{p_max})"), self.face_tab == FaceTab::Photo, false, inp) {
            self.face_tab = FaceTab::Photo;
            self.gallery_scroll = 0;
        }
        if draw_btn(cv, p, Rect::new(c1.x + 26.0 + tw, c1.y + 12.0, tw, 30.0), &format!("Video Slots ({v_cnt}/{v_max})"), self.face_tab == FaceTab::Video, false, inp) {
            self.face_tab = FaceTab::Video;
            self.gallery_scroll = 0;
        }
        cv.fill(Rect::new(c1.x + 16.0, c1.y + 50.0, c1.w - 32.0, 1.0), p.line, 255);

        // Quick action bar: jump to Screen Studio + Built-in video toggle / Refresh
        let ay = c1.y + 60.0;
        if draw_btn(cv, p, Rect::new(c1.x + 18.0, ay, 198.0, 34.0), "Open Screen Studio →", true, false, inp) {
            self.studio.mode = if self.face_tab == FaceTab::Video { ScreenMode::Video } else { ScreenMode::Photo };
            self.page = Page::Studio;
        }
        match self.face_tab {
            FaceTab::Photo => {
                if draw_btn(cv, p, Rect::new(c1.x + 224.0, ay, c1.w - 242.0, 34.0), "Refresh Slots", false, false, inp) {
                    return UiAction::Watch(WatchCmd::RefreshFaces);
                }
            }
            FaceTab::Video => {
                let shown = cw.is_some_and(|c| c.presets_visible);
                let lbl = if shown { "Built-in Videos · Shown" } else { "Built-in Videos · Hidden" };
                if draw_btn(cv, p, Rect::new(c1.x + 224.0, ay, c1.w - 242.0, 34.0), lbl, shown, false, inp) {
                    return UiAction::Watch(WatchCmd::TogglePresetVideos(!shown));
                }
            }
        }
        cv.fill(Rect::new(c1.x + 16.0, c1.y + 104.0, c1.w - 32.0, 1.0), p.line, 255);

        let slot_act = self.draw_gallery_slots(cv, p, Rect::new(c1.x + 18.0, c1.y + 114.0, c1.w - 36.0, (c1.h - 156.0).max(80.0)), cw, inp);
        if !matches!(slot_act, UiAction::None) {
            return slot_act;
        }
        cv.text_clip(Font::Regular, 12.0, Rect::new(c1.x + 18.0, c1.y + c1.h - 32.0, c1.w - 36.0, 20.0), p.muted, "Tap watch to cycle slots · Design new screens in Screen Studio.", false);

        // Right Card: Installed Watch Faces + .hwt Preview & Installer
        self.draw_installed_faces(cv, p, Rect::new(w.x + lw + 14.0, w.y, w.w - lw - 14.0, w.h), cw, inp)
    }

    fn draw_gallery_slots(
        &mut self,
        cv: &mut Canvas,
        p: Paint,
        r: Rect,
        cw: Option<&crate::watch::ConnectedWatch>,
        inp: InputState,
    ) -> UiAction {
        match self.face_tab {
            FaceTab::Photo => {
                let photos = cw.map_or(&[][..], |c| c.gallery_photos.as_slice());
                let p_max = cw.map_or(20, |c| c.gallery_max.max(1));
                cv.text(Font::Semibold, 11.5, r.x, r.y, p.muted, &format!("ON-WATCH PHOTOS ({}/{p_max} · reorder or remove)", photos.len()));
                let lr = Rect::new(r.x, r.y + 24.0, r.w, (r.h - 24.0).max(38.0));
                if lr.contains(inp.mx, inp.my) && inp.wheel.abs() > 0.1 {
                    let max_s = ((photos.len() as i32) * 38 - lr.h as i32).max(0);
                    self.gallery_scroll = (self.gallery_scroll - (inp.wheel * 38.0) as i32).clamp(0, max_s);
                }
                let st = (self.gallery_scroll / 38) as usize;
                let vis = (lr.h / 38.0).max(1.0) as usize;
                if photos.is_empty() {
                    cv.text(Font::Regular, 13.5, lr.x, lr.y + 8.0, p.muted, "No photos synced yet · Open Screen Studio to push one.");
                }
                let can_del = photos.len() > 1;
                for (vi, ph) in photos.iter().enumerate().skip(st).take(vis) {
                    let row = Rect::new(lr.x, lr.y + ((vi - st) as f32) * 38.0, lr.w, 34.0);
                    if vi > st {
                        cv.fill(Rect::new(row.x, row.y - 2.0, row.w, 1.0), p.line, 150);
                    }
                    cv.text_clip(Font::Regular, 13.0, Rect::new(row.x, row.y, row.w - 108.0, row.h), p.fg, &format!("#{} · {}", vi + 1, ph.name), false);
                    if vi > 0 && draw_btn(cv, p, Rect::new(row.x + row.w - 98.0, row.y + 3.0, 28.0, 28.0), "↑", false, false, inp) {
                        return UiAction::Watch(WatchCmd::ReorderGalleryPhoto { name: ph.name.clone(), up: true });
                    }
                    if vi + 1 < photos.len() && draw_btn(cv, p, Rect::new(row.x + row.w - 66.0, row.y + 3.0, 28.0, 28.0), "↓", false, false, inp) {
                        return UiAction::Watch(WatchCmd::ReorderGalleryPhoto { name: ph.name.clone(), up: false });
                    }
                    if can_del && draw_btn(cv, p, Rect::new(row.x + row.w - 30.0, row.y + 3.0, 28.0, 28.0), "×", false, true, inp) {
                        return UiAction::Watch(WatchCmd::DeleteGalleryPhoto(ph.name.clone()));
                    }
                }
            }
            FaceTab::Video => {
                let videos = cw.map_or(&[][..], |c| c.gallery_videos.as_slice());
                let presets = videos.iter().filter(|v| !v.is_custom()).count();
                let custom: Vec<_> = videos.iter().filter(|v| v.is_custom()).collect();
                cv.text(Font::Semibold, 11.5, r.x, r.y, p.muted, &format!("CUSTOM VIDEOS ({} custom · {presets} built-in)", custom.len()));
                let lr = Rect::new(r.x, r.y + 24.0, r.w, (r.h - 24.0).max(38.0));
                if lr.contains(inp.mx, inp.my) && inp.wheel.abs() > 0.1 {
                    let max_s = ((custom.len() as i32) * 38 - lr.h as i32).max(0);
                    self.gallery_scroll = (self.gallery_scroll - (inp.wheel * 38.0) as i32).clamp(0, max_s);
                }
                let st = (self.gallery_scroll / 38) as usize;
                let vis = (lr.h / 38.0).max(1.0) as usize;
                if custom.is_empty() {
                    cv.text(Font::Regular, 13.5, lr.x, lr.y + 8.0, p.muted, "No custom videos yet · Open Screen Studio to push MP4/GIF.");
                }
                for (vi, v) in custom.iter().enumerate().skip(st).take(vis) {
                    let row = Rect::new(lr.x, lr.y + ((vi - st) as f32) * 38.0, lr.w, 34.0);
                    if vi > st {
                        cv.fill(Rect::new(row.x, row.y - 2.0, row.w, 1.0), p.line, 150);
                    }
                    cv.text_clip(Font::Regular, 13.0, Rect::new(row.x, row.y, row.w - 108.0, row.h), p.fg, &format!("#{} · {}", vi + 1, v.mp4), false);
                    if vi > 0 && draw_btn(cv, p, Rect::new(row.x + row.w - 98.0, row.y + 3.0, 28.0, 28.0), "↑", false, false, inp) {
                        return UiAction::Watch(WatchCmd::ReorderGalleryVideo { mp4: v.mp4.clone(), up: true });
                    }
                    if vi + 1 < custom.len() && draw_btn(cv, p, Rect::new(row.x + row.w - 66.0, row.y + 3.0, 28.0, 28.0), "↓", false, false, inp) {
                        return UiAction::Watch(WatchCmd::ReorderGalleryVideo { mp4: v.mp4.clone(), up: false });
                    }
                    if draw_btn(cv, p, Rect::new(row.x + row.w - 30.0, row.y + 3.0, 28.0, 28.0), "×", false, true, inp) {
                        return UiAction::Watch(WatchCmd::DeleteGalleryVideo(v.mp4.clone()));
                    }
                }
            }
        }
        UiAction::None
    }

    fn draw_installed_faces(
        &mut self,
        cv: &mut Canvas,
        p: Paint,
        c2: Rect,
        cw: Option<&crate::watch::ConnectedWatch>,
        inp: InputState,
    ) -> UiAction {
        cv.surface(c2, p.panel, p.line);
        let faces = cw.map_or(&[][..], |c| c.faces.as_slice());
        cv.text(Font::Semibold, 12.0, c2.x + 18.0, c2.y + 15.0, p.muted, &format!("INSTALLED WATCH FACES ({})", faces.len()));
        if draw_btn(cv, p, Rect::new(c2.x + c2.w - 104.0, c2.y + 8.0, 86.0, 28.0), "Refresh", false, false, inp) {
            return UiAction::Watch(WatchCmd::RefreshFaces);
        }
        cv.fill(Rect::new(c2.x + 16.0, c2.y + 44.0, c2.w - 32.0, 1.0), p.line, 255);

        self.ensure_hwt_preview();
        let has_hwt = !self.hwt_path.is_empty();
        let hwt_h = if has_hwt { 98.0 } else { 0.0 };
        let list_r = Rect::new(c2.x + 18.0, c2.y + 52.0, c2.w - 36.0, (c2.h - 116.0 - hwt_h).max(110.0));
        if list_r.contains(inp.mx, inp.my) && inp.wheel.abs() > 0.1 {
            let max_s = ((faces.len() as i32) * 38 - list_r.h as i32).max(0);
            self.face_scroll = (self.face_scroll - (inp.wheel * 38.0) as i32).clamp(0, max_s);
        }
        let start = (self.face_scroll / 38) as usize;
        let vis_rows = (list_r.h / 38.0).max(1.0) as usize;
        if faces.is_empty() {
            cv.text(Font::Regular, 13.5, list_r.x, list_r.y + 8.0, p.muted, "No watch faces loaded yet · Click Refresh.");
        }
        for (vi, f) in faces.iter().enumerate().skip(start).take(vis_rows) {
            let row = Rect::new(list_r.x, list_r.y + ((vi - start) as f32) * 38.0, list_r.w, 34.0);
            let sel = vi == self.selected_face;
            if sel {
                cv.surface(row, theme::blend(p.panel, p.accent, 0.14), p.accent);
            } else if vi > start {
                cv.fill(Rect::new(row.x, row.y - 2.0, row.w, 1.0), p.line, 150);
            }
            if inp.clicked && row.contains(inp.mx, inp.my) {
                self.selected_face = vi;
            }
            cv.text_clip(Font::Semibold, 13.5, Rect::new(row.x + 10.0, row.y, row.w - 104.0, row.h), p.fg, f.display_name(), false);
            cv.text_clip(Font::Semibold, 11.5, Rect::new(row.x + row.w - 86.0, row.y, 78.0, row.h), if f.is_current() { p.ok } else { p.muted }, f.badge(), true);
        }

        // Inline .hwt Watch Face Preview Strip (cover thumbnail + title + resolution)
        if has_hwt {
            let hy = c2.y + c2.h - 52.0 - hwt_h;
            cv.fill(Rect::new(c2.x + 16.0, hy, c2.w - 32.0, 1.0), p.line, 255);
            let thumb = Rect::new(c2.x + 18.0, hy + 10.0, 68.0, 80.0);
            let (title, screen) = if let Some(hp) = &self.hwt_preview.1 {
                cv.blit_bgra(thumb, 68, 80, &hp.bgra);
                (hp.title.clone(), hp.screen.clone())
            } else {
                cv.fill(thumb, p.raised, 255);
                let stem = std::path::Path::new(&self.hwt_path).file_name().map_or_else(|| self.hwt_path.clone(), |s| s.to_string_lossy().into_owned());
                (stem, String::new())
            };
            cv.border(thumb, p.edge);
            let tx = thumb.x + thumb.w + 14.0;
            let tw = c2.x + c2.w - tx - 52.0;
            cv.text(Font::Semibold, 11.0, tx, hy + 12.0, p.muted, "SELECTED .HWT PACKAGE");
            cv.text_clip(Font::Semibold, 14.0, Rect::new(tx, hy + 30.0, tw, 22.0), p.fg, &title, false);
            let meta = if screen.is_empty() {
                "Click Replace Slot to install over a store face".into()
            } else {
                format!("Screen: {screen} · ready for Replace Slot")
            };
            cv.text_clip(Font::Regular, 12.0, Rect::new(tx, hy + 56.0, tw, 20.0), p.muted, &meta, false);
            if draw_btn(cv, p, Rect::new(c2.x + c2.w - 48.0, hy + 12.0, 30.0, 28.0), "×", false, true, inp) {
                self.hwt_path.clear();
            }
        }

        let fy = c2.y + c2.h - 52.0;
        let fw = (c2.w - 36.0 - 30.0) * 0.25;
        if draw_btn(cv, p, Rect::new(c2.x + 18.0, fy, fw, 36.0), "Activate", true, false, inp)
            && let Some(f) = faces.get(self.selected_face)
        {
            return UiAction::Watch(WatchCmd::ActivateFace { name: f.name.clone(), version: f.version.clone() });
        }
        let dk = faces.get(self.selected_face).map_or_else(String::new, |f| format!("del_face:{}", f.name));
        if draw_btn(cv, p, Rect::new(c2.x + 18.0 + fw + 10.0, fy, fw, 36.0), if self.armed(&dk, inp.now) { "Confirm?" } else { "Delete" }, false, true, inp)
            && let Some(f) = faces.get(self.selected_face)
            && self.arm(&dk, "Click Delete again within 4s to remove watch face.", inp.now)
        {
            return UiAction::Watch(WatchCmd::DeleteFace { name: f.name.clone(), version: f.version.clone() });
        }
        if draw_btn(cv, p, Rect::new(c2.x + 18.0 + (fw + 10.0) * 2.0, fy, fw, 36.0), "Pick .hwt…", false, false, inp) {
            return UiAction::PickHwt;
        }
        if draw_btn(cv, p, Rect::new(c2.x + 18.0 + (fw + 10.0) * 3.0, fy, fw, 36.0), "Replace Slot", has_hwt, false, inp) {
            if self.hwt_path.is_empty() {
                self.set_err("Pick a .hwt file first.");
            } else {
                return UiAction::Watch(WatchCmd::InstallHwt { path: self.hwt_path.clone(), replace: true });
            }
        }
        UiAction::None
    }

    // -----------------------------------------------------------------------
    // Page 5: Watch Music, Apps & Security (side-by-side + bottom security)
    // -----------------------------------------------------------------------

    #[allow(clippy::too_many_lines)]
    fn audio_request(&mut self, dir: crate::audio::Direction, now: Instant) {
        if self.audio.busy() {return}
        let route=self.audio.routes.get(dir);
        let Some(on)=route.intent() else { return };
        let key=format!("audio:{dir:?}:{route:?}");
        if self.arm(&key, if on {"Confirm to let Windows apps use this endpoint."} else {"Confirm to stop this watch endpoint, including active calls using it."}, now){
            self.audio.run(Some(dir));
        }
    }

    fn draw_audio(&mut self,cv:&mut Canvas,p:Paint,r:Rect,inp:InputState,connected:bool){
        use crate::audio::Direction;
        cv.surface(r,p.panel,p.line);
        cv.text(Font::Semibold,12.0,r.x+18.0,r.y+12.0,p.muted,"WATCH AUDIO  /  THIS PC");
        let bw=(r.w-162.0)*0.5;
        for (i,(direction,title,shortcut)) in [(Direction::Speaker,"Sound to watch","1"),(Direction::Mic,"Watch microphone","2")].into_iter().enumerate(){
            let slot=Rect::new(r.x+18.0+i as f32*(bw+8.0),r.y+33.0,bw,34.0);
            let route=self.audio.routes.get(direction);
            let label=if self.armed(&format!("audio:{direction:?}:{route:?}"),inp.now) {
                format!("Confirm {}: {title}", if route.intent()==Some(true){"enable"}else{"disable"})
            }else{format!("{shortcut}   {title}: {}",route.label())};
            if !self.audio.busy() && connected && route.intent().is_some() {
                if draw_btn(cv,p,slot,&label,false,false,inp){self.audio_request(direction,inp.now);}
            }else{
                cv.border(slot,p.line);cv.text_clip(Font::Regular,13.5,slot,p.muted,&label,true);
            }
        }
        let refresh=Rect::new(r.x+r.w-110.0,r.y+33.0,92.0,34.0);
        if connected && !self.audio.busy() {
            if draw_btn(cv,p,refresh,"Refresh (R)",false,false,inp){self.audio.run(None);}
        }else{cv.text_clip(Font::Regular,12.0,refresh,p.muted,if self.audio.busy(){"Checking..."}else{"Offline"},true);}
        let hint=if !connected{"Connect the watch to manage its Windows audio devices."}else if self.audio.note.is_empty(){"Disabling a direction stops apps using it. Other headphones and watch health data are separate."}else{&self.audio.note};
        cv.text_clip(Font::Regular,12.0,Rect::new(r.x+13.0,r.y+68.0,r.w-26.0,23.0),p.muted,hint,false);
    }

    fn page_media(&mut self, cv: &mut Canvas, p: Paint, w: Rect, snap: &AppSnapshot, inp: InputState) -> UiAction {
        let cw = snap.watch.link.connected();
        let col_w = (w.w - 14.0) * 0.5;
        self.audio.sync(cw.map(|v|v.mac_str.as_str()));
        let top_h = w.h - 252.0;

        // Top Left: Watch Music Storage
        let c1 = Rect::new(w.x, w.y, col_w, top_h);
        cv.surface(c1, p.panel, p.line);
        let mhdr = cw.map_or("WATCH MUSIC".into(), |c| format!("WATCH MUSIC ({} · {} MB free)", c.songs.len(), c.music_free_mb));
        cv.text(Font::Semibold, 12.0, c1.x + 18.0, c1.y + 15.0, p.muted, &mhdr);
        let running = cw.and_then(|c| match &c.transfer {
            TransferState::Running { label, pct } => Some((label.as_str(), *pct)),
            TransferState::Idle => None,
        });
        if draw_btn(cv, p, Rect::new(c1.x + c1.w - 224.0, c1.y + 8.0, 76.0, 28.0), "Refresh", false, false, inp) {
            return UiAction::Watch(WatchCmd::RefreshMusic);
        }
        if running.is_some() {
            if draw_btn(cv, p, Rect::new(c1.x + c1.w - 140.0, c1.y + 8.0, 122.0, 28.0), "Cancel", false, true, inp) {
                return UiAction::Watch(WatchCmd::CancelTransfer);
            }
        } else if draw_btn(cv, p, Rect::new(c1.x + c1.w - 140.0, c1.y + 8.0, 122.0, 28.0), "+ Upload Audio", true, false, inp) {
            return UiAction::PickMusic;
        }
        cv.fill(Rect::new(c1.x + 16.0, c1.y + 44.0, c1.w - 32.0, 1.0), p.line, 255);
        let mut list_top = c1.y + 52.0;
        if let Some((xlbl, xpct)) = running {
            let pr = Rect::new(c1.x + 18.0, c1.y + 52.0, c1.w - 36.0, 26.0);
            cv.surface(pr, p.raised, p.line);
            cv.fill(Rect::new(pr.x, pr.y, pr.w * f32::from(xpct) / 100.0, pr.h), p.accent, 140);
            cv.text_clip(Font::Semibold, 12.5, pr, p.fg, &format!("{xlbl} {xpct}%"), true);
            list_top = c1.y + 86.0;
        }
        let songs = cw.map_or(&[][..], |c| c.songs.as_slice());
        let ml = Rect::new(c1.x + 18.0, list_top, c1.w - 36.0, (c1.y + c1.h - 10.0 - list_top).max(40.0));
        if ml.contains(inp.mx, inp.my) && inp.wheel.abs() > 0.1 {
            let max_s = ((songs.len() as i32) * 38 - ml.h as i32).max(0);
            self.music_scroll = (self.music_scroll - (inp.wheel * 38.0) as i32).clamp(0, max_s);
        }
        let ms = (self.music_scroll / 38) as usize;
        if songs.is_empty() {
            cv.text(Font::Regular, 13.5, ml.x, ml.y + 8.0, p.muted, "No tracks on Watch D3 yet · Click + Upload Audio.");
        }
        for (vi, s) in songs.iter().enumerate().skip(ms).take((ml.h / 38.0).max(1.0) as usize) {
            let row = Rect::new(ml.x, ml.y + ((vi - ms) as f32) * 38.0, ml.w, 34.0);
            if vi > ms {
                cv.fill(Rect::new(row.x, row.y - 2.0, row.w, 1.0), p.line, 150);
            }
            let txt = if s.artist.is_empty() { s.title.clone() } else { format!("{} — {}", s.artist, s.title) };
            cv.text_clip(Font::Regular, 13.5, Rect::new(row.x + 4.0, row.y, row.w - 46.0, row.h), p.fg, &txt, false);
            let dk = format!("del_song:{}", s.id);
            if draw_btn(cv, p, Rect::new(row.x + row.w - 34.0, row.y + 2.0, 32.0, 28.0), if self.armed(&dk, inp.now) { "!" } else { "×" }, false, true, inp)
                && self.arm(&dk, "Click × again within 4s to delete track.", inp.now)
            {
                return UiAction::Watch(WatchCmd::DeleteMusic(s.id));
            }
        }

        // Top Right: Watch Apps
        let c2 = Rect::new(w.x + col_w + 14.0, w.y, col_w, top_h);
        cv.surface(c2, p.panel, p.line);
        let ahdr = cw.map_or("WATCH APPS".into(), |c| {
            if c.app_os_info.is_empty() { "WATCH APPS".into() } else { format!("WATCH APPS · {}", c.app_os_info) }
        });
        cv.text_clip(Font::Semibold, 12.0, Rect::new(c2.x + 18.0, c2.y + 10.0, c2.w - 236.0, 24.0), p.muted, &ahdr, false);
        if draw_btn(cv, p, Rect::new(c2.x + c2.w - 210.0, c2.y + 8.0, 76.0, 28.0), "Refresh", false, false, inp) {
            return UiAction::Watch(WatchCmd::RefreshApps);
        }
        if draw_btn(cv, p, Rect::new(c2.x + c2.w - 126.0, c2.y + 8.0, 108.0, 28.0), "+ Install .hap", false, false, inp) {
            return UiAction::PickApp;
        }
        cv.fill(Rect::new(c2.x + 16.0, c2.y + 44.0, c2.w - 32.0, 1.0), p.line, 255);
        let apps = cw.map_or(&[][..], |c| c.apps.as_slice());
        let al = Rect::new(c2.x + 18.0, c2.y + 52.0, c2.w - 36.0, c2.h - 62.0);
        if al.contains(inp.mx, inp.my) && inp.wheel.abs() > 0.1 {
            let max_s = ((apps.len() as i32) * 38 - al.h as i32).max(0);
            self.app_scroll = (self.app_scroll - (inp.wheel * 38.0) as i32).clamp(0, max_s);
        }
        let ast = (self.app_scroll / 38) as usize;
        if apps.is_empty() {
            cv.text(Font::Regular, 13.5, al.x, al.y + 8.0, p.muted, "No watch apps loaded yet · Click Refresh.");
        }
        for (vi, a) in apps.iter().enumerate().skip(ast).take((al.h / 38.0).max(1.0) as usize) {
            let row = Rect::new(al.x, al.y + ((vi - ast) as f32) * 38.0, al.w, 34.0);
            if vi > ast {
                cv.fill(Rect::new(row.x, row.y - 2.0, row.w, 1.0), p.line, 150);
            }
            let lbl = if a.name.is_empty() { format!("{} ({})", a.package, a.version) } else { format!("{} · {}", a.name, a.version) };
            cv.text_clip(Font::Regular, 13.5, Rect::new(row.x + 4.0, row.y, row.w - 46.0, row.h), p.fg, &lbl, false);
            let dk = format!("del_app:{}", a.package);
            if draw_btn(cv, p, Rect::new(row.x + row.w - 34.0, row.y + 2.0, 32.0, 28.0), if self.armed(&dk, inp.now) { "!" } else { "×" }, false, true, inp)
                && self.arm(&dk, "Click × again within 4s to uninstall app.", inp.now)
            {
                return UiAction::Watch(WatchCmd::DeleteApp(a.package.clone()));
            }
        }

        self.draw_audio(cv,p,Rect::new(w.x,w.y+top_h+14.0,w.w,94.0),inp,cw.is_some());
        let account=Rect::new(w.x,w.y+top_h+122.,w.w,130.);
        self.account_panel(cv,p,account,snap.watch.account_linked,inp)
    }

    // -----------------------------------------------------------------------
    // Theme & Custom 4-Color Picker Popover
    // -----------------------------------------------------------------------

    fn draw_overlay(&mut self, cv: &mut Canvas, p: Paint, anchor: Rect, inp: InputState) {
        let menu_r = match self.overlay {
            Overlay::RuleSource=>Rect::new(305.,153.,404.,462.),
            Overlay::ThemeMenu => Rect::new(anchor.x + anchor.w - 366.0, 72.0, 366.0, 463.0),
            Overlay::ColorPicker(_) => Rect::new(anchor.x + anchor.w - 250.0, anchor.y + anchor.h + 6.0, 250.0, 236.0),
            Overlay::Tools|Overlay::None => return,
        };
        if inp.clicked && !menu_r.contains(inp.mx, inp.my) {
            self.commit_edit();
            self.overlay = Overlay::None;
            return;
        }
        let (w,h)=cv.logical_size();
        let _=(w,h);
        #[cfg(feature="rust-glass-study")]
        {cv.in_popup=true;cv.cut_ink(menu_r);}
        cv.rounded(menu_r,18.,p.panel,255);
        cv.ring(menu_r,18.,0.9,p.line);

        match self.overlay {
            Overlay::RuleSource=>self.rule_sources(cv,p,menu_r,inp),
            Overlay::ThemeMenu => self.appearance(cv,p,menu_r,inp),
            Overlay::ColorPicker(slot) => {
                let lbl = ["Background", "Panel", "Text", "Accent"].get(slot).copied().unwrap_or("Color");
                cv.text(Font::Semibold, 13.0, menu_r.x + 12.0, menu_r.y + 12.0, p.fg, lbl);
                if draw_btn(cv, p, Rect::new(menu_r.x + menu_r.w - 64.0, menu_r.y + 8.0, 54.0, 24.0), "Back", false, false, inp) {
                    self.commit_edit();
                    self.overlay = Overlay::ThemeMenu;
                    return;
                }
                let mut cur = self.settings.theme.custom.get(slot).copied().unwrap_or(0);
                let mut r = f32::from(((cur >> 16) & 0xFF) as u8);
                let mut g = f32::from(((cur >> 8) & 0xFF) as u8);
                let mut b = f32::from((cur & 0xFF) as u8);
                let mut ch = false;
                ch |= self.slider(cv, p, "cr", Rect::new(menu_r.x + 12.0, menu_r.y + 42.0, menu_r.w - 24.0, 28.0), "R", &format!("{}", r as u8), &mut r, 0.0, 255.0, inp);
                ch |= self.slider(cv, p, "cg", Rect::new(menu_r.x + 12.0, menu_r.y + 78.0, menu_r.w - 24.0, 28.0), "G", &format!("{}", g as u8), &mut g, 0.0, 255.0, inp);
                ch |= self.slider(cv, p, "cb", Rect::new(menu_r.x + 12.0, menu_r.y + 114.0, menu_r.w - 24.0, 28.0), "B", &format!("{}", b as u8), &mut b, 0.0, 255.0, inp);
                if ch {
                    cur = ((r.round() as u32) << 16) | ((g.round() as u32) << 8) | (b.round() as u32);
                    if let Some(dst) = self.settings.theme.custom.get_mut(slot) { *dst = cur; }
                    self.settings.theme.index = 6;
                }
                let hex = format!("#{cur:06X}");
                self.input(cv, p, EditField::CustomHex, Rect::new(menu_r.x + 12.0, menu_r.y + 152.0, menu_r.w - 24.0, 32.0), &hex, "#RRGGBB", inp);
                let sample=Rect::new(menu_r.x+12.,menu_r.y+194.,menu_r.w-24.,28.);
                cv.surface(sample,cur,p.line);
                if cfg!(feature="rust-glass-study") && cv.glass[4]<0.36 {
                    cv.line(sample.x+12.,sample.y+14.,sample.x+sample.w-12.,sample.y+14.,2.5,cur);
                }
            }
            Overlay::Tools|Overlay::None => {}
        }
    }

    // -----------------------------------------------------------------------
    // Readable Controls (`input`, `slider`)
    // -----------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    fn input(&mut self, cv: &mut Canvas, p: Paint, field: EditField, r: Rect, val: &str, placeholder: &str, inp: InputState) {
        cv.register(r);
        let hov=r.contains(inp.mx,inp.my);
        if hov {self.hover_input=true;}
        if inp.clicked && hov {
            if self.active_edit==Some(field){self.focus.selected=false;}
            else {self.begin_edit(field,val);}
        }
        let active=self.active_edit==Some(field);
        if active{self.focus.edit_rect=Some(r);}
        let invalid=active && self.edit_error(field,&self.edit_buf).is_some();
        let paper=if theme::is_dark(p.bg){p.bg}else{p.panel};
        cv.rounded(r,8.,paper,255);
        cv.ring(r,8.,if active{1.6}else{1.},if invalid{p.err}else if active{p.accent}else if hov{p.edge}else{theme::blend(paper,p.fg,0.275)});
        let mut text=if active { self.edit_buf.clone() } else if val.is_empty(){placeholder.to_owned()}else{val.to_owned()};
        if field==EditField::AccountId && (active||!val.is_empty()){
            text="\u{2022}".repeat(text.chars().count());
        }
        let mut fg=if active || !val.is_empty(){p.fg}else{p.muted};
        if active && self.focus.selected{
            cv.rounded(r.inflate(-4.),6.,p.accent,50);
            #[cfg(feature="rust-glass-study")]
            if cv.split && cv.glass[4]<0.36 {
                let w=cv.measure(Font::Regular,14.,&text).min(r.w-20.);
                cv.line(r.x+10.,r.y+r.h-5.,r.x+10.+w,r.y+r.h-5.,1.4,p.accent);
            }
            fg=theme::legible(fg,&[theme::blend(p.bg,p.accent,50./255.)]);
        }
        if active && !self.focus.selected{
            text.push('|');
            while text.len()>1 && cv.measure(Font::Regular,14.,&text)>r.w-30.{text.remove(0);}
        }
        cv.text_clip(Font::Regular,14.,Rect::new(r.x+10.,r.y,r.w-20.,r.h),fg,&text,false);
    }

    #[allow(clippy::too_many_arguments)]
    fn slider(&mut self, cv: &mut Canvas, p: Paint, id: &'static str, r: Rect, label: &str, val_lbl: &str, val: &mut f32, min: f32, max: f32, inp: InputState) -> bool {
        cv.register(r);
        let mut changed = false;
        if id=="opacity" && self.focus.focused(r) && let Some(last)=self.focus.endpoint{
            *val=if last {max} else {min};changed=true;
        }
        if self.focus.focused(r) && self.focus.nudge!=0 {
            let step=if max-min>1.{1.}else{0.01};
            *val=(*val+f32::from(self.focus.nudge)*step).clamp(min,max);
            changed=true;
        }
        if inp.down && (self.drag_slider == Some(id) || (self.drag_slider.is_none() && inp.pressed && r.contains(inp.mx, inp.my))) {
            self.drag_slider = Some(id);
            let frac = if id=="opacity" {((inp.mx-r.x-10.)/(r.w-20.).max(1.)).clamp(0.,1.)}
                else {((inp.mx - r.x) / r.w.max(1.0)).clamp(0.0, 1.0)};
            let next = min + frac * (max - min);
            if (next - *val).abs() > 1e-4 {
                *val = next;
                changed = true;
            }
        }
        let frac = ((*val - min) / (max - min).max(1e-4)).clamp(0.0, 1.0);
        cv.rounded(r,10.,p.raised,255);
        let rail=Rect::new(r.x+10.,r.y+r.h-4.,r.w-20.,2.5);
        cv.rounded(rail,1.25,p.line,255);
        cv.rounded(Rect::new(rail.x,rail.y,rail.w*frac,rail.h),1.25,p.accent,255);
        cv.dot(rail.x+rail.w*frac,rail.y+1.25,3.,p.accent);
        cv.text_clip(Font::Regular, 13.0, Rect::new(r.x + 10.0, r.y, r.w * 0.55, r.h), p.fg, label, false);
        let instant;
        let val_lbl=if id=="opacity"{instant=format!("{:.0}%",*val);instant.as_str()}else{val_lbl};
        let vw = cv.measure(Font::Semibold, 13.0, val_lbl);
        cv.text(Font::Semibold, 13.0, r.x + r.w - 10.0 - vw, r.y + (r.h - 13.0) * 0.5 - 1.0, p.fg, val_lbl);
        changed
    }
}

fn draw_color_swatches(cv: &mut Canvas, p: Paint, r: Rect, current: u32, inp: InputState) -> Option<u32> {
    let gap = 6.0;
    let n = COLOR_SWATCHES.len() as f32;
    let sw = (r.w - gap * (n - 1.0)) / n;
    let mut picked = None;
    for (i, &c) in COLOR_SWATCHES.iter().enumerate() {
        let sr = Rect::new(r.x + (i as f32) * (sw + gap), r.y, sw, r.h);
        let sel = (current & 0xFF_FFFF) == (c & 0xFF_FFFF);
        let hov = sr.contains(inp.mx, inp.my);
        cv.surface(sr, c, if sel { p.accent } else if hov { p.fg } else { p.line });
        if cfg!(feature="rust-glass-study") && cv.glass[4]<0.36 {
            // Semantic color samples, not paper. Preserve the actual hue even
            // against a busy desktop, and keep the selection independent of it.
            let y=sr.y+sr.h*0.5;
            cv.line(sr.x+6.,y,sr.x+sr.w-6.,y,2.4,c);
            if sel {cv.dot(sr.x+sr.w-5.,sr.y+5.,2.1,p.fg);}
        }
        if sel {
            cv.border(Rect::new(sr.x + 1.0, sr.y + 1.0, sr.w - 2.0, sr.h - 2.0), p.accent);
        }
        if inp.clicked && hov {
            picked = Some(c);
        }
    }
    picked
}

fn draw_btn(cv: &mut Canvas, p: Paint, r: Rect, label: &str, primary: bool, danger: bool, inp: InputState) -> bool {
    cv.register(r);
    let hov = r.contains(inp.mx, inp.my);
    let pressed=hov && inp.down;
    let (fill,stroke,fg) = if danger {
        let c=if hov {theme::blend(p.panel,p.err,0.12)}else{p.raised};
        (c,theme::blend(c,p.err,0.55),theme::legible(p.err,&[c]))
    } else if primary {
        let c=if pressed {theme::blend(p.accent,p.on_accent,0.14)}else if hov{theme::blend(p.accent,p.fg,0.09)}else{p.accent};
        (c,c,theme::ink(c))
    } else {
        let f=if hov {theme::blend(p.panel,p.fg,if pressed{0.20}else{0.14})}else{p.raised};
        (f,if hov{p.edge}else{theme::blend(p.raised,p.fg,0.08)},p.fg)
    };
    let rect=if pressed&&!p.still {r.inflate(-0.75)}else{r};
    let radius=if cv.origin>0.&&r.h<=41.{8.}else{r.h*0.5};
    #[cfg(feature="rust-glass-study")]
    let mirrored=!danger && cv.mirror(crate::rust_layer::Control::Button{r,primary});
    #[cfg(not(feature="rust-glass-study"))]let mirrored=false;
    if !mirrored {
        cv.rounded(rect,radius,fill,255);
        if primary && !p.solid && cv.origin==0.&&r.h>=40. {cv.shoulder(rect,false);}
        if fill!=stroke {cv.ring(rect,radius,1.,stroke);}
    }
    // Upstream's specular hotspot can transiently wash out the white ink.
    // Tint only the material, so the pressed treatment fades with the paper.
    if mirrored && primary && p.on_accent==0xffffff {
        cv.rounded(r,r.h*0.5,0,123);
    }
    let clear=cfg!(feature="rust-glass-study")&&cv.glass[4]<0.36;
    if clear && (hov||primary) {
        cv.ring(rect,radius,if pressed{2.1}else{1.15},if danger{p.err}else{p.accent});
    }
    let text=if clear&&!danger {p.fg} else if mirrored&&primary {p.on_accent} else {theme::legible(fg,&[fill])};
    cv.text_clip(Font::Semibold,if r.h>=34.{14.}else{13.},if mirrored{r}else{rect},text,label,true);
    inp.clicked && hov
}

fn draw_status_pill(cv: &mut Canvas, p: Paint, r: Rect, dot: u32, text: &str) {
    cv.surface(r, p.raised, dot);
    cv.dot(r.x + 12.0, r.y + r.h * 0.5, 4.0, dot);
    cv.text_clip(Font::Semibold, 12.5, Rect::new(r.x + 22.0, r.y, r.w - 28.0, r.h), dot, text, false);
}

fn draw_metric_tiles(cv: &mut Canvas, p: Paint, r: Rect, items: &[(&str, &str, u32)]) {
    let n = items.len().max(1) as f32;
    let gap = 12.0;
    let tw = (r.w - gap * (n - 1.0)) / n;
    for (i, &(k, v, col)) in items.iter().enumerate() {
        let tr = Rect::new(r.x + (i as f32) * (tw + gap), r.y, tw, r.h);
        cv.surface(tr, p.panel, p.line);
        cv.text(Font::Semibold, 11.0, tr.x + 14.0, tr.y + 11.0, p.muted, k);
        cv.text_clip(Font::Semibold, 18.0, Rect::new(tr.x + 14.0, tr.y + 28.0, tr.w - 24.0, 32.0), col, v, false);
    }
}

fn draw_chart(cv:&mut Canvas,p:Paint,r:Rect,history:&[(u16,u16)]) {
    // Scale to actual readings. Both axes and polylines share exactly the
    // same mapping. No blank plot while disconnected and no invented points.
    if history.len()<2{return;}
    let (lo,hi)=history.iter().copied().flat_map(|(a,b)|[a,b]).filter(|v|*v>0)
        .fold((u16::MAX,0u16),|(lo,hi),v|(lo.min(v),hi.max(v)));
    if hi==0{return;}
    let lo=lo.saturating_sub(4)/5*5;
    let step=((hi.saturating_sub(lo)+4).div_ceil(20)*5).max(5);
    let hi=lo+step*4;
    let left=r.x+45.;
    let right=r.x+r.w-16.;
    let top=r.y+12.;
    let height=r.h-24.;
    let sy=|bpm:u16|top+height*f32::from(hi.saturating_sub(bpm).min(step*4))/f32::from(step*4);
    let ink=if theme::is_dark(p.bg){0xe0e0e5}else{0x303036};
    for n in 0..=4 {
        let v=lo+n*step;
        let y=sy(v);
        cv.fill(Rect::new(left,y,right-left,0.8),ink,37);
        cv.text(Font::Regular,13.,r.x+7.,y-7.,ink,&v.to_string());
    }
    let map=|i:usize,v:u16|(left+(right-left)*i as f32/(history.len()-1) as f32,sy(v));
    let avg:Vec<_>=history.iter().enumerate().filter(|(_,pair)|pair.1>0).map(|(i,&(_,v))|map(i,v)).collect();
    let pts:Vec<_>=history.iter().enumerate().filter(|(_,pair)|pair.0>0).map(|(i,&(v,_))|map(i,v)).collect();
    cv.polyline(&avg,1.3,ink,true);
    cv.polyline(&pts,2.4,p.accent,false);
    if let Some(&(x,y))=pts.last() {
        cv.dot(x,y,7.,theme::blend(p.panel,p.accent,0.28));
        cv.dot(x,y,4.,p.accent);
    }
}

fn repeat_label(r: u8) -> &'static str {
    match r {
        0x7F => "Daily",
        0x1F => "Wkday",
        0x60 => "Wkend",
        0x00 => "Once",
        _ => "Custom",
    }
}

fn parse_hm(s: &str) -> (u8, u8) {
    let (h, m) = s.trim().split_once(':').unwrap_or(("8", "0"));
    (h.parse::<u8>().unwrap_or(8).min(23), m.parse::<u8>().unwrap_or(0).min(59))
}

/// Renders `HiDPI` (1.25×) offscreen visual-audit BMPs for all pages + all 4 Screen Studio tabs (`--audit`).
pub fn render_audit_bmps() -> Result<(), String> {
    crate::config::AUDIT.store(true,std::sync::atomic::Ordering::Relaxed);
    let mut cv = Canvas::new()?;
    let mut snap = AppSnapshot::default();
    snap.hr.live = true;
    snap.hr.bpm = 78;
    snap.hr.avg_bpm = 76;
    snap.hr.min_bpm = 68;
    snap.hr.max_bpm = 92;
    snap.hr.hrv_ms = Some(54.0);
    snap.hr.history = (0..60).map(|i| {
        let x=i as f32;
        let bpm=(76. + 2.2*(x*0.7).sin()+4.*(x*0.26).sin()+1.3*(x*1.35).sin()).round() as u16;
        (if i==59{78}else{bpm},(76.+1.8*(x*0.2).sin()).round() as u16)
    }).collect();
    snap.watch.link = LinkState::Connected(Box::new(crate::watch::ConnectedWatch {
        name: "HUAWEI WATCH D3".into(),
        cipher: "AES-GCM",
        battery: Some(92),
        wear: crate::watch::WearState::OnWrist,
        bg_hr_active: true,
        info: crate::proto::ProductInfo { model: "Riva-B10".into(), firmware: "7.0.0.109".into(), ..Default::default() },
        screen: (408, 480),
        now_playing: "Playing · Delacey — Dream It Possible".into(),
        last_win_notif: "Telegram · Alice".into(),
        last_weather: "Москва · 0°C (live)".into(),
        gallery_max: 20,
        gallery_photos: vec![
            crate::proto::GalleryPhoto { index: 0, name: "1796708601850.png".into(), layout: 3, color: "#01FFFFFF".into() },
            crate::proto::GalleryPhoto { index: 1, name: "1796708745946.png".into(), layout: 3, color: "#01FFFFFF".into() },
        ],
        video_max: 11,
        faces: vec![
            crate::proto::InstalledFace { name: "2183837673".into(), version: "2.10.9014".into(), face_type: 0x1A, expand_type: 0, title: String::new() },
            crate::proto::InstalledFace { name: "2183837713".into(), version: "2.10.9014".into(), face_type: 0x2B, expand_type: 0, title: String::new() },
        ],
        ..Default::default()
    }));
    let inp = InputState { mx: -1.0, my: -1.0, down: false, pressed: false, clicked: false, wheel: 0.0, now: Instant::now() };
    let out_dir = std::path::Path::new("target/audit");
    let scale = 1.25f32;
    let pw = (LOGICAL_W * scale).round() as u32;
    let ph = (LOGICAL_H * scale).round() as u32;
    let pages: &[(Page, StudioTab, &str)] = &[
        (Page::Pulse, StudioTab::Bg, "pulse"),
        (Page::Pulse, StudioTab::Bg, "idle"),
        (Page::Pulse, StudioTab::Bg, "error"),
        (Page::Pulse, StudioTab::Bg, "radio"),
        (Page::Pulse, StudioTab::Bg, "windows"),
        (Page::Pulse, StudioTab::Bg, "request"),
        (Page::Pulse, StudioTab::Bg, "no-prompt"),
        (Page::Pulse, StudioTab::Bg, "no-device"),
        (Page::Pulse, StudioTab::Bg, "timeout"),
        (Page::Pulse, StudioTab::Bg, "pair-failed"),
        (Page::Pulse, StudioTab::Bg, "tools"),
        (Page::Device, StudioTab::Bg, "device"),
        (Page::Output, StudioTab::Bg, "output"),
        (Page::Alerts, StudioTab::Bg, "alerts"),
        (Page::Health, StudioTab::Bg, "health"),
        (Page::Studio, StudioTab::Bg, "studio-bg"),
        (Page::Studio, StudioTab::Clock, "studio-clock"),
        (Page::Studio, StudioTab::Widgets, "studio-widgets"),
        (Page::Studio, StudioTab::Layers, "studio-layers"),
        (Page::Studio, StudioTab::Wear, "studio-wear"),
        (Page::Faces, StudioTab::Bg, "faces"),
        (Page::Media, StudioTab::Bg, "media"),
        (Page::Contacts, StudioTab::Bg, "contacts"),
        (Page::Contacts, StudioTab::Bg, "touch-offline"),
        (Page::Contacts, StudioTab::Bg, "touch-solid"),
        (Page::Rules, StudioTab::Bg, "rules"),
        (Page::Rules, StudioTab::Bg, "rules-empty"),
        (Page::Pulse, StudioTab::Bg, "appearance"),
    ];
    for &(pg, stab, label) in pages {
        let mut st = UiState::new(Settings::default(), true);
        st.page = pg;
        st.studio_tab = stab;
        let mut snap=snap.clone();
        if label=="rules" {
            use crate::rules::{Rule,Source,Condition,Mapping};
            st.settings.contact.zones[0].enabled=true;
            st.settings.rules.rows.push(Rule{enabled:true,address:"/avatar/parameters/HeadPat".into(),..Rule::example(0)});
            st.settings.rules.rows.push(Rule{source:Source::Bpm,when:Condition::Change,kind:crate::config::OscParamType::Float,
                mapping:Mapping::Source,threshold:100.,address:"/lights/pulse".into(),..Rule::example(1)});
        }
        if label=="idle" {snap=AppSnapshot::default();}
        let stage=match label {
            "radio"=>Some(LinkState::Connecting("Opening RFCOMM.".into())),
            "windows"=>Some(LinkState::Pairing("Windows Bluetooth: awaiting pairing.".into())),
            "request"|"no-prompt"=>Some(LinkState::Pairing("Windows connected. Confirm on Watch D3 within 60 seconds.".into())),
            "timeout"=>Some(LinkState::Disconnected("Pair failed: Watch D3 did not confirm within 60 seconds. Windows pairing was kept.".into())),
            "pair-failed"=>Some(LinkState::Disconnected("Windows pairing failed: Authentication failed (9).".into())),
            "no-device"=>Some(LinkState::Disconnected("Windows pairing failed: No selected D3. Add it in Windows Bluetooth first.".into())),
            _=>None,
        };
        if let Some(link)=stage {
            snap=AppSnapshot::default();
            snap.watch.link=link;
            st.observe_connection(&snap.watch.link);
            st.connection.help=label=="no-prompt";
            st.settings.theme.background_opacity=20;
        }
        if label=="error" || label=="device" || label=="tools" {
            snap=AppSnapshot::default();
            snap.watch.link=LinkState::Disconnected("Watch idle (BT auth mismatch (WSA 10013, example))".to_owned());
            st.settings.theme.hue_shift=93;
        }
        if label=="tools" {st.overlay=Overlay::Tools;}
        if label=="touch-offline" {snap=AppSnapshot::default();st.settings.theme.index=1;}
        if label=="touch-solid" {st.settings.theme.reduce_transparency=true;}
        if label=="appearance" {st.overlay=Overlay::ThemeMenu;st.settings.theme.hue_shift=102;}
        cv.begin(pw, ph, scale, st.settings.theme.palette()[0]);
        let _ = st.render_and_update(&mut cv, &snap, inp);
        cv.save_bmp(&out_dir.join(format!("still-{label}.bmp")))?;
        if matches!(label,"contacts"|"touch-solid"){
            let (black,white)=crate::app::audit_composites(&cv)?;
            let name=if label=="contacts"{"backdrop"}else{"solid"};
            if (black==white)!=(label=="touch-solid"){return Err("Unexpected desktop alpha".into());}
            cv.save_composite(&out_dir.join(format!("still-{name}-black.bmp")),black)?;
            cv.save_composite(&out_dir.join(format!("still-{name}-white.bmp")),white)?;
        }
    }
    Ok(())
}



#[cfg(test)]
mod optical_tests {
    use super::*;
    #[test]
    fn background_opacity_is_separate_from_body_contrast() -> Result<(),String>{
        let mut cv=Canvas::new()?;
        let mut ui=UiState::new(Settings::parse("background_opacity=44\n"),false);
        assert!(ui.settings.serialize().contains("background_opacity=44\n"));
        assert_eq!(Settings::parse(&ui.settings.serialize()),ui.settings);
        ui.page=Page::Contacts;
        let snap=AppSnapshot::default();
        let mut render=|u:&mut UiState| {
            cv.begin(980,700,1.,u.settings.theme.palette()[0]);
            let _=u.render_and_update(&mut cv,&snap,InputState{mx:-1.,my:-1.,down:false,pressed:false,clicked:false,wheel:0.,now:Instant::now()});
            cv.pixels().to_vec()
        };
        let open=render(&mut ui);
        assert_eq!(render(&mut ui),open); // static frame must be deterministic
        assert!(open[315*980+7]>>24<160);
        assert!(open[34*980+214]>>24>=182);
        assert_eq!(open[460*980+571]>>24,255);
        assert_eq!(open[350*980+481]>>24,255);
        assert!(open[39*980+369]>>24>=180);
        assert_ne!(open[34*980+326],open[34*980+216]);
        ui.settings.theme.reduce_transparency=true;
        let solid=render(&mut ui);
        assert!(solid.iter().all(|px|px>>24==255));
        assert_eq!(solid[460*980+571],open[460*980+571]);
        Ok(())
    }

    #[test]
    fn independently_broken_routes_can_be_disabled_one_at_a_time() {
        let mut settings=Settings::default();
        for i in 0..2 {
            settings.rules.rows.push(crate::rules::Rule{enabled:true,source:crate::rules::Source::Zone(i),..crate::rules::Rule::example(i)});
        }
        let mut ui=UiState::new(settings,false);
        let mut row=ui.settings.rules.rows[0].clone();
        row.enabled=false;
        assert!(matches!(ui.apply_rule(row),UiAction::Save));
        assert!(!ui.settings.rules.rows[0].enabled);
    }
}

#[cfg(test)]
mod contrast_tests {
    use super::*;
    #[test]
    fn hue_keeps_all_preset_actions_and_warnings_readable() {
        for index in 0..7 {
            for hue_shift in -180..=180 {
                let t=theme::Theme{index,hue_shift,..Default::default()};
                let p=Paint::from(t);
                for fg in [p.fg,p.muted,p.accent,p.ok,p.warn,p.err] {
                    for bg in [p.bg,p.panel,p.raised] {
                        assert!(theme::ratio(fg,bg)>=4.5,"{index} {hue_shift} {fg:x} on {bg:x}");
                    }
                }
                assert!(theme::ratio(p.on_accent,p.accent)>=4.5);
            }
        }
    }

    #[test]
    fn impossible_custom_colors_have_a_safe_preview_without_data_loss() {
        let t=theme::Theme{index:6,custom:[0x777777,0xffffff,0x777777,0x777777],hue_shift:125,..Default::default()};
        let p=Paint::from(t);
        for bg in [p.bg,p.panel,p.raised] {
            for fg in [p.fg,p.muted,p.accent,p.warn,p.err]{
                assert!(theme::ratio(fg,bg)>=4.5);
            }
        }
        assert_eq!(t.custom[1],0xffffff);
    }
}

#[cfg(test)]
mod audio_entrypoint_test {
    use super::*;
    #[test]
    #[ignore="read-only live UI audit; set NYADES_D3_TEST_ADDRESS"]
    fn music_apps_detects_routes_and_arms_before_applying() -> Result<(),String> {
        let mac=std::env::var("NYADES_D3_TEST_ADDRESS").map_err(|e|e.to_string())?;
        let mut snap=AppSnapshot::default();
        snap.watch.link=LinkState::Connected(Box::new(crate::watch::ConnectedWatch{mac_str:mac,..Default::default()}));
        let mut ui=UiState::new(Settings::default(),false);ui.page=Page::Media;
        let mut cv=Canvas::new()?;
        let inp=InputState{mx:-1.,my:-1.,down:false,pressed:false,clicked:false,wheel:0.,now:Instant::now()};
        cv.begin(980,700,1.0,ui.settings.theme.palette()[0]);
        for _ in 0..50 {
            let _=ui.render_and_update(&mut cv,&snap,inp);
            if !ui.audio.busy(){break}
            std::thread::sleep(Duration::from_millis(20));
        }
        let sr=ui.audio.routes.get(crate::audio::Direction::Speaker).intent();
        let mr=ui.audio.routes.get(crate::audio::Direction::Mic).intent();
        assert!(sr.is_some() && mr.is_some());
        // First click on speaker button must only arm, never change the hardware.
        let hit=InputState{mx:225.,my:465.,clicked:true,..inp};
        let _=ui.render_and_update(&mut cv,&snap,hit);
        assert!(ui.confirm.as_ref().is_some_and(|(key,_)|key.starts_with("audio:Speaker:")));
        assert!(!ui.audio.busy());
        let _=ui.on_key(Key::AudioMic,None); // switches confirmation, still no native write
        assert!(ui.confirm.as_ref().is_some_and(|(key,_)|key.starts_with("audio:Mic:")));
        assert!(!ui.audio.busy());
        ui.confirm=None; ui.notice=Notice::Idle; snap.watch.account_linked=false; snap.watch.account_hint.clear();
        let _=ui.render_and_update(&mut cv,&snap,inp);
        cv.save_bmp(std::path::Path::new("target/audit/watch-audio.bmp"))?;
        snap.watch.link=LinkState::Disconnected("test".into());
        let _=ui.render_and_update(&mut cv,&snap,inp);
        assert!(ui.audio.routes.get(crate::audio::Direction::Mic).intent().is_none());
        Ok(())
    }
}

#[cfg(test)]
mod contact_entrypoint_tests {
    use super::*;

    fn fixture_snapshot(link: LinkState) -> AppSnapshot {
        AppSnapshot {
            hr: Default::default(),
            watch: crate::watch::WatchSnapshot { link, account_linked: false, account_hint: String::new() },
            vrchat_running: false,
            legacy_error:false,
            feedback:Default::default(),
            pkt_per_sec: 0.0,
            channels: Vec::new(),
            notice_seq: 0,
            notice: String::new(),
        }
    }

    #[test]
    fn hex_fields_require_a_complete_color_not_a_silently_truncated_string(){
        for value in ["#F","#ff badc0de","#ABFF128","##ABCDEF"] {
            let mut u=UiState::new(Settings::default(),false);
            u.overlay=Overlay::ColorPicker(3);
            let before=u.settings.theme;
            u.begin_edit(EditField::CustomHex,"#123456");
            u.on_key(Key::Paste,Some(value));
            u.commit_edit();
            assert_eq!(u.active_edit,Some(EditField::CustomHex));
            assert_eq!(u.edit_buf,value);
            assert_eq!(before,u.settings.theme);
        }
    }

    #[test]
    fn click_preview_never_applies_a_rule_and_drafts_do_not_change_live_routes()->Result<(),String> {
        let mut ui=UiState::new(Settings::default(),false);
        ui.page=Page::Rules;
        ui.settings.contact.zones[0].enabled=true;
        let mut cv=Canvas::new()?;
        let snap=fixture_snapshot(LinkState::default());
        let mut click=|ui:&mut UiState,mx:f32,my:f32| {
            cv.begin(980,700,1.,ui.settings.theme.palette()[0]);
            let p=InputState{mx,my,pressed:true,down:true,clicked:false,wheel:0.,now:Instant::now()};
            let _=ui.render_and_update(&mut cv,&snap,p);
            ui.render_and_update(&mut cv,&snap,InputState{pressed:false,down:false,clicked:true,..p})
        };
        let _=click(&mut ui,917.,106.); // draft enabled, not live
        let _=click(&mut ui,849.,502.); // dry preview
        assert!(ui.settings.rules.rows.is_empty() && !ui.settings.rules.live);
        assert!(matches!(ui.notice,Notice::Info(ref s) if s.contains("true") && s.contains("false")));
        assert!(matches!(click(&mut ui,881.,616.),UiAction::Save));
        assert!(ui.settings.rules.rows[0].enabled && !ui.settings.rules.live);
        let _=click(&mut ui,243.,103.); // live
        assert!(ui.settings.rules.live);
        let live=ui.settings.rules.clone();
        let _=click(&mut ui,494.,279.); // outgoing path
        let _=ui.on_key(Key::Paste,Some("/lamp"));
        let _=ui.on_key(Key::Enter,None);
        assert_eq!(live,ui.settings.rules);
        assert!(matches!(click(&mut ui,881.,616.),UiAction::Save));
        assert_eq!(ui.settings.rules.rows[0].address,"/lamp");
        Ok(())
    }

    #[test]
    fn hue_drag_reset_and_accessibility_toggles_work_through_the_native_entrypoint()->Result<(),String> {
        let mut ui=UiState::new(Settings::default(),false);
        let mut cv=Canvas::new()?;
        let snap=fixture_snapshot(LinkState::default());
        let mut click=|ui:&mut UiState,mx:f32,my:f32| {
            cv.begin(980,700,1.,ui.settings.theme.palette()[0]);
            let p=InputState{mx,my,pressed:true,down:true,clicked:false,wheel:0.,now:Instant::now()};
            let _=ui.render_and_update(&mut cv,&snap,p);
            ui.render_and_update(&mut cv,&snap,InputState{pressed:false,down:false,clicked:true,..p})
        };
        let _=click(&mut ui,810.,40.);
        assert_eq!(ui.overlay,Overlay::ThemeMenu);
        let _=click(&mut ui,784.,315.);
        assert!(ui.settings.theme.hue_shift>0);
        let _=click(&mut ui,804.,275.);
        assert_eq!(ui.settings.theme.hue_shift,0);
        let _=click(&mut ui,805.,368.);
        let _=click(&mut ui,805.,405.);
        assert!(ui.settings.theme.reduce_motion && ui.settings.theme.reduce_transparency);
        Ok(())
    }

    #[test]
    fn hue_changes_default_dark_not_status_and_roundtrips_old_settings() {
        let first=Settings::parse("theme=0\nosc_port=9050\n");
        let shifted=Settings::parse("theme=0\nosc_port=9050\nhue_shift=120\nreduce_motion=1\nreduce_transparency=1\n");
        let a=Paint::from(first.theme);
        let b=Paint::from(shifted.theme);
        assert_ne!(a.accent,b.accent);
        assert_eq!((a.err,a.warn,a.ok),(b.err,b.warn,b.ok));
        let save=shifted.serialize();
        assert!(save.contains("hue_shift=120"));
        assert!(save.contains("reduce_transparency=1"));
        assert!(save.contains("reduce_motion=1"));
        assert_eq!(Settings::parse(&save), shifted);
        assert_eq!(first.osc,shifted.osc);
    }

    #[test]
    fn no_invalid_port_commit_or_edit_loss_on_save()->Result<(),String> {
        let mut ui=UiState::new(Settings::default(),false);
        ui.page=Page::Contacts;
        ui.active_edit=Some(EditField::ContactPort);
        ui.edit_buf="0".into();
        ui.commit_edit();
        assert_eq!(ui.active_edit,Some(EditField::ContactPort));
        assert_eq!(ui.edit_buf,"0");
        assert!(matches!(ui.notice,Notice::Err(_)));
        assert_eq!(ui.settings.contact.port,9001);
        Ok(())
    }

    #[test]
    fn paste_into_a_just_focused_receiver_replaces_instead_of_appending() {
        let mut ui=UiState::new(Settings::default(),false);
        ui.begin_edit(EditField::ContactAddress(0),"/avatar/parameters/Test");
        let _=ui.on_key(Key::Paste,Some("/avatar/parameters/Replacement"));
        ui.commit_edit();
        assert_eq!(ui.settings.contact.zones[0].address,"/avatar/parameters/Replacement");
    }

    #[test]
    fn tab_does_not_replace_the_active_workspace() {
        let mut ui=UiState::new(Settings::default(),false);
        ui.page=Page::Contacts;
        let _=ui.on_key(Key::Tab,None);
        assert_eq!(ui.page,Page::Contacts);
    }

    #[test]
    fn typing_a_broken_port_never_turns_it_into_a_different_valid_one() {
        for input in ["123456","1e4","12б"] {
            let mut u=UiState::new(Settings::default(),false);
            u.begin_edit(EditField::ContactPort,"9001");
            for ch in input.chars(){u.on_char(ch);}
            u.commit_edit();
            assert_eq!(u.settings.contact.port,9001);
            assert_eq!(u.edit_buf,input);
            assert_eq!(u.active_edit,Some(EditField::ContactPort));
        }
        let mut u=UiState::new(Settings::default(),false);
        u.begin_edit(EditField::ContactPort,"9001");
        let _=u.on_key(Key::Paste,Some(" 9123 "));
        u.commit_edit();
        assert_eq!(u.settings.contact.port,9123);
    }

    #[test]
    fn moving_from_an_unavailable_button_to_ready_is_not_an_authorization()->Result<(),String> {
        let mut ui=UiState::new(Settings::default(),false);
        ui.page=Page::Contacts;
        let mut cv=Canvas::new()?;
        cv.begin(980,700,1.,ui.settings.theme.palette()[0]);
        let mut snap=fixture_snapshot(LinkState::default());
        let press=InputState{mx:670.,my:532.,down:true,pressed:true,clicked:false,wheel:0.,now:Instant::now()};
        let _=ui.render_and_update(&mut cv,&snap,press);
        snap.watch.link=LinkState::Connected(Box::new(crate::watch::ConnectedWatch{
            info:crate::proto::ProductInfo{model:"RIV-B10".into(),..Default::default()},..Default::default()
        }));
        let release=InputState{down:false,pressed:false,clicked:true,..press};
        assert!(matches!(ui.render_and_update(&mut cv,&snap,release),UiAction::None));
        Ok(())
    }

    #[test]
    fn connecting_has_cancel_and_no_stale_retry_from_release() -> Result<(), String> {
        let mut cv=Canvas::new()?;
        let mut ui=UiState::new(Settings::default(),false);
        let mut render=|ui:&mut UiState,link:LinkState,x:f32,y:f32,down:bool,clicked:bool|{
            let snap=fixture_snapshot(link);
            ui.sync(&snap);
            cv.begin(980,700,1.,ui.settings.theme.palette()[0]);
            ui.render_and_update(&mut cv,&snap,InputState{mx:x,my:y,pressed:down,down,clicked,wheel:0.,now:Instant::now()})
        };
        let pending=LinkState::Connecting("Opening Bluetooth".into());
        let _=render(&mut ui,pending.clone(),-1.,-1.,false,false);
        let _=render(&mut ui,pending.clone(),490.,465.,true,false);
        assert!(matches!(render(&mut ui,LinkState::default(),490.,465.,false,true),UiAction::None));
        let _=render(&mut ui,pending.clone(),-1.,-1.,false,false);
        let _=render(&mut ui,pending.clone(),490.,465.,true,false);
        assert!(matches!(render(&mut ui,pending.clone(),490.,465.,false,true),UiAction::Watch(WatchCmd::Disconnect)));
        assert!(matches!(ui.on_key(Key::Escape,None),UiAction::None));
        let _=render(&mut ui,LinkState::default(),-1.,-1.,false,false);
        let _=render(&mut ui,pending,-1.,-1.,false,false);
        ui.overlay=Overlay::Tools;
        assert!(matches!(ui.on_key(Key::Escape,None),UiAction::None));
        assert!(matches!(ui.on_key(Key::Escape,None),UiAction::Watch(WatchCmd::Disconnect)));
        Ok(())
    }

#[test]
fn minimal_home_and_primary_routes()->Result<(),String>{
    let mut ui=UiState::new(Settings::default(),false);
    let mut cv=Canvas::new()?;
    let snap=fixture_snapshot(LinkState::default());
    let mut render=|ui:&mut UiState,x:f32,y:f32,down:bool,clicked:bool|{
        cv.begin(980,700,1.,ui.settings.theme.palette()[0]);
        ui.render_and_update(&mut cv,&snap,InputState{mx:x,my:y,pressed:down,down,clicked,wheel:0.,now:Instant::now()})
    };
    let _=render(&mut ui,-1.,-1.,false,false);
    let _=render(&mut ui,490.,465.,true,false);
    assert!(matches!(render(&mut ui,490.,465.,false,true),UiAction::Watch(WatchCmd::Connect)));
    let _=render(&mut ui,658.,40.,true,false);
    let _=render(&mut ui,658.,40.,false,true);
    assert_ne!(ui.overlay,Overlay::None);
    let _=render(&mut ui,-1.,-1.,false,false);
    assert!(matches!(ui.on_key(Key::Escape,None),UiAction::None));
    assert_eq!(ui.overlay,Overlay::None);
    let _=render(&mut ui,-1.,-1.,false,false);
    for (x,page) in [(434.,Page::Contacts),(546.,Page::Rules),(322.,Page::Pulse)] {
        let _=render(&mut ui,x,40.,true,false);
        assert!(matches!(render(&mut ui,x,40.,false,true),UiAction::None));
        assert_eq!(ui.page,page);
        let _=render(&mut ui,-1.,-1.,false,false);
    }
    Ok(())
}

    #[test]
    fn contact_tab_selects_zone_edits_exact_path_and_only_tests_watch_on_click() -> Result<(), String> {
        let mut ui = UiState::new(Settings::default(), false);
        let mut cv = Canvas::new()?;
        let mut snap = fixture_snapshot(LinkState::Disconnected("fixture".into()));
        let now = Instant::now();
        let input = InputState { mx: 434.0, my: 40.0, down: false, pressed: false, clicked: true, wheel: 0.0, now };
        cv.begin(980, 700, 1.0, ui.settings.theme.palette()[0]);
        let mut click=|ui:&mut UiState, snap:&AppSnapshot, input:InputState| {
            let _=ui.render_and_update(&mut cv,snap,InputState{down:true,pressed:true,clicked:false,..input});
            ui.render_and_update(&mut cv,snap,input)
        };
        assert!(matches!(click(&mut ui,&snap,input),UiAction::None));
        assert_eq!(ui.page, Page::Contacts);
        assert!(!ui.settings.contact.active);
        assert!(ui.settings.contact.zones.iter().all(|r| !r.enabled));
        let _ = click(&mut ui,&snap, InputState { mx: 478.0, my: 418.0, ..input });
        assert!(ui.settings.contact.active);
        let _ = click(&mut ui,&snap, InputState { mx: 480.0, my: 131.0, ..input });
        assert!(ui.settings.contact.zones[0].enabled);
        assert!(!ui.settings.contact.zones[1].enabled);
        ui.active_edit = Some(EditField::ContactAddress(0));
        "/avatar/parameters/OnlyThis$Head".clone_into(&mut ui.edit_buf);
        ui.commit_edit();
        assert_eq!(ui.settings.contact.zones[0].address, "/avatar/parameters/OnlyThis$Head");
        let button = InputState { mx: 670.0, my: 532.0, ..input };
        assert!(matches!(click(&mut ui,&snap, button), UiAction::None));
        snap.watch.link = LinkState::Connected(Box::new(crate::watch::ConnectedWatch {
            info: crate::proto::ProductInfo { model: "RIV-B10".into(), ..Default::default() },
            ..Default::default()
        }));
        assert!(matches!(click(&mut ui,&snap, button), UiAction::TestTouch(0)));
        Ok(())
    }
}
