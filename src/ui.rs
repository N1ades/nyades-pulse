//! Stillmirror-grade frameless `HiDPI` UI for Nyades Pulse.
//! Zero boxes-in-boxes (max 1 surface nesting level), integrated 54px draggable studio titlebar,
//! generous readable typography (13.5–14px body, 20px Brand headlines), strict discriminated unions.

mod focus;
mod liquid;
mod home;
mod shell;
mod connection;
mod account;
mod input_fields;
mod touch;
mod custom_output;
mod history_view;
mod timeline;
mod pulse_intervals;
mod motion;
mod call_test;
mod onboarding;
mod studio_sync;
#[cfg(all(test, feature = "study"))]
mod studio_ranges;
use crate::canvas::{Canvas, Font, Rect};
use crate::config::{OscFlags, RouteMode, Settings, WATCH_LOCALES, WatchFlags};
use crate::contact::{BODY_ZONES, ContactStatus};
use crate::proto::{GalleryWidget, NotifStyle, WatchAlarm, WatchFaceLayout};
use crate::runtime::AppSnapshot;
use crate::studio::{self, BgKind, COLOR_SWATCHES, FrameKind, ScreenDesign, ScreenMode};
use crate::theme;
use crate::watch::{LinkState, TransferState, WatchCmd};
use crate::win::{CropSpec, HwtPreview};
use std::time::{Duration, Instant};

pub const LOGICAL_W:f32=980.;
pub const RAIL:f32=240.;
pub const OUTER_W:f32=LOGICAL_W+RAIL;
pub const LOGICAL_H: f32 = 700.0;
const PAGES:[Page;11]=[Page::Pulse,Page::Contacts,Page::Output,Page::History,Page::Device,Page::Alerts,Page::Health,Page::Media,Page::Motion,Page::Studio,Page::Faces];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Pulse,
    Contacts,
    Device,
    Output,
    History,
    Alerts,
    Health,
    Studio,
    Faces,
    Media,
    Motion,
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
    CallOn, CallGap, CallCount, IntervalNumber,
    ContactThreshold,
    ContactHold,
    ContactAddress(usize),
    CustomOsc(usize),
    NormMax,
    ChatboxTpl,
    NotifTitle,
    NotifBody,
    WeatherCity,
    AlarmTime,
    AlarmLabel,
    AccountId,
    CustomHex,
    ClockHex,
    StudioText,
    BridgeHost,
    BridgePort,
    BridgePin,
}

impl EditField {
    fn strict(self)->bool {
        matches!(self,Self::AccountId|Self::ContactAddress(_)|Self::ContactPort|Self::ContactCooldown
            |Self::ContactThreshold|Self::ContactHold|Self::OscDest|Self::CustomHex|Self::ClockHex
            |Self::CustomOsc(_)|Self::NormMax|Self::CallOn|Self::CallGap|Self::CallCount|Self::IntervalNumber)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Overlay {
    None,
    ThemeMenu,
    Tools,
    Updates,
    ColorPicker(usize),
    CallTest,
    Onboarding(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FaceTab {
    Photo,
    Video,
}

#[derive(Clone, Debug)]
pub enum UiAction {
    None,
    ZeroTrackerWatch,
    CalibrateTrackerTpose,
    InstallVrDriver,
    DragWindow,
    Minimize,
    Hide,
    Quit,
    Save,
    ToggleStartup,
    ResetStats,
    OpenFolder,
    OpenBluetooth,
    OpenGitHub,
    OpenReleases,
    CheckUpdates,
    InstallUpdate(String),
    PickStudioImage,
    PickStudioVideo,
    PickStudioSticker,
    PickLastVrchatPhoto,
    InstallFfmpeg,
    ExportPulseFace,
    ImportPulseFace,
    DropFile(String),
    PickHwt,
    PickMusic,
    PickApp,
    ExportVrcFury,
    OptimizeBluetooth,
    ExportHealthCsv,
    ToggleMiniWidget,
    Ble(crate::ble_hr::BleCmd),
    Watch(WatchCmd),
    TestTouch(usize,u64),
    StartCall(u64),
    StopCall(u64),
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
pub(super) struct Paint {
    pub(super) bg: u32,
    pub(super) panel: u32,
    pub(super) raised: u32,
    pub(super) fg: u32,
    pub(super) muted: u32,
    pub(super) accent: u32,
    pub(super) on_accent: u32,
    pub(super) line: u32,
    pub(super) edge: u32,
    pub(super) ok: u32,
    pub(super) warn: u32,
    pub(super) err: u32,
    pub(super) solid: bool,
    pub(super) still: bool,
    pub(super) lg: crate::theme::LgPaint,
}

impl Paint {
    pub(super) fn from_theme_and_acc(
        t: theme::Theme,
        acc: crate::canvas::Accessibility,
        rg_fallback: bool,
    ) -> Self {
        let base = Self::from(t);
        let lg = crate::theme::LgPaint::from_theme(t, acc, !rg_fallback);
        let wc = if acc.high_contrast {
            theme::ink(base.bg)
        } else {
            base.fg
        };
        Self {
            solid: rg_fallback || base.solid || acc.solid || acc.high_contrast,
            still: rg_fallback || base.still || acc.still || acc.high_contrast,
            fg: wc,
            muted: if acc.high_contrast { wc } else { base.muted },
            edge: if acc.high_contrast { wc } else { base.edge },
            lg,
            ..base
        }
    }
}

impl From<theme::Theme> for Paint {
    fn from(t: theme::Theme) -> Self {
        let [bg, panel, fg, accent] = t.palette();
        let dark=theme::is_dark(panel);
        let raised=theme::blend(panel,fg,if dark {0.10}else{0.065});
        let layers=[panel,bg,raised];
        let read=|c|theme::legible(c,&layers);
        let accent=read(accent);
        let lg = crate::theme::LgPaint::from_theme(t, crate::canvas::Accessibility::default(), true);
        Self {
            bg,panel,raised,fg:read(fg),
            // Secondary labels still carry settings, alarms and units. Allow a
            // margin for a light/dark window behind the panel, not just its
            // perfectly opaque base swatch. Never overwrite the user's palette.
            muted:read(theme::blend(panel,fg,if t.background_opacity<42 {0.945}
                else if dark {0.752}else{0.737})),
            accent,on_accent:theme::ink(accent),
            line:theme::blend(panel,fg,if dark{0.108}else{0.111}),
            edge:theme::blend(panel,fg,0.34),
            ok:read(if dark {0x69e1ac}else{0x086742}),
            warn:read(if dark {0xffcc75}else{0x834500}),
            err:read(if dark {0xff949d}else{0xb01937}),
            solid:t.reduce_transparency,still:t.reduce_motion,
            lg,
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
    pub updater: crate::updater::Snapshot,
    pub(crate) appearance: liquid_glass_win::ui::AppearanceState,
    pub(crate) ui_kit: liquid_glass_win::ui::UiKit,
    pub(crate) ime_preedit: String,
    pub(crate) raw_press: (f32, f32),
    appearance_undo: Option<theme::Theme>,
    color_slot: usize,
    audio: crate::audio::Panel,
    audio_tip: Option<(f32, String)>,
    audio_last_dir: Option<crate::audio::Direction>,
    pub(crate) bt_health: crate::bt_health::BtHealth,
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
    touch_map:touch::BodyMap,
    test_capture:Option<(usize,String,u64)>,
    pub(crate) call_queued: bool,
    call_press: Option<u64>,
    touch_demo:Option<String>,
    custom_page:usize,
    custom_picker:Option<usize>,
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
    pub(crate) history:history_view::HistoryView,
    pub(crate) timeline:timeline::Timeline,
    interval:pulse_intervals::Panel,
    pub(crate) motion:motion::Panel,
    pub(crate) thumbs:studio::thumbs::Thumbnails,
    slot_target:Option<(u64,bool,String)>,
    layout_scope:Option<u64>,
    pub(crate) layout_auto:studio::layout_auto::LayoutAuto,
    pub studio: ScreenDesign,
    pub studio_tab: StudioTab,
    wear: crate::wear_layout::Design,
    pub studio_corner: usize, // 0=TL, 1=TR, 2=BL, 3=BR
    pub studio_media_src: (String, u32, u32, Vec<u8>),
    pub studio_player: studio::preview::Player,
    studio_matte: (u64,Vec<u8>),
    pub studio_sticker_src: (String, u32, u32, Vec<u8>),
    pub studio_preview: (u64, usize, Vec<u8>),
    pub ffmpeg_was_installing: bool,
    pub paired_watches: Vec<(u64, String)>,
    pub paired_watches_checked: bool,
    pub ble_selected: usize,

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
        self.studio_player.clear();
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

    pub fn handle_dropped_file(&mut self, path: String) -> UiAction {
        let ext = std::path::Path::new(&path)
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        match ext.as_str() {
            "pulseface" => {
                #[cfg(feature = "study")]
                {
                    self.page = Page::Studio;
                    self.set_info("Simulation · .pulseface import stays in memory.");
                    UiAction::None
                }
                #[cfg(not(feature = "study"))]
                match std::fs::read_to_string(&path)
                    .map_err(|e| format!("Read .pulseface: {e}"))
                    .and_then(|raw| studio::import_pulseface_json(&raw, &self.studio))
                {
                    Ok(design) => {
                        self.studio_player.clear();
                        self.studio = design;
                        self.studio_preview.0 = 0;
                        self.page = Page::Studio;
                        self.set_ok(format!("Imported watch face preset \"{}\".", self.studio.name));
                        UiAction::None
                    }
                    Err(e) => {
                        self.set_err(e);
                        UiAction::None
                    }
                }
            }
            "mp4" | "webm" | "mov" | "mkv" | "avi" => {
                self.page = Page::Studio;
                self.studio_tab = StudioTab::Bg;
                self.set_studio_video(path);
                self.set_info("Dropped video into Screen Studio · drag preview to crop & push.");
                UiAction::None
            }
            "gif" => {
                self.page = Page::Studio;
                self.studio_tab = StudioTab::Bg;
                if crate::ffmpeg_setup::is_available() {
                    self.set_studio_video(path);
                    self.set_info("Dropped GIF into Screen Studio as Video Screen.");
                } else {
                    self.set_studio_image(path);
                    self.set_info("Dropped GIF as static image · install FFmpeg in Studio for animated Video Screen.");
                }
                UiAction::None
            }
            "png" | "jpg" | "jpeg" | "webp" | "bmp" => {
                if self.page == Page::Studio && self.studio_tab == StudioTab::Layers {
                    self.set_studio_sticker(path);
                    self.set_info("Dropped PNG sticker into Screen Studio Layers.");
                } else {
                    self.page = Page::Studio;
                    self.studio_tab = StudioTab::Bg;
                    self.set_studio_image(path);
                    self.set_info("Dropped image into Screen Studio · drag preview to crop or scroll to zoom.");
                }
                UiAction::None
            }
            "hwt" => {
                self.page = Page::Faces;
                self.hwt_path = path;
                self.set_info("Dropped .hwt watch face · ready to Replace Slot.");
                UiAction::None
            }
            "mp3" | "wav" | "aac" | "m4a" | "flac" | "ogg" | "opus" => {
                self.page = Page::Media;
                self.set_info("Uploading dropped audio track to watch…");
                UiAction::Watch(WatchCmd::UploadMusic(path))
            }
            "hap" => {
                self.page = Page::Media;
                self.set_info("Installing dropped watch app…");
                UiAction::Watch(WatchCmd::InstallApp(path))
            }
            _ => {
                self.set_info("Drop a photo, GIF/MP4, .pulseface, .hwt, or audio file.");
                UiAction::None
            }
        }
    }

    fn studio_render_hash(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.studio.bg_kind.key().hash(&mut h);
        self.studio.bg_path.hash(&mut h);
        self.studio.bg_color_a.hash(&mut h);
        self.studio.bg_color_b.hash(&mut h);
        self.studio.bg_dim.hash(&mut h);
        self.studio.clock_back.hash(&mut h);
        self.studio.widgets_back.hash(&mut h);
        self.studio.layout.style.hash(&mut h);
        self.studio.layout.size.hash(&mut h);
        self.studio.layout.pos.hash(&mut h);
        for w in self.studio.layout.widgets { w.key().hash(&mut h); }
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

    pub(crate) fn ensure_studio_preview(&mut self, now: Instant, w:u32,h:u32) {
        self.studio_player.tick(&self.studio,now);
        if self.studio.bg_kind==BgKind::Image&&!self.studio.bg_path.is_empty(){
            if self.studio_media_src.0!=self.studio.bg_path {
                let (sw,sh,data)=crate::win::load_image_bgra_source(std::path::Path::new(&self.studio.bg_path)).unwrap_or_default();
                self.studio_media_src=(self.studio.bg_path.clone(),sw,sh,data);
            }
        }else{self.studio_media_src=Default::default();}

        if self.studio.sticker.visible() {
            if self.studio_sticker_src.0 != self.studio.sticker.path {
                let (sw, sh, raw) = crate::win::load_image_bgra_source(std::path::Path::new(&self.studio.sticker.path))
                    .unwrap_or_else(|_| (0, 0, Vec::new()));
                self.studio_sticker_src = (self.studio.sticker.path.clone(), sw, sh, raw);
                self.studio_preview.0 = 0;
            }
        } else if !self.studio_sticker_src.0.is_empty() {
            self.studio_sticker_src = (String::new(), 0, 0, Vec::new());
        }

        let hash=self.studio_render_hash();
        let fidx=self.studio_player.serial;
        let key=hash^(u64::from(w)<<32)^u64::from(h);
        if self.studio_preview.0==key&&self.studio_preview.1==fidx&&!self.studio_preview.2.is_empty(){return}
        let sticker=(!self.studio_sticker_src.3.is_empty())
            .then_some((self.studio_sticker_src.1,self.studio_sticker_src.2,self.studio_sticker_src.3.as_slice()));
        let mut pixels=if let Some(source)=self.studio_player.current.as_deref(){
            source.clone()
        }else if self.studio.bg_kind==BgKind::Video {
            vec![0u8;408*480*4]
        }else{
            let media=(!self.studio_media_src.3.is_empty())
                .then_some((self.studio_media_src.1,self.studio_media_src.2,self.studio_media_src.3.as_slice()));
            studio::render_background_bgra(&self.studio,media,408,480)
        };
        if self.studio.has_overlay(){
            if self.studio_matte.0!=hash||self.studio_matte.1.is_empty(){
                self.studio_matte=(hash,studio::render_overlay_bgra(&self.studio,sticker,408,480));
            }
            for (dst,s) in pixels.chunks_exact_mut(4).zip(self.studio_matte.1.chunks_exact(4)){
                if s[3]>0{crate::canvas::blend_bgra_over(dst,s[0],s[1],s[2],s[3]);}
            }
        }
        self.studio_preview=(key,fidx,studio::preview::fit(&pixels,w,h));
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
        let studio = studio::load_draft();
        let onboarding_done = settings.onboarding_done;
        Self {
            page: Page::Pulse,
            settings,
            startup,
            overlay: if onboarding_done { Overlay::None } else { Overlay::Onboarding(0) },
            updater: crate::updater::Snapshot::default(),
            appearance: liquid_glass_win::ui::AppearanceState::default(),
            ui_kit: liquid_glass_win::ui::UiKit::new(),
            ime_preedit: String::new(),
            raw_press: (-999.0, -999.0),
            appearance_undo: None,
            color_slot: 3,
            audio: crate::audio::Panel::default(),
            audio_tip: None,
            audio_last_dir: None,
            bt_health: crate::bt_health::check(),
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
            touch_map:Default::default(),
            test_capture:None,
            call_queued:false, call_press:None,
            touch_demo:None,
            custom_page:0,
            custom_picker:None,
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
            interval:Default::default(),
            motion:Default::default(),
            history:Default::default(),timeline:Default::default(),thumbs:Default::default(),slot_target:None,layout_scope:None,layout_auto:Default::default(),
            studio,
            studio_tab: StudioTab::Bg,
            wear: crate::wear_layout::Design::default(),
            studio_corner: 0,
            studio_media_src: (String::new(), 0, 0, Vec::new()),
            studio_sticker_src: (String::new(), 0, 0, Vec::new()),
            studio_preview: (0, 0, Vec::new()),
            ffmpeg_was_installing: false,
            paired_watches: Vec::new(),
            paired_watches_checked: false,
            ble_selected: 0,
            studio_player: Default::default(), studio_matte:Default::default(),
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
        self.interval.sync(snap);
        self.motion.sync(snap);
        if snap.tracker.calibration_seq != self.motion.last_cal_seq {
            self.motion.last_cal_seq = snap.tracker.calibration_seq;
            if snap.tracker.learned_watch_axis.is_some() || snap.tracker.note.contains("cleared") {
                self.settings.tracker.watch_axis_q14 = snap.tracker.learned_watch_axis;
            }
            if let Some((sh, up, fa, wf)) = snap.tracker.calibrated_arm {
                self.settings.tracker.shoulder_width_mm = sh;
                self.settings.tracker.upper_arm_mm = up;
                self.settings.tracker.forearm_mm = fa;
                if wf.is_some() {
                    self.settings.tracker.waist_fwd_q14 = wf;
                }
            }
            if !snap.tracker.note.is_empty() {
                let msg = snap.tracker.note.clone();
                self.notice = if msg.contains("failed") {
                    Notice::Err(msg)
                } else if msg.contains("calibrated") {
                    Notice::Ok(msg)
                } else {
                    Notice::Info(msg)
                };
            }
        }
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
        if self.overlay == Overlay::ThemeMenu && self.appearance.hex_edit.is_some() {
            self.on_appearance_char(ch, Instant::now());
            return;
        }
        if self.active_edit.is_some() && !ch.is_control() {
            self.insert_edit(ch.encode_utf8(&mut [0; 4]));
        }
    }

    pub(crate) fn on_appearance_char(&mut self, ch: char, now: Instant) {
        if let Some(ed) = self.appearance.hex_edit.as_mut()
            && ed.insert_char(ch, now)
        {
            self.appearance.sync_live_hex(&mut self.settings.theme);
        }
    }

    pub(crate) fn on_appearance_key(&mut self, key: liquid_glass_win::window::Key, now: Instant) {
        use liquid_glass_win::ui::EditKeyOutcome;
        use liquid_glass_win::window::Key as LgKey;
        if let Some(ed) = self.appearance.hex_edit.as_mut() {
            match ed.on_key(key, now) {
                EditKeyOutcome::Commit => {
                    let _ = self.appearance.commit_hex(&mut self.settings.theme);
                }
                EditKeyOutcome::Cancel => {
                    self.appearance.hex_edit = None;
                }
                EditKeyOutcome::Modified => {
                    let _ = self.appearance.sync_live_hex(&mut self.settings.theme);
                }
                EditKeyOutcome::Ignored => {}
            }
            return;
        }
        if key == LgKey::Escape {
            if self.appearance.handle_escape() {
                self.ui_kit.focus.clear();
                self.overlay = Overlay::None;
            }
            return;
        }
        let _ = self.ui_kit.focus.on_key(key, false);
    }

    pub(crate) fn audio_busy(&self) -> bool {
        self.audio.busy() || self.audio.retry_due(Instant::now())
    }

    pub fn on_key(&mut self, key: Key, clip: Option<&str>) -> UiAction {
        if self.overlay == Overlay::ThemeMenu {
            use liquid_glass_win::window::Key as LgKey;
            let now = Instant::now();
            if key == Key::Paste
                && let Some(txt) = clip
                && let Some(ed) = self.appearance.hex_edit.as_mut()
            {
                if ed.insert_str(txt, now) {
                    let _ = self.appearance.sync_live_hex(&mut self.settings.theme);
                }
                return UiAction::None;
            }
            let lg_key = match key {
                Key::Backspace => Some(LgKey::Backspace),
                Key::Enter => Some(LgKey::Enter),
                Key::Escape => Some(LgKey::Escape),
                Key::Tab => Some(LgKey::Tab),
                Key::BackTab => Some(LgKey::BackTab),
                Key::Paste => Some(LgKey::Paste),
                Key::SelectAll => Some(LgKey::SelectAll),
                Key::Space => Some(LgKey::Space),
                Key::Left => Some(LgKey::Left),
                Key::Right => Some(LgKey::Right),
                Key::Home => Some(LgKey::Home),
                Key::End => Some(LgKey::End),
                _ => None,
            };
            if let Some(k) = lg_key {
                self.on_appearance_key(k, now);
            }
            return UiAction::None;
        }
        if self.page==Page::Media && self.overlay==Overlay::None && self.active_edit.is_none() {
            match key {
                Key::AudioSpeaker=>self.audio_toggle(crate::audio::Direction::Speaker),
                Key::AudioMic=>self.audio_toggle(crate::audio::Direction::Mic),
                Key::AudioRefresh=>self.audio.run(None), _=>{}
            }
        }
        match key {
            Key::Escape => {
                if self.overlay==Overlay::CallTest {
                    self.close_call_sheet();
                    return UiAction::None;
                }
                if self.active_edit.is_some() {
                    self.active_edit = None;
                    self.focus.edit_rect=None;
                    self.focus.selected=false;
                    self.edit_buf.clear();
                } else if self.overlay != Overlay::None {
                    self.focus.cancel();
                    self.overlay = Overlay::None;
                } else if self.page==Page::History && std::mem::take(&mut self.history.picker){
                    self.focus.cancel();
                } else if self.page==Page::Output && self.custom_picker.take().is_some(){
                    self.focus.cancel();
                } else if self.page==Page::Studio&&self.layout_auto.next_due().is_some(){
                    self.cancel_layout();
                } else if self.page==Page::Pulse && self.interval.open{
                    self.interval.leave();self.focus.cancel();
                } else if self.page==Page::Pulse && self.timeline.unpin(){
                    self.focus.cancel();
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
                    if txt.chars().any(char::is_control) {
                        if self.active_edit==Some(EditField::AccountId){self.account_draft.clear();self.edit_buf.clear();self.focus.selected=true;}
                        self.set_err("Paste one line without control characters.");
                    } else {
                        self.insert_edit(txt);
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
        let ripple=self.page==Page::Contacts && self.overlay==Overlay::None && self.touch_map.ripple.is_some();
        let nav=!self.focus.by_keyboard && self.lens_pos>=0. && (self.lens_pos-target).abs()>0.002;
        let kit = self.overlay == Overlay::ThemeMenu
            && self.ui_kit.wants_animation(self.appearance.hex_edit.as_ref());
        !self.settings.theme.reduce_motion && (ripple || nav || kit)
    }
    pub(crate) fn connection_busy(&self) -> bool {
        self.connection.phase.busy()
    }
    pub(crate) fn settle_key(&self)->bool { self.focus.activate }
    fn open_call_sheet(&mut self) {
        self.focus.cancel();
        self.call_press=None;
        self.notice=Notice::Idle;
        self.overlay=Overlay::CallTest;
    }
    fn close_call_sheet(&mut self) {
        self.focus.cancel();
        self.call_press=None;
        self.active_edit=None;
        self.edit_buf.clear();
        self.overlay=Overlay::None;
    }
    pub fn window_blur(&mut self){
        self.interval.press=None;
        if self.overlay==Overlay::CallTest { self.close_call_sheet(); }
        self.focus.blur();
        self.ui_kit.release_drags();
        self.ui_kit.focus.blur();
        self.test_capture=None;
        self.drag_slider=None;
        self.drag_crop=None;
        self.confirm=None;
    }

    fn edit_error(&self,field:EditField,value:&str)->Option<&'static str>{
        let val=value.trim();
        if field.encoded_chars().is_some_and(|max| field.encoder_input(value).chars().nth(max).is_some()) {
            return Some("This exceeds the Pulse encoder limit shown in the field. Shorten it or press Esc.");
        }
        if field == EditField::AlarmTime && input_fields::alarm_time(val).is_none() {
            return Some("Use 24-hour time, for example 08:05 or 23:59.");
        }
        match field {
            EditField::IntervalNumber if self.interval.parse(val).is_none()=>Some("Use a positive whole number that fits the timer."),
            EditField::CallOn if !matches!(val.parse::<u32>(),Ok(1..)) =>Some("Enter a positive duration in whole milliseconds."),
            EditField::CallGap if val.parse::<u32>().is_err() =>Some("Use whole milliseconds, 0 or more. Check for overflow."),
            EditField::CallCount if !matches!(val.parse::<u32>(),Ok(1..=crate::call::timer::MAX_REPEATS)) =>
                Some("Enter 1 to 65,536 pulses. Each needs its own 16-bit call ID."),
            EditField::NormMax if !matches!(val.parse::<u16>(),Ok(1..)) =>Some("Use a positive BPM value (1 to 65535)."),
            EditField::AccountId if !val.is_empty() && (!(6..=32).contains(&val.len()) || !val.bytes().all(|b|b.is_ascii_digit()))=>
                Some("Use 6 to 32 digits for the Huawei ID. Esc cancels."),
            EditField::CustomHex|EditField::ClockHex=>{
                let code=val.strip_prefix('#').unwrap_or(val);
                if code.len()==6 && code.as_bytes().iter().all(u8::is_ascii_hexdigit){None}
                else {Some("Use six hex digits, for example #6DDBDA. Esc cancels.")}
            },
            EditField::CustomOsc(i)=>self.custom_error(i,value),
            EditField::ContactPort=>match val.parse::<u16>() {
                Ok(n @ 1..) if n!=self.settings.osc.port=>None,
                Ok(1..)=>Some("Use a different port for touch input and OSC output."),
                _=>Some("Enter a port from 1 to 65535."),
            },
            EditField::ContactCooldown | EditField::ContactHold if val.parse::<u64>().is_err()=>
                Some("Enter whole milliseconds, 0 or more. Check for overflow."),
            EditField::ContactThreshold if !matches!(val.parse::<u8>(),Ok(0..=100))=>Some("Enter a percentage from 0 to 100."),
            EditField::ContactAddress(i)=>{
                let mut cfg=self.settings.contact.clone();
                if val.len() > crate::contact::MAX_PATH_BYTES {
                    return Some("This path cannot fit the 2048-byte OSC input buffer.");
                }
                if !cfg.set_address(i,val) {Some("Use a unique, exact /avatar/parameters/... address. Esc cancels.")}
                else if crate::osc::legacy_writes(&self.settings.osc,val) {Some("A Pulse pack writes this path. Use a different receiver.")}
                else {None}
            },
            EditField::OscDest=>{
                let Some((host,port))=val.rsplit_once(':') else {return Some("Enter host:port, for example 127.0.0.1:9000.")};
                if !input_fields::host(host) {Some("Use IPv4 or a DNS host (63 per label, 253 total before a final dot).")}
                else if !matches!(port.parse::<u16>(),Ok(1..)) { Some("Use a UDP port from 1 to 65535.") }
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
            EditField::IntervalNumber => if let Ok(v)=val.parse(){self.interval.value=v;self.interval.press=None;self.notice=Notice::Idle;},
            EditField::CallOn => if let Ok(v)=val.parse(){self.settings.call.on_ms=v;self.notice=Notice::Idle;},
            EditField::CallGap => if let Ok(v)=val.parse(){self.settings.call.gap_ms=v;self.notice=Notice::Idle;},
            EditField::CallCount => if let Ok(v)=val.parse(){self.settings.call.repeats=v;self.notice=Notice::Idle;},
            EditField::OscDest => {
                if let Some((h, p)) = val.trim().rsplit_once(':')
                    && let Ok(port) = p.parse::<u16>()
                    && port > 0
                {
                    if !h.is_empty() { h.clone_into(&mut self.settings.osc.host); }
                    self.settings.osc.port = port;
                }
            }
            EditField::CustomOsc(i)=>self.custom_edit(i,&val),
            EditField::NormMax => if let Ok(n @ 1..)=val.parse(){ self.settings.osc.norm_max=n; },
            EditField::ContactPort => match val.parse::<u16>() {
                Ok(port @ 1..) => self.settings.contact.port = port,
                _ => self.set_err("Enter an OSC port from 1 to 65535."),
            },
            EditField::ContactCooldown => if let Ok(ms)=val.parse(){self.settings.contact.cooldown_ms=ms;},
            EditField::ContactHold => if let Ok(ms)=val.parse(){self.settings.contact.hold_ms=ms;},
            EditField::ContactThreshold => if let Ok(pct @ 0..=100)=val.parse(){self.settings.contact.threshold_pct=pct;},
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
                let slot = match self.overlay {
                    Overlay::ColorPicker(slot) => Some(slot),
                    Overlay::ThemeMenu => Some(self.color_slot),
                    _ => None,
                };
                if let Some(slot) = slot
                    && let Ok(c) = u32::from_str_radix(val.trim().trim_start_matches('#'), 16)
                    && let Some(dst) = self.settings.theme.custom.get_mut(slot)
                {
                    *dst = c & 0x00FF_FFFF;
                    self.settings.theme.index = 6;
                }
            }
            EditField::ClockHex => {
                if let Ok(c) = u32::from_str_radix(val.trim().trim_start_matches('#'), 16) {
                    let previous=self.studio.layout.clone();
                    self.studio.set_clock_rgb(c & 0x00FF_FFFF);
                    if self.page==Page::Studio&&self.studio_tab==StudioTab::Clock{
                        self.layout_auto.edit(&previous,&self.studio.layout,Instant::now());
                    }
                }
            }
            EditField::StudioText => {
                self.studio.text.text = val.trim().to_owned();
            }
            EditField::BridgeHost => {
                val.trim().clone_into(&mut self.settings.watch.bridge_host);
            }
            EditField::BridgePort => {
                if let Ok(port @ 1..) = val.trim().parse::<u16>() {
                    self.settings.watch.bridge_port = port;
                } else {
                    self.set_err("Enter a Phone Bridge port from 1 to 65535.");
                }
            }
            EditField::BridgePin => {
                self.settings.watch.bridge_pin = val
                    .chars()
                    .filter(char::is_ascii_digit)
                    .take(8)
                    .collect();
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
        self.observe_layout_scope(snap.watch.link.connected());
        let was_audio_busy = self.audio.busy();
        let audio_prefs = crate::audio::Prefs {
            speaker: self.settings.watch.audio_speaker,
            mic: self.settings.watch.audio_mic,
        };
        let connected_audio = snap
            .watch
            .link
            .connected()
            .filter(|_| self.settings.watch.device_mode == crate::config::DeviceMode::HuaweiWatch)
            .map(|v| (v.mac_str.as_str(), v.layout_session));
        self.audio.sync(connected_audio, audio_prefs);
        if was_audio_busy && !self.audio.busy() {
            if let Some(dir) = self.audio_last_dir.take() {
                if self.audio.note == "Windows confirmed the change."
                    || self.audio.note.starts_with("Simulated audio")
                {
                    if let crate::audio::Route::Ready { enabled, .. } = self.audio.routes.get(dir) {
                        match dir {
                            crate::audio::Direction::Speaker => {
                                self.settings.watch.audio_speaker = Some(*enabled);
                            }
                            crate::audio::Direction::Mic => {
                                self.settings.watch.audio_mic = Some(*enabled);
                            }
                        }
                    }
                    if self.audio.note == "Windows confirmed the change." {
                        let lang = self.settings.language;
                        let title = crate::i18n::tr(
                            lang,
                            match dir {
                                crate::audio::Direction::Speaker => "Sound to watch",
                                crate::audio::Direction::Mic => "Watch microphone",
                            },
                        );
                        self.set_ok(format!("{title}: {}", self.audio.routes.get(dir).label()));
                    }
                } else if !self.audio.note.is_empty() {
                    self.set_err(self.audio.note.clone());
                }
            } else {
                #[cfg(not(feature = "study"))]
                if connected_audio.is_some() {
                    let adopted = crate::audio::adopt_disabled_prefs(&self.audio.routes, audio_prefs);
                    if adopted != audio_prefs {
                        self.settings.watch.audio_speaker = adopted.speaker;
                        self.settings.watch.audio_mic = adopted.mic;
                    }
                }
                if !self.audio.note.is_empty() && !self.audio.note.starts_with("Simulation:") {
                    self.set_err(self.audio.note.clone());
                }
            }
        }
        self.audio_tip = None;
        let owner=(self.page,self.overlay);
        if self.page!=Page::Studio||self.studio_tab==StudioTab::Wear { self.studio_player.clear(); }
        if self.overlay != Overlay::ThemeMenu {
            self.appearance_undo = None;
            self.appearance.reset_transient();
        }
        cv.controls.clear();
        if inp.pressed {
            let ox = if cv.origin > 0.0 { RAIL } else { 0.0 };
            self.raw_press = (inp.mx + ox, inp.my);
        }
        let mut inp=self.focus.start(inp);
        if inp.clicked && self.active_edit.is_some() && self.focus.edit_rect.is_none_or(|r|!r.contains(inp.mx,inp.my)) {
            self.commit_edit();
            // An invalid draft must never prevent stopping an active route.
            let stop=(self.overlay==Overlay::None && self.page==Page::Contacts && self.settings.contact.active && touch::ALERT_SWITCH.contains(inp.mx,inp.my))
                || (self.overlay==Overlay::CallTest && call_test::cancel_hit(inp));
            if self.active_edit.is_some()&&!stop{inp.clicked=false;}
        }
        let p = Paint::from_theme_and_acc(self.settings.theme, cv.accessibility, cv.rg_fallback);
        let (w, h) = cv.logical_size();
        let (w_px, h_px) = cv.size();
        let ox = if cv.origin > 0.0 { RAIL } else { 0.0 };
        cv.set_uniforms(crate::canvas::FrameUniforms::from_theme_paint(
            w_px as u32,
            h_px as u32,
            cv.scale(),
            self.settings.theme,
            p.lg,
            cv.window_active,
            (inp.mx + ox, inp.my),
            ox,
            8.0,
            crate::canvas::GlassCorner::Squircle,
        ));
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
        if self.expanded && self.page==Page::Pulse { self.timeline.update(inp.now); }
        let (header_act,theme_anchor)=if self.expanded{
            self.workspace(cv,p,w,snap,main_inp)
        }else{
            if !p.solid {cv.backdrop(p.bg,p.panel,p.accent,self.settings.theme.background_opacity,self.page==Page::Contacts);}
            let h=self.draw_header(cv,p,w,snap,main_inp);
            self.draw_tabs(cv,p,home::navigation(w),snap,main_inp);
            h
        };
        if !matches!(header_act,UiAction::None){act=header_act;}

        // ── 3. Full-Width Open Workspace (1-level flat cards on bg, ZERO boxes-in-boxes) ──
        let work = Rect::new(16.0, 114.0, w - 32.0, (h - 114.0 - 44.0).max(200.0));
        if !self.expanded && self.page==Page::Contacts{
            cv.rounded(Rect::new(16.,71.,948.,585.),18.,p.bg,255);
        }
        let work_act = match self.page {
            Page::Pulse => self.page_pulse(cv, p, work, snap, main_inp),
            Page::Device => self.device(cv,p,work,snap,main_inp),
            Page::Output => self.output(cv,p,work,snap,main_inp),
            Page::History => self.history.render(cv,p,main_inp,self.expanded,self.settings.language),
            Page::Motion => self.page_motion(cv,p,snap,main_inp),
            Page::Contacts => self.page_contacts(cv, p, work, snap, main_inp),
            Page::Alerts => self.page_alerts(cv, p, work, snap, main_inp),
            Page::Health => self.page_health(cv, p, work, snap, main_inp),
            Page::Studio => self.page_studio(cv, p, work, snap, main_inp),
            Page::Faces => self.page_faces(cv, p, work, snap, main_inp),
            Page::Media => self.page_media(cv, p, work, snap, main_inp),
        };
        if !matches!(work_act, UiAction::None) {
            act = work_act;
        }

        if !self.expanded{self.page_context(cv,p,main_inp,snap);}
        // Commit active text input when clicking outside any text box
        if owner==(self.page,self.overlay) && main_inp.clicked && !self.hover_input && self.active_edit.is_some() {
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
        if self.overlay == Overlay::None
            && let Some((anchor_x, tip)) = self.audio_tip.take()
        {
            let tw = (cv.measure(Font::Semibold, 12.0, &tip) + 22.0).clamp(110.0, 260.0);
            let tx = (anchor_x - tw * 0.5).clamp(16.0, (w - tw - 16.0).max(16.0));
            let tr = Rect::new(tx, 58.0, tw, 26.0);
            cv.cut_ink(tr, 10.0);
            cv.rounded(tr, 10.0, p.panel, 245);
            cv.ring(tr, 10.0, 0.9, p.line);
            cv.text_clip(Font::Semibold, 12.0, tr, p.fg, &tip, true);
        }
        // ── 5. Modal overlays ──
        if self.overlay != Overlay::None {
            cv.controls.clear();
            let modal=InputState{clicked:blocked&&inp.clicked, ..inp};
            if self.overlay==Overlay::CallTest {act=self.call_test(cv,p,snap,modal);}
            else if self.overlay==Overlay::Tools {act=self.tools(cv,p,modal);}
            else if self.overlay==Overlay::Updates {act=self.updates_sheet(cv,p,modal);}
            else if let Overlay::Onboarding(step) = self.overlay {act=self.draw_onboarding(cv,p,step,modal);}
            else {self.draw_overlay(cv, p, theme_anchor,modal);}
        }
        self.hover_button=cv.controls.iter().any(|r|r.contains(inp.mx,inp.my));
        if self.overlay != Overlay::ThemeMenu {
            self.focus.end(cv, p, owner != (self.page, self.overlay));
        }
        if self.page!=Page::Studio||self.studio_tab==StudioTab::Wear{
            self.studio_player.clear();
            self.cancel_layout();
        }else if self.overlay!=Overlay::None||!matches!(act,UiAction::None){
            self.cancel_layout();
        }else{
            #[cfg(not(feature="study"))]
            if let Some(request)=self.layout_auto.poll(inp.now){
                act=UiAction::Watch(WatchCmd::AutoLayout(request));
            }
        }
        act
    }

    // -----------------------------------------------------------------------
    // The settings header and the parameter list share one OSC engine.
    fn draw_pulse_osc(&mut self, cv: &mut Canvas, p: Paint, r: Rect, snap: &AppSnapshot, inp: InputState) -> UiAction {
        use crate::i18n::tr;
        let lang = self.settings.language;
        let lw = 550.0;
        let osc_r = Rect::new(r.x, r.y, lw, r.h);
        cv.surface(osc_r, p.panel, p.line);
        cv.text(Font::Semibold, 14.0, osc_r.x + 18., osc_r.y + 13., p.fg, tr(lang, "OSC destination"));
        cv.text(Font::Regular,12.5,osc_r.x+153.,osc_r.y+14.,p.muted,
            if cfg!(feature="study") {"No UDP in simulation."}
            else if self.settings.osc.mode==RouteMode::Auto {tr(lang, "Auto filters outputs when avatar parameters are known.")}
            else {tr(lang, "All sends every enabled output.")});
        let dest = format!("{}:{}", self.settings.osc.host, self.settings.osc.port);
        self.input(cv, p, EditField::OscDest, Rect::new(osc_r.x + 18., osc_r.y + 39., 174., 36.), &dest, "127.0.0.1:9000", inp);
        let q_on = self.settings.osc.flags.has(OscFlags::OSCQUERY);
        if liquid::selection(cv, p, Rect::new(osc_r.x + 202., osc_r.y + 39., 130., 36.), tr(lang, if q_on { "OSCQuery · On" } else { "OSCQuery · Off" }), q_on, inp) {
            self.settings.osc.flags.toggle(OscFlags::OSCQUERY);
        }
        let is_auto = self.settings.osc.mode == RouteMode::Auto;
        if draw_btn(cv, p, Rect::new(osc_r.x + 342., osc_r.y + 39., 106., 36.), tr(lang, if is_auto { "Mode · Auto" } else { "Mode · All" }), false, false, inp) {
            self.settings.osc.mode = if is_auto { RouteMode::All } else { RouteMode::Auto };
        }
        if draw_btn(cv, p, Rect::new(osc_r.x + 458., osc_r.y + 39., osc_r.w - 476., 36.), tr(lang, "Save"), true, false, inp) {
            self.commit_edit();
            if self.active_edit.is_none(){return UiAction::Save;}
        }

        let nm=self.settings.osc.norm_max.to_string();
        cv.text(Font::Regular,13.,osc_r.x+18.,osc_r.y+105.,p.fg,tr(lang, "Norm max · BPM"));
        self.input(cv,p,EditField::NormMax,Rect::new(osc_r.x+128.,osc_r.y+95.,90.,36.),&nm,"BPM",inp);
        let mut sm = f32::from(self.settings.osc.smooth_pct);
        if self.slider(cv, p, "smooth", Rect::new(osc_r.x + 242., osc_r.y + 95., 290., 36.), tr(lang, "Smoothing"), &format!("{}%", self.settings.osc.smooth_pct), &mut sm, 0., 99., inp) {
            self.settings.osc.smooth_pct = sm.round() as u8;
        }

        // Right Card: Live Stream telemetry + Chatbox template (hairline rows, zero nested boxes!)
        let st_r = Rect::new(osc_r.x + osc_r.w + 14.0, r.y, r.w - lw - 14.0, r.h);
        cv.surface(st_r, p.panel, p.line);
        let active_n = snap.channels.iter().filter(|c| c.active).count();
        cv.text(Font::Semibold, 13., st_r.x + 16., st_r.y + 14., p.fg, tr(lang, if self.settings.osc.flags.has(OscFlags::CHATBOX){"Chatbox · visible to others"}else{"Chatbox · Off"}));
        let rate_s = if cfg!(feature="study"){format!("{active_n} channels · UDP off")}else{format!("{active_n} ch · {:.1} pkt/s", snap.pkt_per_sec)};
        let rtw = cv.measure(Font::Regular, 12.0, &rate_s);
        cv.text(Font::Regular, 12.0, st_r.x + st_r.w - rtw - 18.0, st_r.y + 14.0, if snap.vrchat_running { p.ok } else { p.muted }, &rate_s);

        let tpl = self.settings.osc.chatbox_tpl.clone();
        self.input(cv, p, EditField::ChatboxTpl, Rect::new(st_r.x + 18.0, st_r.y + 40.0, st_r.w - 36.0, 32.0), &tpl, tr(lang, "Chatbox template"), inp);

        let music_on = self.settings.osc.flags.has(OscFlags::CHATBOX_MUSIC);
        let smart_on = self.settings.osc.flags.has(OscFlags::CHATBOX_SMART);
        if liquid::selection(
            cv,
            p,
            Rect::new(st_r.x + 18.0, st_r.y + 78.0, 96.0, 28.0),
            tr(lang, "+ Track"),
            music_on,
            inp,
        ) {
            self.settings.osc.flags.toggle(OscFlags::CHATBOX_MUSIC);
        }
        if liquid::selection(
            cv,
            p,
            Rect::new(st_r.x + 120.0, st_r.y + 78.0, 110.0, 28.0),
            tr(lang, "AFK + Zone"),
            smart_on,
            inp,
        ) {
            self.settings.osc.flags.toggle(OscFlags::CHATBOX_SMART);
        }
        let spike_txt = if snap.hr.live && snap.hr.baseline_bpm > 0 {
            let zone = crate::osc::hr_zone_label(snap.hr.bpm, snap.hr.baseline_bpm, snap.hr.heart_spike_active);
            format!("{zone} · {:.0}%", snap.hr.heart_spike * 100.0)
        } else if cfg!(feature="study") {
            "Demo".into()
        } else if snap.legacy_error {
            tr(lang, "Check destination").into()
        } else if snap.vrchat_running {
            tr(lang, "VRChat open").into()
        } else {
            tr(lang, "Offline").into()
        };
        cv.text_clip(
            Font::Regular,
            12.0,
            Rect::new(st_r.x + 236.0, st_r.y + 82.0, (st_r.w - 252.0).max(40.0), 22.0),
            if snap.legacy_error { p.err } else if snap.hr.heart_spike_active { p.accent } else { p.muted },
            &spike_txt,
            false,
        );

        let norm = if snap.hr.live && self.settings.osc.norm_max > 0 {
            format!("{:.3}", (snap.hr.smoothed_bpm / f32::from(self.settings.osc.norm_max)).clamp(0.0, 1.0))
        } else {
            "0.000".into()
        };
        let footer_line = if !snap.chatbox_preview.is_empty() && snap.hr.live {
            snap.chatbox_preview.replace('\n', " · ")
        } else {
            crate::i18n::normalized_hr_label(lang, &norm)
        };
        cv.text_clip(
            Font::Regular,
            12.5,
            Rect::new(st_r.x + 18.0, st_r.y + 114.0, st_r.w - 36.0, 28.0),
            p.muted,
            &footer_line,
            false,
        );

        UiAction::None
    }

    // -----------------------------------------------------------------------
    // Page 2: Alerts, Weather, Find & PC Bridge (clean 2-column full width)
    // -----------------------------------------------------------------------

    #[allow(clippy::too_many_lines)]
    fn page_alerts(&mut self, cv: &mut Canvas, p: Paint, w: Rect, snap: &AppSnapshot, inp: InputState) -> UiAction {
        use crate::i18n::tr;
        let lang = self.settings.language;
        let cw = snap.watch.link.connected();
        let col_w = (w.w - 14.0) * 0.5;
        let lx = w.x;
        let rx = w.x + col_w + 14.0;

        // Left Top: Watch D3 Connection & Quick Actions
        let c1 = Rect::new(lx, w.y, col_w, 174.0);
        cv.surface(c1, p.panel, p.line);
        cv.text(Font::Semibold, 14.0, c1.x + 18.0, c1.y + 15.0, p.fg, tr(lang, "Watch D3 connection"));
        let busy=self.connection.phase.busy();
        draw_status_pill(cv, p, Rect::new(c1.x + c1.w - 142.0, c1.y + 10.0, 124.0, 26.0), if cw.is_some() { p.ok } else { p.muted }, tr(lang, if cw.is_some() { "Connected" } else if busy {"Connecting"} else { "Offline" }));
        let meta = cw.map_or_else(
            || tr(lang, self.connection.phase.screen_title()).to_owned(),
            |c| format!("{} · {} · {}", c.info.model, c.info.firmware, c.wear.label()),
        );
        cv.text_clip(Font::Regular, 13.5, Rect::new(c1.x + 18.0, c1.y + 44.0, c1.w - 36.0, 24.0), p.fg, &meta, false);

        let hw = (c1.w - 46.0) * 0.5;
        let main=Rect::new(c1.x + 18.0, c1.y + 78.0, hw, 36.0);
        if self.connection.cancelling {
            liquid::muted_button(cv,p,main,tr(lang, "Cancelling…"));
        }else if draw_btn(cv,p,main,tr(lang, if cw.is_some() { "Disconnect" } else {self.connection.phase.primary()}),cw.is_none(),cw.is_some(),inp) {
            if cw.is_some(){ return UiAction::Watch(WatchCmd::Disconnect); }
            if !busy {self.go(Page::Pulse);}
            return self.connection_primary();
        }
        if draw_btn(cv,p,Rect::new(c1.x + 28.0 + hw,c1.y + 78.0,hw,36.0),tr(lang, "Watch connection"),false,false,inp){
            self.go(Page::Device);
            return UiAction::None;
        }
        if let Some(device)=cw {
            if draw_btn(cv, p, Rect::new(c1.x + 18.0, c1.y + 124.0, hw, 36.0), tr(lang, if device.finding { "Stop Ring" } else { "Find Watch" }), device.finding, false, inp) {
                return UiAction::Watch(WatchCmd::FindWatch(!device.finding));
            }
            if draw_btn(cv, p, Rect::new(c1.x + 28.0 + hw, c1.y + 124.0, hw, 36.0), tr(lang, "Refresh All"), false, false, inp) {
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
        cv.text(Font::Semibold, 14.0, c2.x + 18.0, c2.y + 15.0, p.fg, tr(lang, "Send a notification"));
        let sw = (c2.w - 36.0 - 24.0) / 5.0;
        for (i, st) in NotifStyle::ALL.into_iter().enumerate() {
            let col = (i % 5) as f32;
            let row = (i / 5) as f32;
            let r = Rect::new(c2.x + 18.0 + col * (sw + 6.0), c2.y + 42.0 + row * 36.0, sw, 30.0);
            if liquid::selection(cv, p, r, st.label(), self.notif_style == st, inp) {
                self.notif_style = st;
            }
        }
        let nt = self.notif_title.clone();
        let nb = self.notif_body.clone();
        self.input(cv, p, EditField::NotifTitle, Rect::new(c2.x + 18.0, c2.y + 124.0, c2.w - 36.0, 38.0), &nt, "Title (e.g. Nyades Pulse)", inp);
        self.input(cv, p, EditField::NotifBody, Rect::new(c2.x + 18.0, c2.y + 174.0, c2.w - 36.0, 38.0), &nb, "Message to show on your watch…", inp);

        if draw_btn(cv, p, Rect::new(c2.x + 18.0, c2.y + 228.0, c2.w - 36.0, 42.0), tr(lang, "Send notification to watch"), true, false, inp) {
            self.commit_edit();
            if self.active_edit.is_some() { return UiAction::None; }
            if self.notif_body.trim().is_empty() {
                self.set_err("Type a notification message first.");
            } else {
                let title = self.notif_title.clone();
                let text = std::mem::take(&mut self.notif_body);
                return UiAction::Watch(WatchCmd::SendNotification { style: self.notif_style, title, text });
            }
        }
        cv.text_clip(Font::Regular, 12.0, Rect::new(c2.x + 18.0, c2.y + 284.0, c2.w - 36.0, 22.0), p.muted, tr(lang, "Choose an icon above. SMS shows a full banner."), false);
        let calling=cw.is_some_and(|c|c.call_id.is_some());
        // Keep emergency Stop a single action; the detail sheet never
        // sends a second Stop or any new test just by opening.
        let width=if calling{c2.w-158.}else{c2.w-36.};
        if calling && draw_btn(cv,p,Rect::new(c2.x+c2.w-130.,c2.y+312.,112.,36.),"Details",false,false,inp){
            self.open_call_sheet();
            return UiAction::None;
        }
        if draw_btn(
            cv,
            p,
            Rect::new(c2.x + 18.0, c2.y + 312.0, width, 36.0),
            if calling { tr(lang, "Stop") } else { tr(lang, "Test call vibration") },
            calling,
            calling,
            inp,
        ) {
            if let Some(w)=cw.filter(|w|w.call_id.is_some()) { return UiAction::StopCall(w.layout_session); }
            self.open_call_sheet();
            return UiAction::None;
        }

        // Right Top: Live Open-Meteo Weather & 8-Day Forecast (+ Manual Override)
        let c3 = Rect::new(rx, w.y, col_w, 274.0);
        cv.surface(c3, p.panel, p.line);
        cv.text(Font::Semibold, 14.0, c3.x + 18.0, c3.y + 15.0, p.fg, tr(lang, "Weather and 8-day forecast"));
        let aw = self.settings.watch.flags.has(WatchFlags::AUTO_WEATHER);
        if liquid::toggle(cv, p, Rect::new(c3.x + c3.w - 130.0, c3.y + 8.0, 112.0, 28.0), tr(lang, "Auto 30m"), aw, inp) {
            self.settings.watch.flags.toggle(WatchFlags::AUTO_WEATHER);
        }
        let wc = self.settings.watch.weather_city.clone();
        self.input(cv, p, EditField::WeatherCity, Rect::new(c3.x + 18.0, c3.y + 44.0, c3.w - 36.0, 36.0), &wc, "City (Москва, Moscow, Tokyo…)", inp);
        if draw_btn(cv, p, Rect::new(c3.x + 18.0, c3.y + 90.0, c3.w - 36.0, 38.0), tr(lang, "Send live weather to watch"), false, false, inp) {
            self.commit_edit();
            if self.active_edit.is_some() { return UiAction::None; }
            return UiAction::Watch(WatchCmd::FetchLiveWeather(self.settings.watch.weather_city.clone()));
        }
        cv.fill(Rect::new(c3.x + 18.0, c3.y + 138.0, c3.w - 36.0, 1.0), p.line, 160);
        let mut wt = f32::from(self.settings.watch.weather_temp_c);
        if self.slider(cv, p, "wtemp", Rect::new(c3.x + 18.0, c3.y + 148.0, c3.w - 168.0, 34.0), tr(lang, "Manual"), &format!("{}°C", self.settings.watch.weather_temp_c), &mut wt, -40.0, 50.0, inp) {
            self.settings.watch.weather_temp_c = wt.round() as i8;
        }
        if draw_btn(cv, p, Rect::new(c3.x + c3.w - 142.0, c3.y + 148.0, 124.0, 34.0), self.settings.watch.weather_cond.label(), false, false, inp) {
            self.settings.watch.weather_cond = self.settings.watch.weather_cond.next();
        }
        if draw_btn(cv, p, Rect::new(c3.x + 18.0, c3.y + 190.0, c3.w - 36.0, 34.0), tr(lang, "Send manual weather"), false, false, inp) {
            self.commit_edit();
            if self.active_edit.is_some() { return UiAction::None; }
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
        use crate::i18n::tr;
        let lang = self.settings.language;
        cv.surface(c4, p.panel, p.line);
        cv.text(Font::Semibold, 14.0, c4.x + 18.0, c4.y + 15.0, p.fg, tr(lang, "PC and watch controls"));
        let wn_on = self.settings.watch.flags.has(WatchFlags::WIN_NOTIFS);
        if liquid::toggle(cv, p, Rect::new(c4.x + c4.w - 150.0, c4.y + 8.0, 132.0, 28.0), tr(lang, "PC alerts"), wn_on, inp) {
            self.settings.watch.flags.toggle(WatchFlags::WIN_NOTIFS);
        }
        let mb = self.settings.watch.flags.has(WatchFlags::MEDIA_BRIDGE);
        let fp = self.settings.watch.flags.has(WatchFlags::FIND_PC);
        let imp = self.settings.watch.flags.has(WatchFlags::IMPERIAL);
        if liquid::toggle(cv, p, Rect::new(c4.x + 18.0, c4.y + 44.0, hw, 34.0), tr(lang, "Media remote"), mb, inp) {
            self.settings.watch.flags.toggle(WatchFlags::MEDIA_BRIDGE);
        }
        if liquid::toggle(cv, p, Rect::new(c4.x + 28.0 + hw, c4.y + 44.0, hw, 34.0), tr(lang, "Find this PC"), fp, inp) {
            self.settings.watch.flags.toggle(WatchFlags::FIND_PC);
        }
        if draw_btn(cv, p, Rect::new(c4.x + 18.0, c4.y + 86.0, hw, 34.0), &format!("Lang · {}", self.settings.watch.locale), false, false, inp) {
            let idx = WATCH_LOCALES.iter().position(|&l| l == self.settings.watch.locale).unwrap_or(0);
            let next = *WATCH_LOCALES.get((idx + 1) % WATCH_LOCALES.len()).unwrap_or(&"en-US");
            next.clone_into(&mut self.settings.watch.locale);
            return UiAction::Watch(WatchCmd::SetLanguage { locale: self.settings.watch.locale.clone(), imperial: imp });
        }
        if draw_btn(cv, p, Rect::new(c4.x + 28.0 + hw, c4.y + 86.0, hw, 34.0), tr(lang, if imp { "Units · Imperial" } else { "Units · Metric" }), false, false, inp) {
            self.settings.watch.flags.toggle(WatchFlags::IMPERIAL);
            return UiAction::Watch(WatchCmd::SetLanguage { locale: self.settings.watch.locale.clone(), imperial: !imp });
        }
        cv.fill(Rect::new(c4.x + 18.0, c4.y + 126.0, c4.w - 36.0, 1.0), p.line, 200);
        let msg_only = self.settings.watch.flags.has(WatchFlags::NOTIF_MESSENGERS_ONLY);
        let dnd_fs = self.settings.watch.flags.has(WatchFlags::NOTIF_DND_FULLSCREEN);
        if liquid::selection(
            cv,
            p,
            Rect::new(c4.x + 18.0, c4.y + 132.0, hw, 28.0),
            tr(lang, "Messengers only"),
            msg_only,
            inp,
        ) {
            self.settings.watch.flags.toggle(WatchFlags::NOTIF_MESSENGERS_ONLY);
        }
        if liquid::selection(
            cv,
            p,
            Rect::new(c4.x + 28.0 + hw, c4.y + 132.0, hw, 28.0),
            tr(lang, "DND fullscreen"),
            dnd_fs,
            inp,
        ) {
            self.settings.watch.flags.toggle(WatchFlags::NOTIF_DND_FULLSCREEN);
        }
        cv.text(Font::Semibold, 12.5, c4.x + 18.0, c4.y + 166.0, p.fg, tr(lang, "Playing on this PC · synced to watch"));
        let np = cw.map_or("Idle", |c| if c.now_playing.is_empty() { "Idle" } else { &c.now_playing });
        cv.text_clip(Font::Regular, 12.5, Rect::new(c4.x + 18.0, c4.y + 183.0, c4.w - 36.0, 20.0), p.fg, np, false);
        cv.text(Font::Semibold, 12.5, c4.x + 18.0, c4.y + 206.0, p.fg, tr(lang, "Windows notifications on your watch"));
        let wn_status = if wn_on {
            cw.map_or("Waiting for Watch D3 connection…", |c| {
                if c.last_win_notif.is_empty() { "Listening for Windows toasts…" } else { &c.last_win_notif }
            })
        } else {
            "Off · turn on PC alerts to forward Windows notifications."
        };
        cv.text_clip(Font::Regular, 12.5, Rect::new(c4.x + 18.0, c4.y + 223.0, c4.w - 36.0, 20.0), if wn_on { p.fg } else { p.muted }, wn_status, false);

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
        let spo2_s = cw.and_then(|c| c.spo2).map_or_else(|| "—".into(), |sp| format!("{sp}%"));
        let rest_s = cw.and_then(|c| c.rest_hr).map_or_else(|| "—".into(), |r| format!("{r} bpm"));
        let hrv_s = snap.hr.hrv_ms.map_or_else(|| "—".into(), |v| format!("{v:.0} ms"));
        draw_metric_tiles(
            cv,
            p,
            Rect::new(w.x, w.y, w.w, 72.0),
            &[
                ("Steps", &steps_s, p.fg),
                ("Calories", &kcal_s, p.fg),
                ("SpO2", &spo2_s, p.fg),
                ("Rest HR", &rest_s, p.fg),
                ("HRV", &hrv_s, p.fg),
            ],
        );

        let by = w.y + 86.0;
        let bh = w.h - 86.0;
        let lw = 434.0;

        use crate::i18n::tr;
        let lang = self.settings.language;
        // Left Card: Sensors & Goals
        let c1 = Rect::new(w.x, by, lw, bh);
        cv.surface(c1, p.panel, p.line);
        cv.text(Font::Semibold, 14.0, c1.x + 18.0, c1.y + 16.0, p.fg, tr(lang, "Sensors and goals"));
        if draw_btn(cv, p, Rect::new(c1.x + c1.w - 224.0, c1.y + 9.0, 100.0, 28.0), tr(lang, "Export CSV"), false, false, inp) {
            return UiAction::ExportHealthCsv;
        }
        if draw_btn(cv, p, Rect::new(c1.x + c1.w - 118.0, c1.y + 9.0, 100.0, 28.0), tr(lang, "Sync Health"), false, false, inp) {
            return UiAction::Watch(WatchCmd::SyncHealth);
        }
        cv.fill(Rect::new(c1.x + 16.0, c1.y + 46.0, c1.w - 32.0, 1.0), p.line, 255);

        let sensor_rows = [
            ("HRV Mode (Watch UI)", "RR intervals · shows \"Measuring…\" on watch", WatchFlags::HRV_RRI),
            ("Continuous HR", "Daily monitoring on the watch, not live HR", WatchFlags::AUTO_HR),
            ("TruSleep", "Track sleep stages and breathing quality", WatchFlags::TRUSLEEP),
            ("Auto SpO2", "Measure blood oxygen periodically", WatchFlags::AUTO_SPO2),
        ];
        for (i, (title, desc, bit)) in sensor_rows.into_iter().enumerate() {
            let ry = c1.y + 52.0 + (i as f32) * 46.0;
            if i > 0 {
                cv.fill(Rect::new(c1.x + 18.0, ry - 3.0, c1.w - 36.0, 1.0), p.line, 160);
            }
            let on = self.settings.watch.flags.has(bit);
            cv.text_clip(Font::Semibold, 13.5, Rect::new(c1.x + 18.0, ry, c1.w - 114.0, 20.0), p.fg, title, false);
            cv.text_clip(Font::Regular, 12.5, Rect::new(c1.x + 18.0, ry + 20.0, c1.w - 114.0, 18.0), p.muted, desc, false);
            if liquid::toggle(cv, p, Rect::new(c1.x + c1.w - 86.0, ry + 4.0, 68.0, 30.0), tr(lang, if on { "On" } else { "Off" }), on, inp) {
                self.settings.watch.flags.toggle(bit);
            }
        }
        cv.fill(Rect::new(c1.x + 18.0, c1.y + 238.0, c1.w - 36.0, 1.0), p.line, 180);

        let hi_on = self.settings.watch.flags.has(WatchFlags::HIGH_HR);
        if liquid::selection(cv, p, Rect::new(c1.x + 18.0, c1.y + 248.0, 132.0, 34.0), tr(lang, if hi_on { "High HR · On" } else { "High HR · Off" }), hi_on, inp) {
            self.settings.watch.flags.toggle(WatchFlags::HIGH_HR);
        }
        let mut hiv = f32::from(self.settings.watch.high_hr_bpm);
        if self.slider(cv, p, "hihr", Rect::new(c1.x + 160.0, c1.y + 248.0, c1.w - 178.0, 34.0), tr(lang, "Alert above"), &format!("{} BPM", self.settings.watch.high_hr_bpm), &mut hiv, 100.0, 180.0, inp) {
            self.settings.watch.high_hr_bpm = hiv.round() as u8;
        }
        let lo_on = self.settings.watch.flags.has(WatchFlags::LOW_HR);
        if liquid::selection(cv, p, Rect::new(c1.x + 18.0, c1.y + 290.0, 132.0, 34.0), tr(lang, if lo_on { "Low HR · On" } else { "Low HR · Off" }), lo_on, inp) {
            self.settings.watch.flags.toggle(WatchFlags::LOW_HR);
        }
        let mut lov = f32::from(self.settings.watch.low_hr_bpm);
        if self.slider(cv, p, "lohr", Rect::new(c1.x + 160.0, c1.y + 290.0, c1.w - 178.0, 34.0), tr(lang, "Alert below"), &format!("{} BPM", self.settings.watch.low_hr_bpm), &mut lov, 40.0, 70.0, inp) {
            self.settings.watch.low_hr_bpm = lov.round() as u8;
        }
        let mut goal = self.settings.watch.step_goal as f32;
        if self.slider(cv, p, "goal", Rect::new(c1.x + 18.0, c1.y + 332.0, c1.w - 36.0, 34.0), tr(lang, "Daily step goal"), &format!("{} steps", self.settings.watch.step_goal), &mut goal, 1000.0, 50_000.0, inp) {
            self.settings.watch.step_goal = goal.round() as u32;
        }

        if draw_btn(cv, p, Rect::new(c1.x + 18.0, c1.y + c1.h - 54.0, c1.w - 36.0, 40.0), tr(lang, "Apply Sensor Settings to Watch D3"), true, false, inp) {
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
        cv.text(Font::Semibold, 14.0, c2.x + 18.0, c2.y + 16.0, p.fg, tr(lang, "Alarms · up to 5"));
        if draw_btn(cv, p, Rect::new(c2.x + c2.w - 208.0, c2.y + 9.0, 86.0, 28.0), tr(lang, "Refresh"), false, false, inp) {
            self.alarms_dirty = false;
            return UiAction::Watch(WatchCmd::RefreshAlarms);
        }
        if self.alarms_local.len()>crate::proto::ALARM_SLOTS || cw.is_some_and(|c| c.alarms.len()>crate::proto::ALARM_SLOTS) {
            cv.text(Font::Regular, 13., c2.x+18.,c2.y+62.,p.fg,"Pulse can edit five alarms. Your longer list is safe.");
            cv.text(Font::Regular, 13., c2.x+18.,c2.y+86.,p.muted,"Edit it on your watch, then select Refresh.");
            return UiAction::None;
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
            if self.active_edit.is_some() { return UiAction::None; }
            if self.alarms_local.len() < crate::proto::ALARM_SLOTS {
                let Some((h, m)) = input_fields::alarm_time(&self.alarm_time) else {
                    self.set_err("Enter a valid time before adding an alarm.");
                    return UiAction::None;
                };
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
            } else {
                self.set_err("Pulse can encode five alarms. Remove one before adding another.");
            }
        }

        UiAction::None
    }

    // -----------------------------------------------------------------------
    // Page 4: Screen Studio — Custom Watch D3 Screen Constructor
    // -----------------------------------------------------------------------

    fn draw_studio_clock_and_corners(&mut self, cv: &mut Canvas, p: Paint, prev_r: Rect, inp: InputState) -> bool {
        let lay = self.studio.layout.normalized();
        let clk_col = self.studio.clock_rgb();
        let font = clock_sample(lay.font);
        let ([x,y,w,h],size)=studio::clock_box(&self.studio);
        let (x,y)=(prev_r.x+x,prev_r.y+y);
        // Only this preview contains digits and sample sensor data. The background
        // overlay never bakes a false time, activity count or heart rate.
        let mut sample=|s:f32,rect:Rect,text:&str|{
            let fit=s.min(s*(rect.w-11.)/cv.measure(font,s,text).max(1.));
            cv.text_clip(font,fit,rect,clk_col,text,true);
        };
        match lay.style {
            1|8|9|4=>{
                let gap:f32=if lay.style==4{-2.}else{2.};
                let half=(h-gap.max(0.0))*0.5;
                let px=if lay.style==4{size*0.88}else{size};
                sample(px,Rect::new(x,y,w,half),"08");
                sample(px,Rect::new(x,y+half+gap,w,half),"00");
            }
            _=>{
                let text=match lay.style{5=>"08 : 00",10=>"08·00",_=>"08:00"};
                sample(if lay.style==3{size*0.84}else{size},Rect::new(x,y,w,h),text);
            }
        }
        let corners=studio::CORNERS.into_iter().zip(["TL","TR","BL","BR"])
            .map(|([x,y,w,h],label)|(Rect::new(prev_r.x+x,prev_r.y+y,w,h),label)).collect::<Vec<_>>();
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
                let sample=0xF5_F7FA;
                cv.text_clip(Font::Semibold, 12.5, cr, sample, txt, true);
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
        if liquid::selection(cv, p, Rect::new(c1.x + 18.0, c1.y + 12.0, mw, 30.0), "Photo Screen", self.studio.mode == ScreenMode::Photo, inp) {
            self.studio.mode = ScreenMode::Photo;
            if self.studio.bg_kind == BgKind::Video {
                self.studio.bg_kind = BgKind::StudioGrid;
                self.studio_preview.0 = 0;
            }
        }
        if liquid::selection(cv, p, Rect::new(c1.x + 26.0 + mw, c1.y + 12.0, mw, 30.0), "Video Screen", self.studio.mode == ScreenMode::Video, inp) {
            self.studio.mode = ScreenMode::Video;
            if !self.studio.bg_path.is_empty() {
                self.studio.bg_kind = BgKind::Video;
                self.studio_preview.0 = 0;
            }
        }

        let media_help=match self.studio.mode{
            ScreenMode::Video=>"Needs video push · background and effects",
            ScreenMode::Photo=>"Needs photo push · background and effects",
        };
        cv.text_clip(Font::Regular,12.0,Rect::new(c1.x+14.,c1.y+49.,c1.w-108.,24.),p.muted,media_help,false);
        let is_round = self.settings.watch.shape == crate::config::WatchShape::Round466x466;
        if liquid::selection(
            cv,
            p,
            Rect::new(c1.x + c1.w - 92., c1.y + 49., 76., 24.),
            if is_round { "Round" } else { "D3 Rect" },
            is_round,
            inp,
        ) {
            self.settings.watch.shape = if is_round {
                crate::config::WatchShape::Rect408x480
            } else {
                crate::config::WatchShape::Round466x466
            };
        }

        // Centered 238×280 (exact 408:480) Watch D3 WYSIWYG stage + subtle side crown accent
        let prev_r = Rect::new(c1.x + (c1.w - 238.0) * 0.5, c1.y + 88.0, 238.0, 280.0);
        let (pw,ph)=cv.pixel_span(prev_r);
        self.ensure_studio_preview(inp.now,pw,ph);
        // Media is content, never a tintable window surface.
        cv.blit_plane(prev_r, pw, ph, &self.studio_preview.2);
        let hit_corner = self.draw_studio_clock_and_corners(cv, p, prev_r, inp);
        if is_round {
            let circ = Rect::new(prev_r.x, prev_r.y + 21.0, 238.0, 238.0);
            cv.fill(Rect::new(prev_r.x, prev_r.y, prev_r.w, 21.0), p.panel, 235);
            cv.fill(Rect::new(prev_r.x, prev_r.y + 259.0, prev_r.w, 21.0), p.panel, 235);
            cv.ring(circ, 119.0, 2.4, if self.drag_crop.is_some() { p.accent } else { p.edge });
        }

        // Interactive crop pan & scroll zoom for Photo/Video backgrounds
        if !hit_corner && matches!(self.studio.bg_kind, BgKind::Image | BgKind::Video) {
            if prev_r.contains(inp.mx, inp.my) && inp.wheel.is_finite() && inp.wheel.abs() > 0.1 {
                self.studio.crop.zoom = (self.studio.crop.zoom + inp.wheel * 0.15).clamp(1.0, studio::MAX_CROP_ZOOM);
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

        let hint = if self.studio_player.failed {
            "Preview unavailable · Check file and FFmpeg"
        } else if self.studio.bg_kind==BgKind::Video&&!self.studio.bg_path.is_empty()&&!self.studio_player.ready(){
            "Preparing preview…"
        } else if matches!(self.studio.bg_kind, BgKind::Image | BgKind::Video) {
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

        let action=self.sync_row(cv,p,c1,cw,inp);
        if !matches!(action,UiAction::None){return action;}

        // Auto sync names an actual custom slot. Counts are never interpreted as an index.
        let sy = c1.y + 494.0;
        let slot_txt = match self.studio.mode {
            ScreenMode::Photo => {
                let n = cw.map_or(0, |c| c.gallery_photos.len());
                let m = Self::slot_capacity(cw.map(|c|c.gallery_max));
                format!("Photo {n}/{m} · {}", WatchFaceLayout::style_name(self.studio.layout.style))
            }
            ScreenMode::Video => {
                let n = cw.map_or(0, |c| c.gallery_videos.iter().filter(|v| v.is_custom()).count());
                let m = Self::slot_capacity(cw.map(|c|c.video_max));
                format!("Video {n}/{m} · {}", WatchFaceLayout::style_name(self.studio.layout.style))
            }
        };
        let slot_txt=if let Some(n)=self.target_number(cw){format!("Slot #{} · {}",n+1,WatchFaceLayout::style_name(self.studio.layout.style))}
            else if self.slot_target.is_some(){"Target changed · Select slot".to_owned()}else{slot_txt};
        cv.text_clip(Font::Regular, 12.5, Rect::new(c1.x + 18., sy, c1.w - 126., 32.), p.muted, &slot_txt, false);

        UiAction::None
    }

    fn draw_studio_preset_and_io_bar(&mut self, cv: &mut Canvas, p: Paint, r: Rect, inp: InputState, show_presets: bool) -> UiAction {
        use crate::ffmpeg_setup::{self, FfmpegStatus};
        use crate::i18n::tr;
        let lang = self.settings.language;

        let ff_status = ffmpeg_setup::status();
        let ff_installing = matches!(ff_status, FfmpegStatus::Installing(_));
        if self.ffmpeg_was_installing && matches!(ff_status, FfmpegStatus::Ready) {
            self.ffmpeg_was_installing = false;
            self.studio_player.clear();
            self.studio_preview.0 = 0;
            self.set_ok("FFmpeg installed — animated Video / GIF preview & upload ready!");
        } else if ff_installing {
            self.ffmpeg_was_installing = true;
        }

        if show_presets {
            cv.fill(Rect::new(r.x, r.y + 356.0, r.w, 1.0), p.line, 255);
            cv.text(Font::Semibold, 12.5, r.x, r.y + 365.0, p.fg, tr(lang, "Style presets"));
            let pw = (r.w - 24.0) * 0.25;
            for (i, preset) in studio::StudioPreset::ALL.into_iter().enumerate() {
                let pr = Rect::new(r.x + (i as f32) * (pw + 8.0), r.y + 385.0, pw, 30.0);
                let active = self.studio.name == preset.label();
                if liquid::selection(cv, p, pr, preset.label(), active, inp) {
                    preset.apply(&mut self.studio);
                    self.studio_preview.0 = 0;
                    self.set_info(format!("Applied \"{}\" Screen Studio style.", preset.label()));
                }
            }
        } else {
            cv.fill(Rect::new(r.x, r.y + 412.0, r.w, 1.0), p.line, 255);
        }

        let by = r.y + 422.0;
        let btn_w = 154.0;
        if draw_btn(cv, p, Rect::new(r.x, by, btn_w, 30.0), tr(lang, "Import .pulseface…"), false, false, inp) {
            return UiAction::ImportPulseFace;
        }
        if draw_btn(cv, p, Rect::new(r.x + btn_w + 8.0, by, btn_w, 30.0), tr(lang, "Export .pulseface…"), false, false, inp) {
            return UiAction::ExportPulseFace;
        }
        let right_x = r.x + (btn_w + 8.0) * 2.0;
        let right_w = (r.w - (btn_w + 8.0) * 2.0).max(80.0);
        match ff_status {
            FfmpegStatus::Ready => {
                cv.text_clip(Font::Regular, 12.0, Rect::new(right_x, by, right_w, 30.0), p.muted, tr(lang, "Drop media or .pulseface"), false);
            }
            FfmpegStatus::Installing(msg) => {
                cv.text_clip(Font::Semibold, 12.0, Rect::new(right_x, by, right_w, 30.0), p.accent, &msg, false);
            }
            FfmpegStatus::Missing | FfmpegStatus::Failed(_) => {
                if draw_btn(cv, p, Rect::new(right_x, by, right_w, 30.0), tr(lang, "Install FFmpeg"), true, false, inp) {
                    return UiAction::InstallFfmpeg;
                }
            }
        }
        UiAction::None
    }

    fn draw_studio_bg_tab(&mut self, cv: &mut Canvas, p: Paint, r: Rect, inp: InputState) -> UiAction {
        use crate::i18n::tr;
        let lang = self.settings.language;
        cv.text(Font::Semibold, 13.0, r.x, r.y, p.fg, tr(lang, "Background"));
        let bw = (r.w - 24.0) * 0.25;
        let is_proc = !matches!(self.studio.bg_kind, BgKind::Image | BgKind::Video);
        if liquid::selection(cv, p, Rect::new(r.x, r.y + 22.0, bw, 34.0), tr(lang, "Photo…"), self.studio.bg_kind == BgKind::Image, inp) {
            return UiAction::PickStudioImage;
        }
        if liquid::selection(cv, p, Rect::new(r.x + bw + 8.0, r.y + 22.0, bw, 34.0), tr(lang, "Video / GIF…"), self.studio.bg_kind == BgKind::Video, inp) {
            return UiAction::PickStudioVideo;
        }
        if draw_btn(cv, p, Rect::new(r.x + (bw + 8.0) * 2.0, r.y + 22.0, bw, 34.0), tr(lang, "VRChat photo"), false, false, inp) {
            return UiAction::PickLastVrchatPhoto;
        }
        if liquid::selection(cv, p, Rect::new(r.x + (bw + 8.0) * 3.0, r.y + 22.0, bw, 34.0), tr(lang, "Procedural"), is_proc, inp) && !is_proc {
            self.studio.mode = ScreenMode::Photo;
            self.studio.bg_kind = BgKind::StudioGrid;
            self.studio_preview.0 = 0;
        }

        if is_proc {
            cv.text(Font::Semibold, 13.0, r.x, r.y + 70.0, p.fg, "Pattern");
            let gw = (r.w - 24.0) * 0.25;
            for (i, &kind) in BgKind::PROCEDURAL.iter().enumerate() {
                let col = (i % 4) as f32;
                let row = (i / 4) as f32;
                let br = Rect::new(r.x + col * (gw + 8.0), r.y + 92.0 + row * 38.0, gw, 30.0);
                if liquid::selection(cv, p, br, kind.label(), self.studio.bg_kind == kind, inp) {
                    self.studio.mode = ScreenMode::Photo;
                    self.studio.bg_kind = kind;
                }
            }
            cv.text(Font::Semibold, 13.0, r.x, r.y + 178.0, p.fg, "Base color");
            if let Some(c) = draw_color_swatches(cv, p, Rect::new(r.x, r.y + 198.0, r.w, 28.0), self.studio.bg_color_a, inp) {
                self.studio.bg_color_a = c;
            }
            cv.text(Font::Semibold, 13.0, r.x, r.y + 236.0, p.fg, "Accent color");
            if let Some(c) = draw_color_swatches(cv, p, Rect::new(r.x, r.y + 256.0, r.w, 28.0), self.studio.bg_color_b, inp) {
                self.studio.bg_color_b = c;
            }
            let mut dim = f32::from(self.studio.bg_dim);
            if self.slider(cv, p, "st_dim", Rect::new(r.x, r.y + 298.0, r.w, 34.0), "Backdrop dim", &format!("{}%", dim.round() as u8), &mut dim, 0.0, 100.0, inp) {
                self.studio.bg_dim = dim.round() as u8;
            }
            return self.draw_studio_preset_and_io_bar(cv, p, r, inp, true);
        } else {
            let fname = if self.studio.bg_path.is_empty() {
                "No media selected · drop a file or pick Photo / Video / VRChat photo.".to_owned()
            } else {
                let base = std::path::Path::new(&self.studio.bg_path).file_name().map_or_else(|| self.studio.bg_path.clone(), |s| s.to_string_lossy().into_owned());
                format!("Media: {base}")
            };
            cv.text(Font::Semibold, 13.0, r.x, r.y + 70.0, p.fg, "Position and contrast");
            cv.text_clip(Font::Semibold, 13.0, Rect::new(r.x, r.y + 92.0, r.w - 110.0, 30.0), p.fg, &fname, false);
            if draw_btn(cv, p, Rect::new(r.x + r.w - 102.0, r.y + 92.0, 102.0, 30.0), "Reset Crop", false, false, inp) {
                self.studio.crop = CropSpec::default();
            }
            let mut z = self.studio.crop.zoom;
            if self.slider(cv, p, "st_zoom", Rect::new(r.x, r.y + 132.0, r.w, 32.0), "Crop zoom 1–4× (or scroll preview)", &format!("{z:.2}×"), &mut z, 1.0, studio::MAX_CROP_ZOOM, inp) {
                self.studio.crop.zoom = z;
            }
            let mut px = self.studio.crop.pan_x;
            if self.slider(cv, p, "st_panx", Rect::new(r.x, r.y + 174.0, r.w, 32.0), "Horizontal pan", &format!("{:+.0}%", px * 100.0), &mut px, -1.0, 1.0, inp) {
                self.studio.crop.pan_x = px;
            }
            let mut py = self.studio.crop.pan_y;
            if self.slider(cv, p, "st_pany", Rect::new(r.x, r.y + 216.0, r.w, 32.0), "Vertical pan", &format!("{:+.0}%", py * 100.0), &mut py, -1.0, 1.0, inp) {
                self.studio.crop.pan_y = py;
            }
            let mut dim = f32::from(self.studio.bg_dim);
            if self.slider(cv, p, "st_dim2", Rect::new(r.x, r.y + 258.0, r.w, 32.0), "Darken background", &format!("{}%", dim.round() as u8), &mut dim, 0.0, 100.0, inp) {
                self.studio.bg_dim = dim.round() as u8;
            }
            if self.studio.mode == ScreenMode::Video {
                cv.text(Font::Semibold, 13., r.x, r.y + 307., p.fg, "Export limit · H.264 at 30 fps");
                let count = studio::VIDEO_CAPS.len() as f32;
                let gap = 6.;
                let dw = (r.w - gap * (count - 1.)) / count;
                for (i, secs) in studio::VIDEO_CAPS.enumerate() {
                    let dr = Rect::new(r.x + (i as f32) * (dw + gap), r.y + 334.0, dw, 32.0);
                    if liquid::selection(cv, p, dr, &format!("{secs} s"), self.studio.clip_secs == secs, inp) {
                        self.studio.clip_secs = secs;
                    }
                }
                let mut rate = f32::from(self.studio.speed_pct);
                if self.slider(cv, p, "clip_speed", Rect::new(r.x, r.y + 374., r.w - 104., 32.), "Playback speed", &format!("{:.2}×", rate / 100.), &mut rate, 25., 300., inp) {
                    self.studio.speed_pct = rate.round() as u16;
                }
                if draw_btn(cv, p, Rect::new(r.x + r.w - 96., r.y + 374., 96., 32.), "Reset 1×", false, false, inp) {
                    self.studio.speed_pct = 100;
                }
                return self.draw_studio_preset_and_io_bar(cv, p, r, inp, false);
            }
            cv.text_clip(Font::Regular, 12.0, Rect::new(r.x, r.y + 306.0, r.w, 22.0), p.muted, "Drag on watch preview to frame · Style presets keep your loaded photo.", false);
            return self.draw_studio_preset_and_io_bar(cv, p, r, inp, true);
        }
    }

    fn draw_studio_clock_tab(&mut self, cv: &mut Canvas, p: Paint, r: Rect, inp: InputState) {
        cv.text(Font::Semibold, 13.0, r.x, r.y, p.fg, "Clock style");
        let sw = (r.w - 32.0) / 5.0;
        for style in 1u8..=10 {
            let idx = usize::from(style - 1);
            let col = (idx % 5) as f32;
            let row = (idx / 5) as f32;
            let br = Rect::new(r.x + col * (sw + 8.0), r.y + 22.0 + row * 38.0, sw, 30.0);
            if liquid::selection(cv, p, br, WatchFaceLayout::style_name(style), self.studio.layout.style == style, inp) {
                self.studio.layout.style = style;
                self.studio.layout = self.studio.layout.normalized();
            }
        }

        cv.text(Font::Semibold,13.,r.x,r.y+99.,p.fg,&format!("Watch font {}  ·  Samples only. D3 renders its own digits.",self.studio.layout.font));
        let fw=(r.w-42.)/8.;
        for f in 1u8..=8 {
            let fr=Rect::new(r.x+f32::from(f-1)*(fw+6.),r.y+119.,fw,34.);
            let active=self.studio.layout.font==f;
            let over=fr.contains(inp.mx,inp.my);
            cv.register(fr);
            cv.rounded(fr,8.,if active{theme::blend(p.raised,p.accent,0.22)}else if over{theme::blend(p.raised,p.fg,0.08)}else{p.raised},255);
            cv.text_clip(clock_sample(f),17.,fr,p.fg,"08:42",true);
            if active{cv.ring(fr,8.,1.5,p.accent);}
            if over&&inp.clicked{self.studio.layout.font=f;}
        }

        let left_w = 236.0;
        let right_x = r.x + left_w + 18.0;
        let right_w = r.w - left_w - 18.0;
        cv.text(Font::Semibold, 13.0, r.x, r.y + 161.0, p.fg, "Clock size");
        cv.text(Font::Semibold, 13.0, right_x, r.y + 161.0, p.fg, "Position");

        let valid_sizes = WatchFaceLayout::valid_sizes(self.studio.layout.style);
        let sz_w = (left_w - 8.0 * (valid_sizes.len().saturating_sub(1) as f32)) / (valid_sizes.len().max(1) as f32);
        for (i, &sz) in valid_sizes.iter().enumerate() {
            let lbl = match sz { 1 => "Small", 2 => "Medium", _ => "Large" };
            let sr = Rect::new(r.x + (i as f32) * (sz_w + 8.0), r.y + 180.0, sz_w, 32.0);
            if liquid::selection(cv, p, sr, lbl, self.studio.layout.size == sz, inp) {
                self.studio.layout.size = sz;
            }
        }

        let valid_pos = WatchFaceLayout::valid_positions(self.studio.layout.style);
        let pos_w = (right_w - 8.0 * (valid_pos.len().saturating_sub(1) as f32)) / (valid_pos.len().max(1) as f32);
        for (i, &pos) in valid_pos.iter().enumerate() {
            let pr = Rect::new(right_x + (i as f32) * (pos_w + 8.0), r.y + 180.0, pos_w, 32.0);
            if liquid::selection(cv, p, pr, WatchFaceLayout::pos_name(pos), self.studio.layout.pos == pos, inp) {
                self.studio.layout.pos = pos;
            }
        }

        cv.text(Font::Semibold, 13.0, r.x, r.y + 221.0, p.fg, "Clock color · #RRGGBB");
        let rgb = self.studio.clock_rgb();
        if let Some(c) = draw_color_swatches(cv, p, Rect::new(r.x, r.y + 241.0, r.w, 30.0), rgb, inp) {
            self.studio.set_clock_rgb(c);
        }
        let hex_str = format!("#{rgb:06X}");
        self.input(cv, p, EditField::ClockHex, Rect::new(r.x, r.y + 276.0, 122.0, 30.0), &hex_str, "#FFFFFF", inp);
        cv.surface(Rect::new(r.x + 130.0, r.y + 276.0, 36.0, 30.0), rgb, p.line);
        if draw_btn(cv, p, Rect::new(r.x + 174.0, r.y + 276.0, 104.0, 30.0), "Reset White", false, false, inp) {
            self.studio.set_clock_rgb(0xFF_FFFF);
        }
        let wrist=self.studio.layout.wrist_switch;
        if liquid::selection(cv,p,Rect::new(r.x+286.,r.y+276.,r.w-286.,30.),if wrist{"Switch on wrist raise · On"}else{"Switch on wrist raise · Off"},wrist,inp){
            self.studio.layout.wrist_switch=!wrist;
        }
        self.backing_controls(cv,p,r,inp,true);
    }

    fn backing_controls(&mut self,cv:&mut Canvas,p:Paint,r:Rect,inp:InputState,clock:bool) {
        let mut b=if clock{self.studio.clock_back}else{self.studio.widgets_back};
        let label=if clock{"Clock backing"}else{"Widget backing"};
        cv.text(Font::Semibold,13.,r.x,r.y+317.,p.fg,label);
        let w=(r.w-18.)/4.;
        for (i,s) in studio::BackStyle::ALL.into_iter().enumerate(){
            if liquid::selection(cv,p,Rect::new(r.x+i as f32*(w+6.),r.y+338.,w,30.),s.label(),b.style==s,inp){
                b.style=s;
            }
        }
        if b.style!=studio::BackStyle::None{
            let mut alpha=f32::from(b.opacity);
            let name=if clock{"clock_alpha"}else{"widget_alpha"};
            if self.slider(cv,p,name,Rect::new(r.x,r.y+377.,194.,36.),"Opacity",&format!("{}%",b.opacity),&mut alpha,0.,100.,inp){
                b.opacity=alpha.round()as u8;
            }
            let colors=[0x172334,0x000000,0xFFFFFF,0x504460,0x12586F,0x8B454F,0x165545,0x544736];
            let sw=(r.w-210.-7.*6.)/8.;
            for (i,color) in colors.into_iter().enumerate(){
                let sr=Rect::new(r.x+210.+i as f32*(sw+6.),r.y+379.,sw,30.);
                cv.register(sr);
                cv.rounded(sr,8.,color,255);
                if !p.solid && cv.opacity() < 0.36 { cv.line(sr.x+6.,sr.y+15.,sr.x+sw-6.,sr.y+15.,2.8,color); }
                cv.ring(sr,8.,if b.tint==color{2.}else{1.},if b.tint==color{p.accent}else{p.edge});
                if sr.contains(inp.mx,inp.my)&&inp.clicked{b.tint=color;}
            }
        }
        cv.text_clip(Font::Regular,12.,Rect::new(r.x,r.y+421.,r.w,20.),p.muted,if clock{"Push updates backings. Sync all also applies the wrist switch."}else{"Widgets apply to this face. Push again to move or change backings."},false);
        if clock{self.studio.clock_back=b;}else{self.studio.widgets_back=b;}
    }

    fn draw_studio_widgets_tab(&mut self, cv: &mut Canvas, p: Paint, r: Rect, inp: InputState) {
        cv.text(Font::Semibold, 13.0, r.x, r.y, p.fg, "Select a corner here or in the preview");
        let cw = (r.w - 24.0) * 0.25;
        let corner_short = ["TL", "TR", "BL", "BR"];
        let corner_full = ["TOP-LEFT (C1)", "TOP-RIGHT (C2)", "BOTTOM-LEFT (C3)", "BOTTOM-RIGHT (C4)"];
        for (i, &tag) in corner_short.iter().enumerate() {
            let cur = self.studio.layout.widgets.get(i).copied().unwrap_or(GalleryWidget::None);
            let cr = Rect::new(r.x + (i as f32) * (cw + 8.0), r.y + 22.0, cw, 36.0);
            if liquid::selection(cv, p, cr, &format!("{tag} · {}", cur.short_label()), self.studio_corner == i, inp) {
                self.studio_corner = i;
            }
        }

        let cname = corner_full.get(self.studio_corner).copied().unwrap_or("CORNER");
        cv.text(Font::Semibold, 13.0, r.x, r.y + 74.0, p.fg, &format!("Widget for {cname}"));
        let active_w = self.studio.layout.widgets.get(self.studio_corner).copied().unwrap_or(GalleryWidget::None);
        for (i, &wdg) in GalleryWidget::ALL.iter().enumerate() {
            let col = (i % 4) as f32;
            let row = (i / 4) as f32;
            let wr = Rect::new(r.x + col * (cw + 8.0), r.y + 96.0 + row * 40.0, cw, 32.0);
            if liquid::selection(cv, p, wr, wdg.short_label(), active_w == wdg, inp)
                && let Some(slot) = self.studio.layout.widgets.get_mut(self.studio_corner)
            {
                *slot = wdg;
            }
        }

        cv.text(Font::Semibold, 13.0, r.x, r.y + 232.0, p.fg, "Presets for all four corners");
        let presets: [(&str, [GalleryWidget; 4]); 4] = [
            ("Health Quad", [GalleryWidget::HeartRate, GalleryWidget::Battery, GalleryWidget::Steps, GalleryWidget::Weather]),
            ("Vitals Pro", [GalleryWidget::HeartRate, GalleryWidget::SpO2, GalleryWidget::BloodPressure, GalleryWidget::Stress]),
            ("Clean Minimal", [GalleryWidget::Date, GalleryWidget::Battery, GalleryWidget::None, GalleryWidget::None]),
            ("Clear All", [GalleryWidget::None; 4]),
        ];
        for (i, &(lbl, arr)) in presets.iter().enumerate() {
            let pr = Rect::new(r.x + (i as f32) * (cw + 8.0), r.y + 254.0, cw, 34.0);
            if liquid::selection(cv, p, pr, lbl, self.studio.layout.widgets == arr, inp) {
                self.studio.layout.widgets = arr;
            }
        }

        self.backing_controls(cv,p,r,inp,false);
    }

    fn draw_studio_layers_tab(&mut self, cv: &mut Canvas, p: Paint, r: Rect, inp: InputState) -> UiAction {
        // 1. Baked HUD Frame
        cv.text(Font::Semibold, 13.0, r.x, r.y, p.fg, "Frame · 408 × 480");
        let fw = (r.w - 30.0) / 6.0;
        let frame_short = ["None", "Hairline", "Brackets", "Reticle", "Scrim", "Split"];
        for (i, &fk) in FrameKind::ALL.iter().enumerate() {
            let lbl = frame_short.get(i).copied().unwrap_or(fk.label());
            let fr = Rect::new(r.x + (i as f32) * (fw + 6.0), r.y + 20.0, fw, 30.0);
            if liquid::selection(cv, p, fr, lbl, self.studio.frame_kind == fk, inp) {
                self.studio.frame_kind = fk;
            }
        }
        if let Some(c) = draw_color_swatches(cv, p, Rect::new(r.x, r.y + 58.0, r.w, 24.0), self.studio.frame_color, inp) {
            self.studio.frame_color = c;
        }

        cv.fill(Rect::new(r.x, r.y + 94.0, r.w, 1.0), p.line, 255);

        let text_open = self.active_edit == Some(EditField::StudioText) || !self.studio.text.text.is_empty();
        if text_open {
            self.draw_studio_text_layer(cv, p, r, inp);
        } else {
            let add = Rect::new(r.x, r.y + 110., 130., 34.);
            if draw_btn(cv, p, add, "+ Add text", false, false, inp) {
                self.begin_edit(EditField::StudioText, "");
                self.hover_input = true;
                self.focus.edit_rect = Some(Rect::new(r.x, r.y + 128., 242., 34.));
            }
        }
        let offset = if text_open { 0. } else { 88. };
        self.draw_studio_sticker(cv, p, Rect::new(r.x, r.y - offset, r.w, r.h + offset), inp)
    }

    fn draw_studio_text_layer(&mut self, cv: &mut Canvas, p: Paint, r: Rect, inp: InputState) {
        cv.text(Font::Semibold, 13.0, r.x, r.y + 106.0, p.fg, "Text layer");
        let txt_val = self.studio.text.text.clone();
        self.input(cv, p, EditField::StudioText, Rect::new(r.x, r.y + 128.0, 242.0, 34.0), &txt_val, "Enter text", inp);
        let brand = self.studio.text.brand_font;
        if liquid::selection(cv, p, Rect::new(r.x + 250.0, r.y + 128.0, 126.0, 34.0), if brand { "Font · Brand" } else { "Font · Clean" }, brand, inp) {
            self.studio.text.brand_font = !brand;
        }
        let sh = self.studio.text.shadow;
        if liquid::selection(cv, p, Rect::new(r.x + 384.0, r.y + 128.0, 108.0, 34.0), if sh { "Shadow · On" } else { "Shadow · Off" }, sh, inp) {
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
        if self.slider(cv, p, "st_tsz", Rect::new(r.x, r.y + 204.0, sw3, 30.0), "Size", &format!("{}px", tsz.round() as u16), &mut tsz, 12.0, 56.0, inp) {
            self.studio.text.size = tsz.round() as u16;
        }
        let mut tx = f32::from(self.studio.text.x_pct);
        if self.slider(cv, p, "st_tx", Rect::new(r.x + sw3 + 8.0, r.y + 204.0, sw3, 30.0), "Pos X", &format!("{:+}%", tx.round() as i8), &mut tx, -100.0, 100.0, inp) {
            self.studio.text.x_pct = tx.round() as i8;
        }
        let mut ty = f32::from(self.studio.text.y_pct);
        if self.slider(cv, p, "st_ty", Rect::new(r.x + (sw3 + 8.0) * 2.0, r.y + 204.0, sw3, 30.0), "Pos Y", &format!("{:+}%", ty.round() as i8), &mut ty, -100.0, 100.0, inp) {
            self.studio.text.y_pct = ty.round() as i8;
        }
    }

    fn draw_studio_sticker(&mut self, cv: &mut Canvas, p: Paint, r: Rect, inp: InputState) -> UiAction {
        let sw3 = (r.w - 16.0) / 3.0;
        cv.fill(Rect::new(r.x, r.y + 248.0, r.w, 1.0), p.line, 255);

        // 3. Alpha PNG Sticker / Logo Layer
        cv.text(Font::Semibold, 13.0, r.x, r.y + 260.0, p.fg, "Sticker or logo · transparent PNG");
        if liquid::selection(cv, p, Rect::new(r.x, r.y + 282.0, 176.0, 34.0), "Choose PNG Sticker…", !self.studio.sticker.path.is_empty(), inp) {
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
        if self.slider(cv, p, "st_sc", Rect::new(r.x, r.y + 326.0, sw3, 30.0), "Scale", &format!("{}%", sc.round() as u8), &mut sc, 0.0, 100.0, inp) {
            self.studio.sticker.scale_pct = sc.round() as u8;
        }
        let mut sx = f32::from(self.studio.sticker.x_pct);
        if self.slider(cv, p, "st_sx", Rect::new(r.x + sw3 + 8.0, r.y + 326.0, sw3, 30.0), "Pos X", &format!("{:+}%", sx.round() as i8), &mut sx, -100.0, 100.0, inp) {
            self.studio.sticker.x_pct = sx.round() as i8;
        }
        let mut sy = f32::from(self.studio.sticker.y_pct);
        if self.slider(cv, p, "st_sy", Rect::new(r.x + (sw3 + 8.0) * 2.0, r.y + 326.0, sw3, 30.0), "Pos Y", &format!("{:+}%", sy.round() as i8), &mut sy, -100.0, 100.0, inp) {
            self.studio.sticker.y_pct = sy.round() as i8;
        }

        cv.text_clip(Font::Regular, 12.0, Rect::new(r.x, r.y + 374.0, r.w, 22.0), p.muted, "0% hides the sticker. At +/-100%, the layer center is at the canvas edge.", false);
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
            if liquid::selection(cv,p,b,style.label(),self.wear.style==style, inp){self.wear.style=style;}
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
        let cw=snap.watch.link.connected();
        self.bind_layout(cw);
        let scope=self.studio.mode;
        let lw = 356.0;

        // Left Card: Interactive 408×480 Watch D3 Stage & Quick Sync
        let stage = Rect::new(w.x, w.y, lw, w.h);
        let stage_act = if self.studio_tab == StudioTab::Wear { self.wear_preview(cv,p,stage); UiAction::None } else { self.draw_studio_stage(cv,p,stage,cw,inp) };
        if scope!=self.studio.mode||self.page!=Page::Studio{
            self.cancel_layout();
            self.slot_target=None;
            self.bind_layout(cw);
        }
        if !matches!(stage_act, UiAction::None) {
            self.cancel_layout();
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
            if liquid::selection(cv, p, tr, lbl, self.studio_tab == tab, inp) {
                self.studio_tab = tab;
            }
        }
        cv.fill(Rect::new(c2.x + 18.0, c2.y + 50.0, c2.w - 36.0, 1.0), p.line, 255);

        let body = Rect::new(c2.x + 20.0, c2.y + 62.0, c2.w - 40.0, c2.h - 74.0);
        let before=self.studio.layout.clone();
        let action=match self.studio_tab {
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
        };
        if !matches!(action,UiAction::None)||self.studio_tab==StudioTab::Wear{
            self.cancel_layout();
            return action;
        }
        if inp.clicked&&matches!(self.studio_tab,StudioTab::Clock|StudioTab::Widgets) {
            self.layout_auto.edit(&before,&self.studio.layout,inp.now);
        }
        action
    }

    // -----------------------------------------------------------------------
    // Page 5: Watch Faces — On-Watch Photo/Video Slots + Installed .hwt Faces
    // -----------------------------------------------------------------------

    fn slot_capacity(max:Option<u8>)->String {
        max.filter(|n|*n>0).map_or_else(||"?".to_owned(),|n|n.to_string())
    }

    fn page_faces(&mut self, cv: &mut Canvas, p: Paint, w: Rect, snap: &AppSnapshot, inp: InputState) -> UiAction {
        let cw = snap.watch.link.connected();
        let lw = 438.0;

        // Left Card: On-Watch Photo & Video Slot Manager (Reorder ↑/↓, Delete ×, Built-in Toggle)
        let c1 = Rect::new(w.x, w.y, lw, w.h);
        cv.surface(c1, p.panel, p.line);

        let p_cnt = cw.map_or(0, |c| c.gallery_photos.len());
        let p_max = Self::slot_capacity(cw.map(|c|c.gallery_max));
        let v_cnt = cw.map_or(0, |c| c.gallery_videos.iter().filter(|v| v.is_custom()).count());
        let v_max = Self::slot_capacity(cw.map(|c|c.video_max));
        let tw = (c1.w - 44.0) * 0.5;
        if liquid::selection(cv, p, Rect::new(c1.x + 18.0, c1.y + 12.0, tw, 30.0), &format!("Photo Slots ({p_cnt}/{p_max})"), self.face_tab == FaceTab::Photo, inp) {
            self.face_tab = FaceTab::Photo;
            self.gallery_scroll = 0;
        }
        if liquid::selection(cv, p, Rect::new(c1.x + 26.0 + tw, c1.y + 12.0, tw, 30.0), &format!("Video Slots ({v_cnt}/{v_max})"), self.face_tab == FaceTab::Video, inp) {
            self.face_tab = FaceTab::Video;
            self.gallery_scroll = 0;
        }
        cv.fill(Rect::new(c1.x + 16.0, c1.y + 50.0, c1.w - 32.0, 1.0), p.line, 255);

        // Quick action bar: jump to Screen Studio + Built-in video toggle / Refresh
        let lang = self.settings.language;
        let ay = c1.y + 60.0;
        if draw_btn(cv, p, Rect::new(c1.x + 18.0, ay, 198.0, 34.0), crate::i18n::tr(lang, "Open Screen Studio →"), false, false, inp) {
            self.slot_target=None;
            self.studio.mode = if self.face_tab == FaceTab::Video { ScreenMode::Video } else { ScreenMode::Photo };
            self.page = Page::Studio;
        }
        match self.face_tab {
            FaceTab::Photo => {
                if draw_btn(cv, p, Rect::new(c1.x + 224.0, ay, c1.w - 242.0, 34.0), crate::i18n::tr(lang, "Refresh Slots"), false, false, inp) {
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
        cv.text_clip(Font::Regular, 12.0, Rect::new(c1.x + 18.0, c1.y + c1.h - 32.0, c1.w - 36.0, 20.0), p.muted, "Select a row to edit its layout. Thumbnails are local only.", false);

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
                let p_max = Self::slot_capacity(cw.map(|c|c.gallery_max));
                cv.text(Font::Semibold, 13.0, r.x, r.y, p.fg, &format!("Photos · {}/{p_max} · reorder or remove", photos.len()));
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
                    let edit=Rect::new(row.x,row.y,row.w-108.,row.h);
                    if liquid::selection(cv,p,edit,&format!("#{} · {}",vi+1,ph.name),false,inp) {
                        self.some_slot(cw,false,&ph.name);
                        return UiAction::None;
                    }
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
                cv.text(Font::Semibold,13.,r.x,r.y,p.fg,&format!("Videos · {} custom · {presets} built-in",custom.len()));
                let lr=Rect::new(r.x,r.y+24.,r.w,(r.h-24.).max(60.));
                let vis=(lr.h/60.).max(1.)as usize;
                if lr.contains(inp.mx,inp.my)&&inp.wheel.abs()>0.1{
                    self.gallery_scroll-=inp.wheel.signum()as i32*60;
                }
                self.gallery_scroll=self.gallery_scroll.clamp(0,custom.len().saturating_sub(vis)as i32*60);
                let st=(self.gallery_scroll/60)as usize;
                let identity=cw.map_or("",|w|w.mac_str.as_str());
                self.thumbs.request(identity,&custom,inp.now);
                if custom.is_empty(){
                    cv.text(Font::Regular,13.5,lr.x,lr.y+8.,p.muted,"No custom videos yet · Push a clip from Studio.");
                }
                for (vi,v) in custom.iter().enumerate().skip(st).take(vis){
                    let row=Rect::new(lr.x,lr.y+((vi-st)as f32)*60.,lr.w,58.);
                    if vi > st {
                        cv.fill(Rect::new(row.x, row.y - 2.0, row.w, 1.0), p.line, 150);
                    }
                    let thumb=Rect::new(row.x+2.,row.y+3.,44.2,52.);
                    let img=self.thumbs.image(identity,&v.mp4);
                    if let Some(pixels)=img{
                        cv.blit_plane(thumb,studio::thumbs::W,studio::thumbs::H,pixels);
                    }else{
                        cv.ring(thumb,7.,1.,p.edge);
                        cv.text_clip(Font::Regular,15.,thumb,p.muted,"—",true);
                    }
                    let editable=v.kind==2 && !v.hidden;
                    let preview=if !editable{"Unavailable"}else if img.is_some(){"Edit layout · Saved preview"}else{"Edit layout · No preview"};
                    let edit=Rect::new(row.x,row.y,row.w-108.,row.h);
                    if editable { cv.register(edit); }
                    let hov=editable&&edit.contains(inp.mx,inp.my);
                    cv.text_clip(Font::Semibold,13.,Rect::new(row.x+57.,row.y+6.,row.w-166.,22.),if hov{p.accent}else{p.fg},&format!("#{} · {}",vi+1,v.mp4),false);
                    cv.text_clip(Font::Regular,12.,Rect::new(row.x+57.,row.y+28.,row.w-166.,22.),p.muted,preview,false);
                    if hov&&inp.clicked {
                        self.some_slot(cw,true,&v.mp4);
                        return UiAction::None;
                    }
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
        let lang = self.settings.language;
        cv.surface(c2, p.panel, p.line);
        let faces = cw.map_or(&[][..], |c| c.faces.as_slice());
        cv.text(Font::Semibold, 14.0, c2.x + 18.0, c2.y + 15.0, p.fg, &format!("{} · {}", crate::i18n::tr(lang, "Watch faces"), faces.len()));
        if draw_btn(cv, p, Rect::new(c2.x + c2.w - 104.0, c2.y + 8.0, 86.0, 28.0), crate::i18n::tr(lang, "Refresh"), false, false, inp) {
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
            cv.text_clip(Font::Semibold, 12.5, Rect::new(row.x + row.w - 86.0, row.y, 78.0, row.h), if f.is_current() { theme::blend(p.ok,p.fg,0.36) } else { p.muted }, f.badge(), true);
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
            cv.text(Font::Semibold, 13.0, tx, hy + 12.0, p.fg, "Selected .hwt file");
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
        if draw_btn(cv, p, Rect::new(c2.x + 18.0, fy, fw, 36.0), crate::i18n::tr(lang, "Activate"), true, false, inp)
            && let Some(f) = faces.get(self.selected_face)
        {
            return UiAction::Watch(WatchCmd::ActivateFace { name: f.name.clone(), version: f.version.clone() });
        }
        let dk = faces.get(self.selected_face).map_or_else(String::new, |f| format!("del_face:{}", f.name));
        if draw_btn(cv, p, Rect::new(c2.x + 18.0 + fw + 10.0, fy, fw, 36.0), crate::i18n::tr(lang, if self.armed(&dk, inp.now) { "Confirm?" } else { "Delete" }), false, true, inp)
            && let Some(f) = faces.get(self.selected_face)
            && self.arm(&dk, "Click Delete again within 4s to remove watch face.", inp.now)
        {
            return UiAction::Watch(WatchCmd::DeleteFace { name: f.name.clone(), version: f.version.clone() });
        }
        if draw_btn(cv, p, Rect::new(c2.x + 18.0 + (fw + 10.0) * 2.0, fy, fw, 36.0), crate::i18n::tr(lang, "Pick .hwt…"), false, false, inp) {
            return UiAction::PickHwt;
        }
        if draw_btn(cv, p, Rect::new(c2.x + 18.0 + (fw + 10.0) * 3.0, fy, fw, 36.0), crate::i18n::tr(lang, "Replace Slot"), has_hwt, false, inp) {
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

    fn audio_toggle(&mut self, dir: crate::audio::Direction) {
        if self.audio.busy() || self.audio.routes.get(dir).intent().is_none() {
            return;
        }
        self.audio_last_dir = Some(dir);
        self.audio.run(Some(dir));
    }

    fn draw_header_audio(
        &mut self,
        cv: &mut Canvas,
        p: Paint,
        ink: u32,
        speaker_r: Rect,
        mic_r: Rect,
        connected: bool,
        inp: InputState,
    ) {
        use crate::audio::{Direction, Route};
        use crate::i18n::tr;
        let lang = self.settings.language;
        for (dir, title, r) in [
            (Direction::Speaker, tr(lang, "Sound to watch"), speaker_r),
            (Direction::Mic, tr(lang, "Watch microphone"), mic_r),
        ] {
            cv.register(r);
            let hover = r.contains(inp.mx, inp.my);
            let route = self.audio.routes.get(dir);
            let saved_pref = match dir {
                Direction::Speaker => self.settings.watch.audio_speaker,
                Direction::Mic => self.settings.watch.audio_mic,
            };
            let ready_on = matches!(route, Route::Ready { enabled: true, .. });
            let ready_off = matches!(route, Route::Ready { enabled: false, .. })
                || (!connected && saved_pref == Some(false));
            let clickable = connected && !self.audio.busy() && route.intent().is_some();
            if ready_on {
                let alpha = if hover && clickable {
                    if inp.down { 88 } else { 68 }
                } else {
                    46
                };
                cv.rounded(r.inflate(-2.0), 16.0, p.accent, alpha);
            } else if hover && clickable {
                cv.rounded(r.inflate(-2.0), 16.0, p.fg, if inp.down { 36 } else { 16 });
            }
            let icon_color = if ready_on {
                theme::blend(p.accent, ink, 0.28)
            } else if ready_off {
                if hover && clickable { ink } else { p.muted }
            } else {
                theme::blend(p.muted, p.panel, 0.45)
            };
            let slash_color = theme::blend(p.err, ink, 0.22);
            liquid::audio_glyph(
                cv,
                dir,
                ready_on,
                ready_off,
                r.x + (r.w - 18.0) * 0.5,
                r.y + (r.h - 18.0) * 0.5,
                icon_color,
                slash_color,
            );
            if hover {
                let status = if !connected {
                    tr(lang, "Offline")
                } else if self.audio.busy() {
                    tr(lang, "Updating...")
                } else {
                    route.label()
                };
                self.audio_tip = Some((r.x + r.w * 0.5, format!("{title}: {status}")));
            }
            if hover && clickable && inp.clicked {
                self.commit_edit();
                if self.active_edit.is_none() {
                    self.audio_toggle(dir);
                }
            }
        }
    }

    #[allow(clippy::too_many_lines)]
    fn page_media(&mut self, cv: &mut Canvas, p: Paint, w: Rect, snap: &AppSnapshot, inp: InputState) -> UiAction {
        use crate::i18n::tr;
        let lang = self.settings.language;
        let cw = snap.watch.link.connected();
        let col_w = (w.w - 14.0) * 0.5;
        let top_h = w.h - 144.0;

        // Top Left: Watch Music Storage
        let c1 = Rect::new(w.x, w.y, col_w, top_h);
        cv.surface(c1, p.panel, p.line);
        let mhdr = cw.map_or(tr(lang, "Music").into(), |c| format!("{} · {} · {} MB", tr(lang, "Music"), c.songs.len(), c.music_free_mb));
        cv.text_clip(Font::Semibold, 13.5, Rect::new(c1.x + 18.0, c1.y + 10.0, c1.w - 245.0, 24.0), p.fg, &mhdr, false);
        let running = cw.and_then(|c| match &c.transfer {
            TransferState::Running { label, pct } => Some((label.as_str(), *pct)),
            TransferState::Idle => None,
        });
        if draw_btn(cv, p, Rect::new(c1.x + c1.w - 224.0, c1.y + 8.0, 76.0, 28.0), tr(lang, "Refresh"), false, false, inp) {
            return UiAction::Watch(WatchCmd::RefreshMusic);
        }
        if running.is_some() {
            if draw_btn(cv, p, Rect::new(c1.x + c1.w - 140.0, c1.y + 8.0, 122.0, 28.0), tr(lang, "Cancel"), false, true, inp) {
                return UiAction::Watch(WatchCmd::CancelTransfer);
            }
        } else if draw_btn(cv, p, Rect::new(c1.x + c1.w - 140.0, c1.y + 8.0, 122.0, 28.0), tr(lang, "+ Upload Audio"), true, false, inp) {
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
        let ahdr = cw.map_or(tr(lang, "Apps").into(), |c| {
            if c.app_os_info.is_empty() { tr(lang, "Apps").into() } else { format!("{} · {}", tr(lang, "Apps"), c.app_os_info) }
        });
        cv.text_clip(Font::Semibold, 13.5, Rect::new(c2.x + 18.0, c2.y + 10.0, c2.w - 236.0, 24.0), p.fg, &ahdr, false);
        if draw_btn(cv, p, Rect::new(c2.x + c2.w - 210.0, c2.y + 8.0, 76.0, 28.0), tr(lang, "Refresh"), false, false, inp) {
            return UiAction::Watch(WatchCmd::RefreshApps);
        }
        if draw_btn(cv, p, Rect::new(c2.x + c2.w - 126.0, c2.y + 8.0, 108.0, 28.0), tr(lang, "+ Install .hap"), false, false, inp) {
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

        let account=Rect::new(w.x,w.y+top_h+14.,w.w,130.);
        self.account_panel(cv,p,account,snap.watch.account_linked,inp)
    }

    // -----------------------------------------------------------------------
    // Theme & Custom 4-Color Picker Popover
    // -----------------------------------------------------------------------

    fn draw_overlay(&mut self, cv: &mut Canvas, p: Paint, anchor: Rect, inp: InputState) {
        if self.overlay == Overlay::ThemeMenu {
            let (w, h) = cv.logical_size();
            let ox = if self.expanded { RAIL } else { 0.0 };
            let full_w = w + ox;
            let raw_inp = liquid_glass_win::window::InputState {
                mx: inp.mx + ox,
                my: inp.my,
                down: inp.down,
                pressed: inp.pressed,
                clicked: inp.clicked,
                right_clicked: false,
                press_x: if inp.pressed { inp.mx + ox } else { self.raw_press.0 },
                press_y: if inp.pressed { inp.my } else { self.raw_press.1 },
                wheel: inp.wheel,
                ctrl: false,
                shift: false,
                now: inp.now,
            };
            let lg_inp = self.ui_kit.begin_frame(raw_inp, p.still);
            let lg_lang = map_lg_lang(self.settings.language);
            let mut dummy_scale = 100u16;
            let cfg = liquid_glass_win::ui::AppearanceConfig {
                show_ui_scale: false,
                default_theme: theme::pulse_default(),
                default_ui_scale: 100,
            };
            let preedit = (!self.ime_preedit.is_empty()).then_some(self.ime_preedit.as_str());
            let outcome = cv.with_window_origin(|lg_cv| {
                lg_cv.controls.clear();
                let out = liquid_glass_win::ui::draw_appearance_studio(
                    &mut self.appearance,
                    &mut self.ui_kit,
                    lg_cv,
                    p.lg,
                    &mut self.settings.theme,
                    &mut dummy_scale,
                    cfg,
                    &lg_lang,
                    full_w,
                    h,
                    preedit,
                    lg_inp,
                );
                let _ = self.ui_kit.end_frame(lg_cv, p.lg, full_w, h, false);
                out
            });
            // Mirror controls back to workspace-local coordinates for cursor feedback.
            cv.controls = cv
                .inner
                .controls
                .iter()
                .map(|r| Rect::new(r.x - ox, r.y, r.w, r.h))
                .collect();
            if outcome.closed {
                self.overlay = Overlay::None;
            }
            return;
        }
        let Overlay::ColorPicker(slot) = self.overlay else {
            return;
        };
        let menu_r = Rect::new(anchor.x + anchor.w - 250.0, anchor.y + anchor.h + 6.0, 250.0, 236.0);
        if inp.clicked && !menu_r.contains(inp.mx, inp.my) {
            self.commit_edit();
            self.overlay = Overlay::None;
            return;
        }
        cv.with_modal_glass(menu_r, 18.0, p.panel, p.line, p.solid, p.lg.dark, |cv| {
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
            if !p.solid && cv.opacity() < 0.36 {
                cv.line(sample.x+12.,sample.y+14.,sample.x+sample.w-12.,sample.y+14.,2.5,cur);
            }
        });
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
        let paper=if theme::is_dark(p.bg){theme::blend(p.panel,p.fg,0.085)}
                  else{theme::blend(p.panel,p.fg,0.069)};
        if p.solid {
            cv.rounded_ink(r,9.,paper,255);
        } else {
            cv.rounded(r,9.,paper,255);
            cv.push_glass(
                r,
                9.0,
                crate::canvas::GlassCorner::Squircle,
                crate::canvas::GlassKind::Input,
                2,
                paper,
                if p.lg.dark { 0.42 } else { 0.54 },
                if hov { 0.7 } else { 0.0 },
                0.0,
                if active { 1.0 } else { 0.0 },
                0.85,
            );
        }
        if active || invalid || hov || cv.accessibility.high_contrast {
            cv.ring(r,9.,if active{1.8}else{1.},if invalid{p.err}else if active{p.accent}else{p.edge});
        }
        let mut r = r;
        if let Some(max) = field.encoded_chars() {
            let value = if active { &self.edit_buf } else { val };
            let n = field.encoder_input(value).chars().count();
            let hint = format!("{n}/{max}");
            let w = cv.measure(Font::Regular, 12., &hint) + 10.;
            cv.text_clip(Font::Regular, 12., Rect::new(r.x + r.w - w, r.y, w, r.h),
                if n > max { p.err } else { p.muted }, &hint, false);
            r.w -= w;
        }
        let mut text=if active { self.edit_buf.clone() } else if val.is_empty(){placeholder.to_owned()}else{val.to_owned()};
        if field==EditField::AccountId && (active||!val.is_empty()){
            text="\u{2022}".repeat(text.chars().count());
        }
        let mut fg=if active || !val.is_empty(){p.fg}else{p.muted};
        if active && self.focus.selected{
            cv.rounded(r.inflate(-4.),6.,p.accent,50);
            if !p.solid && cv.opacity() < 0.36 {
                let w=cv.measure(Font::Regular,14.,&text).min(r.w-20.);
                cv.line(r.x+10.,r.y+r.h-5.,r.x+10.+w,r.y+r.h-5.,1.4,p.accent);
            }
            fg=theme::legible(fg,&[theme::blend(p.bg,p.accent,50./255.)]);
        }
        if active && !self.focus.selected{
            text.push('|');
            let bytes=cv.fitting_bytes(Font::Regular,14.,&text,r.w-30.,true);
            text.drain(..text.len()-bytes);
        }
        cv.text_clip(Font::Regular,14.,Rect::new(r.x+10.,r.y,r.w-20.,r.h),fg,&text,false);
    }

    #[allow(clippy::too_many_arguments)]
    fn slider(&mut self, cv: &mut Canvas, p: Paint, id: &'static str, r: Rect, label: &str, val_lbl: &str, val: &mut f32, min: f32, max: f32, inp: InputState) -> bool {
        cv.register(r);
        let mut changed = false;
        let appearance=matches!(id,"opacity"|"blur"|"clock_alpha"|"widget_alpha");
        let inset=appearance||matches!(id,"clip_speed"|"st_zoom");
        if inset && self.focus.focused(r) && let Some(last)=self.focus.endpoint{
            *val=if last {max} else {min};changed=true;
        }
        if self.focus.focused(r) && self.focus.nudge!=0 {
            let step=if id=="st_zoom" || max-min<=1. {0.01} else {1.};
            *val=(*val+f32::from(self.focus.nudge)*step).clamp(min,max);
            changed=true;
        }
        if inp.down && (self.drag_slider == Some(id) || (self.drag_slider.is_none() && inp.pressed && r.contains(inp.mx, inp.my))) {
            self.drag_slider = Some(id);
            let frac = if inset {((inp.mx-r.x-10.)/(r.w-20.).max(1.)).clamp(0.,1.)}
                else {((inp.mx - r.x) / r.w.max(1.0)).clamp(0.0, 1.0)};
            let next = min + frac * (max - min);
            if (next - *val).abs() > 1e-4 {
                *val = next;
                changed = true;
            }
        }
        let frac = ((*val - min) / (max - min).max(1e-4)).clamp(0.0, 1.0);
        if !appearance {
            if p.solid {
                cv.rounded_ink(r, 10., p.raised, 255);
            } else {
                cv.rounded(r, 10., p.raised, 255);
                cv.push_glass(
                    r,
                    10.0,
                    crate::canvas::GlassCorner::Squircle,
                    crate::canvas::GlassKind::Input,
                    2,
                    p.raised,
                    0.32,
                    if r.contains(inp.mx, inp.my) { 0.6 } else { 0.0 },
                    0.0,
                    0.0,
                    0.85,
                );
            }
        }
        let rail=Rect::new(r.x+10.,r.y+r.h-if appearance {6.}else{5.},r.w-20.,3.0);
        cv.rounded_ink(rail,1.5,if appearance {p.edge}else{p.line},255);
        cv.rounded_ink(Rect::new(rail.x,rail.y,(rail.w*frac).max(3.0),rail.h),1.5,p.accent,255);
        let x=rail.x+rail.w*frac;
        let cy=rail.y+1.5;
        let hot = r.contains(inp.mx,inp.my) || self.drag_slider==Some(id);
        let kr = if appearance { if hot && !p.still { 7.0 } else { 6.0 } } else if hot && !p.still { 5.2 } else { 4.4 };
        cv.dot(x, cy, kr, 0xff_ffff);
        cv.ring(Rect::new(x - kr, cy - kr, kr * 2.0, kr * 2.0), kr, 1.3, p.accent);
        cv.text_clip(Font::Regular, 13.0, Rect::new(r.x + 10.0, r.y, r.w * 0.70, if appearance {r.h-13.}else{r.h}), p.fg, label, false);
        let instant;
        let val_lbl=if appearance{instant=format!("{:.0}%",*val);instant.as_str()}else{val_lbl};
        let vw = cv.measure(Font::Semibold, 13.0, val_lbl);
        cv.text(Font::Semibold, 13.0, r.x + r.w - 10.0 - vw, r.y + (r.h - 13.0) * 0.5 - if appearance {7.5}else{1.0}, p.fg, val_lbl);
        changed
    }
}

fn map_lg_lang(lang: crate::i18n::Lang) -> liquid_glass_win::i18n::Lang {
    match lang {
        crate::i18n::Lang::En => liquid_glass_win::i18n::Lang::En,
        crate::i18n::Lang::Ru => liquid_glass_win::i18n::Lang::Ru,
        crate::i18n::Lang::Ja => liquid_glass_win::i18n::Lang::Ja,
        crate::i18n::Lang::Zh => liquid_glass_win::i18n::Lang::Zh,
        crate::i18n::Lang::Ko => liquid_glass_win::i18n::Lang::Ko,
    }
}

fn clock_sample(id:u8)->Font {
    match id {2=>Font::Thin,3=>Font::Brand,4=>Font::Mono,5=>Font::Serif,6=>Font::Condensed,7=>Font::Slanted,8=>Font::Typewriter,_=>Font::Semibold}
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
        if !p.solid && cv.opacity() < 0.36 {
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
    let pressed = hov && inp.down;
    let rect = if pressed && !p.still { r.inflate(-0.75) } else { r };
    let radius = if !primary && cv.origin > 0.0 && r.h <= 41.0 {
        (r.h * 0.32).min(12.0)
    } else {
        r.h * 0.5
    };
    let corner = if radius >= r.h * 0.48 {
        crate::canvas::GlassCorner::Capsule
    } else {
        crate::canvas::GlassCorner::Squircle
    };

    let (fill, stroke, text) = if danger {
        let raw = if hov {
            theme::blend(p.panel, p.err, if pressed { 0.24 } else { 0.16 })
        } else {
            p.raised
        };
        let fg = theme::legible(theme::blend(p.err, p.fg, 0.30), &[raw, p.panel]);
        (raw, theme::blend(raw, p.err, 0.55), fg)
    } else if primary {
        let base = if pressed {
            theme::blend(p.accent, p.on_accent, 0.14)
        } else if hov {
            theme::blend(p.accent, p.fg, 0.09)
        } else {
            p.accent
        };
        let (safe_fill, ink_col) = p.lg.primary_button_colors(base, p.panel);
        (safe_fill, safe_fill, ink_col)
    } else {
        let f = if hov {
            theme::blend(p.panel, p.fg, if pressed { 0.20 } else { 0.14 })
        } else {
            p.raised
        };
        let surf = p.lg.glass_surface(p.panel, f, 0.38);
        (
            f,
            if hov { p.edge } else { theme::blend(p.raised, p.fg, 0.08) },
            theme::legible(p.fg, &[surf, f]),
        )
    };

    if p.solid {
        cv.rounded_ink(rect, radius, fill, 255);
        if fill != stroke || hov || cv.accessibility.high_contrast {
            cv.ring(rect, radius, 1.0, if cv.accessibility.high_contrast { p.fg } else { stroke });
        }
    } else {
        cv.rounded(rect, radius, fill, 255);
        let kind = if primary && !danger {
            crate::canvas::GlassKind::PrimaryBtn
        } else {
            crate::canvas::GlassKind::Button
        };
        let tint_strength = if primary && !danger {
            0.94
        } else if danger {
            0.46
        } else {
            0.38
        };
        cv.push_glass(
            rect,
            radius,
            corner,
            kind,
            2,
            fill,
            tint_strength,
            if hov { 1.0 } else { 0.0 },
            if pressed { 1.0 } else { 0.0 },
            if primary { 1.0 } else { 0.0 },
            if primary { 1.08 } else { 0.92 },
        );
        if cv.accessibility.high_contrast {
            cv.ring(rect, radius, 1.2, p.fg);
        } else if danger && (hov || pressed) {
            cv.ring_alpha(rect, radius, 1.1, p.err, 210);
        } else if p.still && primary && hov {
            cv.ring(r, r.h * 0.5, if pressed { 1.8 } else { 1.0 }, p.fg);
        }
    }
    cv.text_clip(
        if primary || danger || hov { Font::Semibold } else { Font::Regular },
        if r.h >= 34.0 { 14.0 } else { 13.0 },
        rect,
        text,
        label,
        true,
    );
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
        cv.text(Font::Semibold, 13.0, tr.x + 14.0, tr.y + 10.0, p.muted, k);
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

/// Renders `HiDPI` (1.25×) offscreen visual-audit BMPs for all pages + all 4 Screen Studio tabs (`--audit`).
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
        let mut render = |u: &mut UiState| {
            cv.begin(980, 700, 1., u.settings.theme.palette()[0]);
            let _ = u.render_and_update(
                &mut cv,
                &snap,
                InputState {
                    mx: -1.,
                    my: -1.,
                    down: false,
                    pressed: false,
                    clicked: false,
                    wheel: 0.,
                    now: Instant::now(),
                },
            );
            (
                cv.pixels().to_vec(),
                cv.opacity(),
                cv.is_solid(),
                cv.inner.glass_elements.len(),
            )
        };
        let (open, open_op, open_solid, open_glass) = render(&mut ui);
        assert_eq!(render(&mut ui).0, open); // static frame must be deterministic
        assert!((open_op - 0.44).abs() < 0.001 && !open_solid);
        assert!(open_glass > 0);
        assert_eq!(open[460 * 980 + 571] >> 24, 255);
        assert_eq!(open[350 * 980 + 481] >> 24, 255);
        ui.settings.theme.reduce_transparency = true;
        let (solid, solid_op, is_solid, solid_glass) = render(&mut ui);
        assert!(solid.iter().all(|px| px >> 24 == 255));
        assert!(is_solid && solid_op == 1.0);
        assert_eq!(solid_glass, 0);
        // Both foreground sample points stay 100% opaque in glass and solid modes,
        // while solid mode paints opaque control surfaces directly instead of emitting GPU glass.
        assert_eq!(solid[460 * 980 + 571] >> 24, 255);
        assert_eq!(solid[350 * 980 + 481] >> 24, 255);
        assert_ne!(solid, open);
        Ok(())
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
    fn header_audio_detects_routes_across_pages() -> Result<(),String> {
        let mac=std::env::var("NYADES_D3_TEST_ADDRESS").map_err(|e|e.to_string())?;
        let mut snap=AppSnapshot::default();
        snap.watch.link=LinkState::Connected(Box::new(crate::watch::ConnectedWatch{mac_str:mac,..Default::default()}));
        let mut ui=UiState::new(Settings::default(),false);ui.page=Page::Media;
        let mut cv=Canvas::new()?;
        let inp=InputState{mx:-1.,my:-1.,down:false,pressed:false,clicked:false,wheel:0.,now:Instant::now()};
        cv.begin(1220,700,1.0,ui.settings.theme.palette()[0]);
        cv.start_workspace(true);
        for _ in 0..50 {
            let _=ui.render_and_update(&mut cv,&snap,inp);
            if !ui.audio.busy(){break}
            std::thread::sleep(Duration::from_millis(20));
        }
        let sr=ui.audio.routes.get(crate::audio::Direction::Speaker).intent();
        let mr=ui.audio.routes.get(crate::audio::Direction::Mic).intent();
        assert!(sr.is_some() && mr.is_some());
        // Hovering header speaker icon shows its status tooltip without mutating hardware.
        let hover=InputState{mx:597.,my:35.,clicked:false,..inp};
        let _=ui.render_and_update(&mut cv,&snap,hover);
        snap.watch.account_linked=false; snap.watch.account_hint.clear();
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
            tracker: Default::default(),
            vrchat_running: false,
            legacy_error:false,
            feedback:Default::default(),
            pkt_per_sec: 0.0,
            channels: Vec::new(),
            chatbox_preview: String::new(),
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
        // Compact 980×700 window: Appearance Studio (760×566) centered at (110, 67), rx = 504..848.
        let _=click(&mut ui,762.,158.);
        assert!(ui.settings.theme.hue_shift>0);
        let _=click(&mut ui,804.,137.);
        assert_eq!(ui.settings.theme.hue_shift,0);
        let _=click(&mut ui,820.,507.);
        let _=click(&mut ui,820.,537.);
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
        let press=InputState{mx:855.,my:292.,down:true,pressed:true,clicked:false,wheel:0.,now:Instant::now()};
        let _=ui.render_and_update(&mut cv,&snap,press);
        snap.watch.link=LinkState::Connected(Box::new(crate::watch::ConnectedWatch{
            layout_session:71, contact_device:crate::watch::contact_gate::ContactDevice::CurrentD3,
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
    for (x,page) in [(434.,Page::Contacts),(546.,Page::Output),(322.,Page::Pulse)] {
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
        let _ = click(&mut ui,&snap, InputState { mx: 924.0, my: 402.0, ..input });
        assert!(ui.settings.contact.active);
        let _ = click(&mut ui,&snap, InputState { mx: 924.0, my: 93.0, ..input });
        assert!(ui.settings.contact.zones[0].enabled);
        assert!(!ui.settings.contact.zones[1].enabled);
        ui.active_edit = Some(EditField::ContactAddress(0));
        "/avatar/parameters/OnlyThis$Head".clone_into(&mut ui.edit_buf);
        ui.commit_edit();
        assert_eq!(ui.settings.contact.zones[0].address, "/avatar/parameters/OnlyThis$Head");
        let button = InputState { mx: 855.0, my: 292.0, ..input };
        assert!(matches!(click(&mut ui,&snap, button), UiAction::None));
        snap.watch.link = LinkState::Connected(Box::new(crate::watch::ConnectedWatch {
            layout_session:71, contact_device:crate::watch::contact_gate::ContactDevice::CurrentD3,
            info: crate::proto::ProductInfo { model: "RIV-B10".into(), ..Default::default() },
            ..Default::default()
        }));
        assert!(matches!(click(&mut ui,&snap, button), UiAction::TestTouch(0,_)));
        Ok(())
    }
}

#[cfg(all(test, not(feature = "study")))]
pub(crate) mod production_tests;

#[cfg(feature = "study")]
impl UiState {
    /// View state only. Called exclusively by the opt-in hidden fixture runner.
    pub(crate) fn audit_view_state(&mut self,state:&str,now:Instant) {
        let prompt=match state {
            "clear"=>Some(account::CLEAR), "forget"=>Some("forget_tok"),
            "delete-face"=>Some("del_face:demo-dial"),
            "delete-song"=>Some("del_song:1"), "delete-app"=>Some("del_app:example.timer"),
            _=>None,
        };
        if let Some(key)=prompt {self.confirm=Some((key.into(),now+Duration::from_secs(8)));}
        if matches!(state,"speaker-prompt"|"mic-prompt") {
            let d=if state=="speaker-prompt" {crate::audio::Direction::Speaker} else {crate::audio::Direction::Mic};
            let route=self.audio.routes.get(d);
            self.confirm=Some((format!("audio:{d:?}:{route:?}"),now+Duration::from_secs(4)));
        }
        match state {
            "help"=>self.connection.help=true,
            "zones"|"timing"=>self.touch_zone=6,
            "preview"=>{self.touch_zone=4;self.touch_demo=Some("Local preview · Left hand · no notification sent".into());},
            "alarm"=>{self.alarm_time="06:45".into();self.alarm_label="Morning walk".into();self.alarm_repeat=0x60;},
            "account"=>{self.begin_edit(EditField::AccountId,"");self.edit_buf="12345678".to_owned();},
            "collapsed"=>self.rail_folded=2,
            "notification"=>{self.notif_title="Studio".into();self.notif_body="Export finished".into();},
            "error"=>self.set_err("Preview · Could not apply. Check your settings."),
            _=>{}
        }
    }
}
