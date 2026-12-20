//! HiDPI native raster canvas, antialiased controls and glyph atlas.

mod glass;
use ab_glyph::{Font as _, FontRef, GlyphId, ScaleFont, point};
use std::collections::HashMap;
use tiny_skia::{Paint, PathBuilder, PixmapMut, Stroke, StrokeDash, Transform};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Font {
    Regular = 0,
    Semibold = 1,
    Brand = 2,
    // 3 and 4 are reserved glyph-cache keys for symbols and CJK fallback.
    Thin = 5, Mono, Serif, Condensed, Slanted, Typewriter,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn inflate(self,delta:f32)->Self {
        Self::new(self.x-delta,self.y-delta,self.w+2.*delta,self.h+2.*delta)
    }

    pub fn contains(self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

struct Glyph {
    left: i32,
    top: i32,
    w: usize,
    alpha: Vec<u8>,
}

/// A transient rendering constraint. It never becomes a stored theme.
#[derive(Clone, Copy, Default)]
pub(crate) struct Accessibility {
    pub(crate) solid:bool,
    pub(crate) still:bool,
    pub(crate) high_contrast:bool,
}
pub struct Canvas {
    pub(crate) accessibility:Accessibility,
    w: u32,
    h: u32,
    scale: f32,
    pub(crate) pixels: Vec<u32>,
    optics:glass::Cache,
    pub(crate) origin:f32,
    pub(crate) content:Vec<u32>,
    pub(crate) glass:[f32;24],
    pub(crate) window_active:bool,
    #[cfg(feature="rust-glass-ui")] pub(crate) mirrors:Vec<crate::rust_layer::Control>,
    #[cfg(feature="rust-glass-ui")] pub(crate) rg_fallback:bool,
    #[cfg(feature="rust-glass-ui")] pub(crate) plot_cache:crate::rust_layer::PlotCache,
    #[cfg(feature="rust-glass-ui")] pub(crate) rg_blocked:bool,
    #[cfg(feature="rust-glass-ui")] pub(crate) surfaces:Vec<u32>,
    #[cfg(feature="rust-glass-ui")] pub(crate) split:bool,
    #[cfg(feature="rust-glass-ui")] pub(crate) in_popup:bool,
    #[cfg(feature="rust-glass-ui")] pub(crate) rg_down:bool,
    pub controls: Vec<Rect>,
    #[cfg(feature="rust-glass-study")] pub(crate) audit_labels:bool,
    #[cfg(feature="rust-glass-study")] pub(crate) audit_text: Vec<(Rect,u32,String)>,
    fonts: [FontRef<'static>; 11],
    glyphs: HashMap<(usize, u32, GlyphId), Glyph>,
}

fn em<F: ab_glyph::Font>(face: &F, px: f32) -> f32 {
    px * face.height_unscaled() / face.units_per_em().unwrap_or(1000.0)
}

fn windows_fonts_dir() -> std::path::PathBuf {
    std::env::var_os("SystemRoot")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(r"C:\Windows"))
        .join("Fonts")
}

/// Lazily loads OS fallback fonts (Japanese, Simplified Chinese, Korean, general)
/// only when a character is missing from Segoe UI and BeyondSymbols.
fn fallback_fonts() -> &'static [FontRef<'static>] {
    use std::sync::OnceLock;
    static DATA: OnceLock<Vec<Vec<u8>>> = OnceLock::new();
    static REFS: OnceLock<Vec<FontRef<'static>>> = OnceLock::new();
    REFS.get_or_init(|| {
        let blobs = DATA.get_or_init(|| {
            let dir = windows_fonts_dir();
            let groups: [&[&str]; 4] = [
                &["YuGothM.ttc", "YuGothR.ttc", "meiryo.ttc", "msgothic.ttc"],
                &["msyh.ttc", "msyhl.ttc", "simhei.ttf"],
                &["malgun.ttf", "malgunsl.ttf"],
                &["segoeui.ttf", "arial.ttf", "consola.ttf"],
            ];
            let mut out = Vec::new();
            for group in groups {
                if let Some(bytes) = group.iter().find_map(|f| std::fs::read(dir.join(f)).ok()) {
                    out.push(bytes);
                }
            }
            out
        });
        blobs
            .iter()
            .filter_map(|b| {
                FontRef::try_from_slice_and_index(b, 0)
                    .or_else(|_| FontRef::try_from_slice(b))
                    .ok()
            })
            .collect()
    })
}

fn resolve_fallback(ch: char) -> Option<(usize, &'static FontRef<'static>, GlyphId)> {
    for (i, f) in fallback_fonts().iter().enumerate() {
        let g = f.glyph_id(ch);
        if g.0 != 0 {
            return Some((100 + i, f, g));
        }
    }
    None
}

// Licensed through the user's OS. Never embed or distribute Windows font files.
fn system_font(weight: usize) -> &'static [u8] {
    use std::sync::OnceLock;
    static REG:OnceLock<Vec<u8>>=OnceLock::new();
    static SEMI:OnceLock<Vec<u8>>=OnceLock::new();
    static BRAND:OnceLock<Vec<u8>>=OnceLock::new();
    static SAMPLES:[OnceLock<Vec<u8>>;6]=[const{OnceLock::new()};6];
    let (slot, files)=match weight {
        5=>(&SAMPLES[0],["segoeuil.ttf","seguisl.ttf","segoeui.ttf"]),
        6=>(&SAMPLES[1],["consola.ttf","lucon.ttf","cour.ttf"]),
        7=>(&SAMPLES[2],["georgia.ttf","times.ttf","cambria.ttc"]),
        8=>(&SAMPLES[3],["impact.ttf","ariblk.ttf","tahomabd.ttf"]),
        9=>(&SAMPLES[4],["ariali.ttf","segoeuii.ttf","timesi.ttf"]),
        10=>(&SAMPLES[5],["courbd.ttf","cour.ttf","consolab.ttf"]),
        2=>(&BRAND,["segoeuib.ttf","seguisb.ttf","arialbd.ttf"]),
        1=>(&SEMI,["seguisb.ttf","segoeuib.ttf","arialbd.ttf"]),
        _=>(&REG,["segoeui.ttf","arial.ttf","tahoma.ttf"]),
    };
    slot.get_or_init(|| {
        let fonts = windows_fonts_dir();
        files.iter().find_map(|file|std::fs::read(fonts.join(file)).ok()).unwrap_or_default()
    })
}
pub(crate) const FONT_SYMBOLS: &[u8] = include_bytes!("../assets/BeyondSymbols.ttf");

impl Canvas {
    pub fn new() -> Result<Self, String> {
        let load = |bytes: &'static [u8]| FontRef::try_from_slice(bytes).map_err(|e| format!("Font load: {e}"));
        Ok(Self {
            w: 1,
            h: 1,
            scale: 1.0,
            pixels: vec![0],
            optics:Default::default(),origin:0.,content:Vec::new(),glass:[0.;24],window_active:true,
            #[cfg(feature="rust-glass-ui")] mirrors:Vec::new(),
            #[cfg(feature="rust-glass-ui")] rg_down:false,
            accessibility:Accessibility::default(),
            #[cfg(feature="rust-glass-ui")] rg_fallback:false,
            #[cfg(feature="rust-glass-ui")] plot_cache:Default::default(),
            #[cfg(feature="rust-glass-ui")] rg_blocked:false,
            #[cfg(feature="rust-glass-ui")] surfaces:Vec::new(),
            #[cfg(feature="rust-glass-ui")] split:false,
            #[cfg(feature="rust-glass-ui")] in_popup:false,
            controls:Vec::new(),
            #[cfg(feature="rust-glass-study")] audit_labels:false,
            #[cfg(feature="rust-glass-study")] audit_text:Vec::new(),
            fonts: [
                load(system_font(0))?,
                load(system_font(1)).or_else(|_|load(system_font(0)))?,
                load(system_font(2)).or_else(|_|load(system_font(0)))?,
                load(FONT_SYMBOLS)?,
                load(system_font(0))?, // glyph-cache slot 4 is reserved for fallback
                load(system_font(5)).or_else(|_|load(system_font(0)))?,
                load(system_font(6)).or_else(|_|load(system_font(0)))?,
                load(system_font(7)).or_else(|_|load(system_font(0)))?,
                load(system_font(8)).or_else(|_|load(system_font(0)))?,
                load(system_font(9)).or_else(|_|load(system_font(0)))?,
                load(system_font(10)).or_else(|_|load(system_font(0)))?,
            ],
            glyphs: HashMap::new(),
        })
    }

    pub fn begin(&mut self, w: u32, h: u32, scale: f32, bg: u32) {
        #[cfg(feature="rust-glass-study")] self.audit_text.clear();
        self.optics=Default::default();self.glass=[0.;24];self.origin=0.;
        #[cfg(feature="rust-glass-ui")]{self.mirrors.clear();self.rg_blocked=false;self.rg_down=false;self.split=false;self.in_popup=false;}
        self.w = w.max(1);
        self.h = h.max(1);
        let sc = scale.clamp(0.5, 3.0);
        if (sc - self.scale).abs() > 0.01 {
            self.scale = sc;
            self.glyphs.clear();
        }
        let len = (self.w as usize) * (self.h as usize);
        if self.pixels.len() != len {
            self.pixels.resize(len, bg | 0xFF00_0000);
        }
        self.pixels.fill(bg | 0xFF00_0000);
    }

    pub fn clear_transparent(&mut self) {
        self.pixels.fill(0);
    }

    pub fn chart_area(&mut self,pts:&[(f32,f32)],baseline:f32,rgb:u32){
        let s=self.scale;
        let width=self.w as usize;
        let bottom=(baseline*s).round().clamp(0.,self.h as f32)as usize;
        let fade=(s*225.).max(1.);
        for pair in pts.windows(2){
            let (x0,y0)=pair[0];let(x1,y1)=pair[1];
            let l=(x0+self.origin)*s;
            let r=(x1+self.origin)*s;
            let start=l.round().clamp(0.,self.w as f32)as usize;
            let end=r.round().clamp(0.,self.w as f32)as usize;
            for x in start..end{
                let t=((x as f32+0.5-l)/(r-l).max(0.001)).clamp(0.,1.);
                let top=((y0+(y1-y0)*t)*s).round().clamp(0.,bottom as f32)as usize;
                for y in top..bottom{
                    let p=&mut self.pixels[y*width+x];
                    let a=((bottom-y)as f32/fade*84.).min(95.)as u8;
                    *p=blend_px(*p,rgb,a);
                }
            }
        }
    }

    pub fn start_workspace(&mut self,active:bool){self.origin=crate::ui::RAIL;self.window_active=active;}
    pub fn pixels(&self) -> &[u32] {
        &self.pixels
    }

    pub fn size(&self) -> (usize, usize) {
        (self.w as usize, self.h as usize)
    }

    pub fn logical_size(&self) -> (f32, f32) {
        (self.w as f32 / self.scale-self.origin, self.h as f32 / self.scale)
    }

    fn sx(&self, v: f32) -> i32 {
        (v * self.scale).round() as i32
    }

    // The matte paint plane is separate from semantic ink. Compositing
    // nested fills HERE avoids accidental double alpha on cards and fields.
    #[cfg(feature="rust-glass-ui")]
    pub(crate) fn begin_ink(&mut self){
        self.split=!self.rg_fallback;
        self.surfaces.resize(self.pixels.len(),0);
        self.surfaces.fill(0);
    }
    #[cfg(feature="rust-glass-ui")]
    pub(crate) fn cut_ink(&mut self,r:Rect){
        if !self.split{return;}
        let x0=self.sx(self.origin+r.x).clamp(0,self.w as i32)as usize;
        let x1=self.sx(self.origin+r.x+r.w).clamp(0,self.w as i32)as usize;
        let y0=self.sx(r.y).clamp(0,self.h as i32)as usize;
        let y1=self.sx(r.y+r.h).clamp(0,self.h as i32)as usize;
        for i in y0..y1{
            let o=i*self.w as usize;
            if let Some(span)=self.pixels.get_mut(o+x0..o+x1){span.fill(0);}
        }
    }
    pub fn fill(&mut self, r: Rect, rgb: u32, alpha: u8) {
        #[cfg(feature="rust-glass-ui")]
        if self.split && r.w.min(r.h)>2.5 {
            std::mem::swap(&mut self.pixels,&mut self.surfaces);
            self.fill_plane(r,rgb,alpha);
            std::mem::swap(&mut self.pixels,&mut self.surfaces);
            return;
        }
        self.fill_plane(r,rgb,alpha);
    }
    fn fill_plane(&mut self,r:Rect,rgb:u32,alpha:u8){
        if r.w <= 0.0 || r.h <= 0.0 || alpha == 0 {
            return;
        }
        let x0 = self.sx(r.x+self.origin).clamp(0, self.w as i32) as usize;
        let y0 = self.sx(r.y).clamp(0, self.h as i32) as usize;
        let x1 = self.sx(r.x + self.origin + r.w).clamp(0, self.w as i32) as usize;
        let y1 = self.sx(r.y + r.h).clamp(0, self.h as i32) as usize;
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let w = self.w as usize;
        if alpha == 255 {
            for y in y0..y1 {
                if let Some(row) = self.pixels.get_mut(y * w + x0..y * w + x1) {
                    row.fill(rgb | 0xFF00_0000);
                }
            }
        } else {
            for y in y0..y1 {
                if let Some(row) = self.pixels.get_mut(y * w + x0..y * w + x1) {
                    for px in row {
                        *px = blend_px(*px, rgb, alpha);
                    }
                }
            }
        }
    }

    pub fn register(&mut self, r:Rect) {
        self.controls.push(r);
    }

    /// Scanline-rounded, antialiased rectangles with no full-window temporary.
    /// O(height + filled pixels); the focused ring only touches edge pixels.
    fn rect_layer(&mut self, r:Rect, radius:f32, width:f32, rgb:u32, alpha:u8) {
        if r.w<=0. || r.h<=0. || alpha==0{return;}
        let sc=self.scale;
        let left=(r.x+self.origin)*sc;let right=(r.x+r.w+self.origin)*sc;
        let top=r.y*sc;let bottom=(r.y+r.h)*sc;
        let rad=radius.max(0.).min(r.h.min(r.w)*0.5)*sc;
        let stroke=(width*sc).max(0.);
        let y0=top.floor().clamp(0.,self.h as f32) as usize;
        let y1=bottom.ceil().clamp(0.,self.h as f32) as usize;
        for y in y0..y1 {
            let row=y*self.w as usize;
            let py=y as f32+0.5;
            let dy=(top+rad-py).max(py-bottom+rad).max(0.);
            let inset=rad-(rad*rad-dy*dy).max(0.).sqrt();
            let x0=(left+inset).floor().clamp(0.,self.w as f32) as usize;
            let x1=(right-inset).ceil().clamp(0.,self.w as f32) as usize;
            if x1<=x0 {continue;}
            let edge=(py-top).min(bottom-py);
            let inner=(rad-stroke).max(0.);
            let hollow=stroke>0. && edge>stroke;
            let cut=if hollow{rad.max(stroke)-(inner*inner-dy*dy).max(0.).sqrt()}else{0.};
            let Some(span)=self.pixels.get_mut(row+x0..row+x1) else{continue};
            let mut margin=span.len();
            if !hollow && span.len()>2 && edge>=0.5 {
                let last=span.len()-1;
                if let Some(full)=span.get_mut(1..last) {
                    if alpha==255{full.fill(rgb|0xff00_0000);}
                    else if full.iter().all(|p|*p==0){full.fill((rgb&0xffffff)|(u32::from(alpha)<<24));}
                    else{for px in full{*px=blend_px(*px,rgb,alpha);}}
                }
                margin=1;
            } else if hollow {
                margin=((cut-inset+1.5).ceil() as usize).min(span.len());
            }
            let end=span.len().saturating_sub(margin).max(margin);
            for dx in (0..margin).chain(end..span.len()) {
                let Some(pixel)=span.get_mut(dx) else {continue};
                let x=(x0+dx) as f32+0.5;
                let offset=(x-left).min(right-x);
                let mut coverage=(offset-inset+0.5).clamp(0.,1.).min((edge+0.5).clamp(0.,1.));
                if hollow {coverage=coverage.min((cut-offset+0.5).clamp(0.,1.));}
                if coverage>0. {*pixel=blend_px(*pixel,rgb,(coverage*f32::from(alpha)).round()as u8);}
            }
        }
    }
    pub fn rounded(&mut self,r:Rect,radius:f32,rgb:u32,alpha:u8){
        #[cfg(feature="rust-glass-ui")]
        if self.split && r.w.min(r.h)>2.5 {
            std::mem::swap(&mut self.pixels,&mut self.surfaces);
            self.rect_layer(r,radius,0.,rgb,alpha);
            std::mem::swap(&mut self.pixels,&mut self.surfaces);
            // An unfilled control still has a visible edge at near-zero
            // opacity. Do not outline decorative shadows or hover washes.
            if self.glass[4]<0.36 && r.h>=5. && r.h<69. && r.w>=8. && alpha>=150 {
                let edge=if self.glass[3]>0.5 {0xf6f7ff}else{0x191a25};
                let a=((1.-self.glass[4]/0.36)*116.).round() as u8;
                self.rect_layer(r,radius,1.,edge,a);
            }
            return;
        }
        self.rect_layer(r,radius,0.,rgb,alpha);
    }
    pub fn ring(&mut self,r:Rect,radius:f32,width:f32,rgb:u32){
        self.ring_alpha(r,radius,width,rgb,255);
    }
    pub fn ring_alpha(&mut self,r:Rect,radius:f32,width:f32,rgb:u32,alpha:u8){
        self.rect_layer(r,radius,width,rgb,alpha);
    }

    pub fn border(&mut self, r: Rect, rgb: u32) {
        self.fill(Rect::new(r.x, r.y, r.w, 1.0), rgb, 255);
        self.fill(Rect::new(r.x, r.y + r.h - 1.0, r.w, 1.0), rgb, 255);
        self.fill(Rect::new(r.x, r.y, 1.0, r.h), rgb, 255);
        self.fill(Rect::new(r.x + r.w - 1.0, r.y, 1.0, r.h), rgb, 255);
    }

    pub fn surface(&mut self, r: Rect, fill: u32, stroke: u32) {
        if self.origin>0.&&r.h>=72.{
            self.rounded(r,18.,fill,255);return;
        }
        let radius=if r.h>=72. {16.}else{(r.h*0.32).min(11.)};
        self.rounded(r,radius,fill,255);
        if r.h<72. && fill!=stroke {self.ring(r,radius,1.,stroke);}
    }

    /// Blits an opaque/alpha `BGRA8` image scaled cleanly into logical rect `r`.
    pub fn blit_bgra(&mut self, r: Rect, src_w: u32, src_h: u32, bgra: &[u8]) {
        #[cfg(feature="rust-glass-ui")]
        if self.split {
            std::mem::swap(&mut self.pixels,&mut self.surfaces);
            self.blit_plane(r,src_w,src_h,bgra);
            std::mem::swap(&mut self.pixels,&mut self.surfaces);
            return;
        }
        self.blit_plane(r,src_w,src_h,bgra);
    }
    pub(crate) fn pixel_span(&self,r:Rect)->(u32,u32){
        let w=self.sx(r.x+self.origin+r.w)-self.sx(r.x+self.origin);
        let h=self.sx(r.y+r.h)-self.sx(r.y);
        (w.max(1)as u32,h.max(1)as u32)
    }
    pub(crate) fn blit_plane(&mut self,r:Rect,src_w:u32,src_h:u32,bgra:&[u8]){
        if r.w <= 0.0 || r.h <= 0.0 || src_w == 0 || src_h == 0 || bgra.len() < (src_w as usize) * (src_h as usize) * 4 {
            return;
        }
        let x0 = self.sx(r.x+self.origin).clamp(0, self.w as i32) as usize;
        let y0 = self.sx(r.y).clamp(0, self.h as i32) as usize;
        let x1 = self.sx(r.x + self.origin + r.w).clamp(0, self.w as i32) as usize;
        let y1 = self.sx(r.y + r.h).clamp(0, self.h as i32) as usize;
        let dw = x1.saturating_sub(x0);
        let dh = y1.saturating_sub(y0);
        if dw == 0 || dh == 0 {
            return;
        }
        let cw = self.w as usize;
        let sw = src_w as usize;
        let sh = src_h as usize;
        for dy in 0..dh {
            let sy = (dy * sh) / dh;
            let dst_row = (y0 + dy) * cw + x0;
            for dx in 0..dw {
                let sx = (dx * sw) / dw;
                let si = (sy * sw + sx) * 4;
                if let (Some(&b), Some(&g), Some(&rr), Some(&a), Some(dst)) = (
                    bgra.get(si),
                    bgra.get(si + 1),
                    bgra.get(si + 2),
                    bgra.get(si + 3),
                    self.pixels.get_mut(dst_row + dx),
                ) {
                    let rgb = (u32::from(rr) << 16) | (u32::from(g) << 8) | u32::from(b);
                    *dst = if a == 255 { rgb | 0xFF00_0000 } else { blend_px(*dst, rgb, a) };
                }
            }
        }
    }

    pub fn dot(&mut self, cx:f32, cy:f32, radius:f32, rgb:u32){
        let r=Rect::new(cx-radius,cy-radius,2.*radius,2.*radius);
        // Small dots are state marks. A larger control knob becomes an
        // outline instead of an opaque chip when the paper is transparent.
        #[cfg(feature="rust-glass-ui")]
        if self.split && radius>6.5 {self.rounded(r,radius,rgb,255);return;}
        self.rect_layer(r,radius,0.,rgb,255);
    }

    pub fn line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, width: f32, rgb: u32) {
        self.polyline(&[(x1, y1), (x2, y2)], width, rgb, false);
    }

    pub fn polyline(&mut self, pts: &[(f32, f32)], width: f32, rgb: u32, dashed: bool) {
        let Some(&(x0, y0)) = pts.first() else { return };
        if pts.len()<2 {return;}
        let sc=self.scale;
        let (mut l,mut t,mut r,mut b)=(x0,y0,x0,y0);
        for &(x,y) in pts {l=l.min(x);t=t.min(y);r=r.max(x);b=b.max(y);}
        let ox=((l+self.origin-width-2.)*sc).floor().clamp(0.,self.w as f32) as usize;
        let oy=((t-width-2.)*sc).floor().clamp(0.,self.h as f32) as usize;
        let end_x=((r+self.origin+width+2.)*sc).ceil().clamp(0.,self.w as f32) as usize;
        let end_y=((b+width+2.)*sc).ceil().clamp(0.,self.h as f32) as usize;
        let (w,h)=(end_x.saturating_sub(ox),end_y.saturating_sub(oy));
        if w==0 || h==0 {return;}
        let mut pb=PathBuilder::new();
        pb.move_to((x0+self.origin)*sc-ox as f32, y0*sc-oy as f32);
        for &(x,y) in pts.iter().skip(1){pb.line_to((x+self.origin)*sc-ox as f32,y*sc-oy as f32);}
        let Some(path)=pb.finish() else{return};
        // Rasterize coverage only over the path's bounds rather than allocating
        // an entire display-sized buffer for each tiny navigation icon.
        let mut rgba=vec![0u8;w*h*4];
        if let Some(mut pm)=PixmapMut::from_bytes(&mut rgba,w as u32,h as u32){
            let mut paint=Paint::default();
            paint.set_color_rgba8(255,255,255,255);
            paint.anti_alias=true;
            let mut stroke=Stroke{width:width*sc,line_cap:tiny_skia::LineCap::Round,
                line_join:tiny_skia::LineJoin::Round,..Stroke::default()};
            if dashed{stroke.dash=StrokeDash::new(vec![4.*sc,3.*sc],0.);}
            pm.stroke_path(&path,&paint,&stroke,Transform::identity(),None);
        }
        for (i,pixels) in rgba.chunks_exact(w*4).enumerate(){
            let row=(oy+i)*self.w as usize+ox;
            if let Some(dst)=self.pixels.get_mut(row..row+w){
                for (d,&[_,_,_,a]) in dst.iter_mut().zip(pixels.as_chunks::<4>().0.iter()){
                    if a!=0 {*d=blend_px(*d,rgb,a);}
                }
            }
        }
    }

    // Select the real font face for small translucent captions. Use
    // identical metrics for layout and paint, never synthetic emboldening.
    fn typeface(&self,font:Font,px:f32)->Font {
        if cfg!(feature="rust-glass-ui") && self.origin>0. && self.glass[4]<0.36
            && matches!(font,Font::Regular) && px<=13.5 {
            Font::Semibold
        } else { font }
    }
    pub fn measure(&self, font: Font, px: f32, text: &str) -> f32 {
        self.run_span(font, px, text, f32::INFINITY, false).1
    }

    /// Byte count on a UTF-8 boundary. Measure only the visible edge of a long draft.
    pub(crate) fn fitting_bytes(&self, font: Font, px: f32, text: &str, width: f32, tail: bool) -> usize {
        self.run_span(font, px, text, width, tail).0
    }

    fn run_span(&self, font: Font, px: f32, text: &str, width: f32, tail: bool) -> (usize, f32) {
        let font=self.typeface(font,px);
        let spx = px * self.scale;
        let f_main = self.fonts.get(font as usize).unwrap_or(&self.fonts[0]);
        let f_sym = &self.fonts[3];
        let primary = f_main.as_scaled(em(f_main, spx));
        let symbols = f_sym.as_scaled(em(f_sym, spx));
        let mut cursor = 0.0f32;
        let mut bytes = 0;
        let mut chars = text.chars();
        while let Some(ch) = if tail { chars.next_back() } else { chars.next() } {
            let gid = primary.glyph_id(ch);
            let adv = if gid.0 != 0 {
                primary.h_advance(gid)
            } else {
                let sg = symbols.glyph_id(ch);
                if sg.0 != 0 {
                    symbols.h_advance(sg)
                } else if let Some((_, fb, fg)) = resolve_fallback(ch) {
                    fb.as_scaled(em(fb, spx)).h_advance(fg)
                } else {
                    primary.h_advance(primary.glyph_id(' '))
                }
            };
            if (cursor + adv) / self.scale > width { break; }
            cursor += adv;
            bytes += ch.len_utf8();
        }
        (bytes, cursor / self.scale)
    }

    pub fn text(&mut self, font: Font, px: f32, x: f32, y: f32, rgb: u32, text: &str) {
        let font=self.typeface(font,px);
        let spx = px * self.scale;
        let key_px = (spx * 16.0).round() as u32;
        let main = font as usize;
        let f_main = self.fonts.get(main).unwrap_or(&self.fonts[0]);
        let f_sym = &self.fonts[3];
        let primary = f_main.as_scaled(em(f_main, spx));
        let symbols = f_sym.as_scaled(em(f_sym, spx));
        let baseline = (y * self.scale + (spx + primary.ascent() + primary.descent()) * 0.5).round() as i32;
        let mut cx = (x+self.origin) * self.scale;

        for ch in text.chars() {
            let gid = primary.glyph_id(ch);
            let (fidx, fb_ref, use_gid, adv) = if gid.0 != 0 {
                (main, None, gid, primary.h_advance(gid))
            } else {
                let sg = symbols.glyph_id(ch);
                if sg.0 != 0 {
                    (3, None, sg, symbols.h_advance(sg))
                } else if let Some((fi, fb, fg)) = resolve_fallback(ch) {
                    (fi, Some(fb), fg, fb.as_scaled(em(fb, spx)).h_advance(fg))
                } else {
                    let fb = primary.glyph_id(if matches!(ch, '♥' | '♡') { '*' } else { ' ' });
                    (main, None, fb, primary.h_advance(fb))
                }
            };
            let g = self.glyphs.entry((fidx, key_px, use_gid)).or_insert_with(|| {
                if let Some(fb_font) = fb_ref {
                    rasterize_glyph(fb_font, use_gid, spx)
                } else {
                    let fref = self.fonts.get(fidx).unwrap_or(&self.fonts[0]);
                    rasterize_glyph(fref, use_gid, spx)
                }
            });
            if let Some(gh) = g.alpha.len().checked_div(g.w) {
                let gx0 = cx.round() as i32 + g.left;
                let gy0 = baseline + g.top;
                let cw = self.w as i32;
                let ch_i = self.h as i32;
                for row in 0..gh {
                    let py = gy0 + row as i32;
                    if py < 0 || py >= ch_i { continue; }
                    let dst_row = (py as usize) * (self.w as usize);
                    let src_row = row * g.w;
                    for col in 0..g.w {
                        let px_i = gx0 + col as i32;
                        if px_i < 0 || px_i >= cw { continue; }
                        if let (Some(&a), Some(dst)) = (g.alpha.get(src_row + col), self.pixels.get_mut(dst_row + px_i as usize))
                            && a > 0
                        {
                            *dst = if a == 255 { rgb | 0xFF00_0000 } else { blend_px(*dst, rgb, a) };
                        }
                    }
                }
            }
            cx += adv;
        }
        #[cfg(feature="rust-glass-study")] if self.audit_labels && !text.trim().is_empty(){
            let left=x+self.origin;
            self.audit_text.push((Rect::new(left,y,cx/self.scale-left,px),rgb,text.to_owned()));
        }
    }

    pub fn text_clip(&mut self, font: Font, px: f32, r: Rect, rgb: u32, text: &str, center: bool) {
        let max_w = (r.w - 10.0).max(8.0);
        let (bytes, measured) = self.run_span(font, px, text, max_w, false);
        let shortened;
        let (shown, tw) = if bytes < text.len() {
            let room = max_w - self.measure(font, px, "…");
            let n = self.fitting_bytes(font, px, text, room, false);
            shortened = format!("{}…", text.get(..n).unwrap_or_default());
            (shortened.as_str(), self.measure(font, px, &shortened))
        } else {
            (text, measured)
        };
        let x = if center { r.x + ((r.w - tw) * 0.5).max(4.0) } else { r.x };
        let y = r.y + (r.h - px) * 0.5 - 1.0;
        self.text(font, px, x, y, rgb, shown);
    }

    #[cfg(feature="study")]
    pub fn save_composite(&mut self,path:&std::path::Path,mut frame:Vec<u32>)->Result<(),String>{
        if frame.len()!=self.pixels.len(){return Err("Audit size changed".into());}
        std::mem::swap(&mut self.pixels,&mut frame);
        let result=self.save_bmp(path);
        std::mem::swap(&mut self.pixels,&mut frame);
        result
    }
    pub fn save_bmp(&self, path: &std::path::Path) -> Result<(), String> {
        let (w, h) = (self.w, self.h);
        let row_bytes = (w as usize) * 3;
        let pad = (4 - (row_bytes % 4)) % 4;
        let img_size = ((row_bytes + pad) * h as usize) as u32;
        let mut out = Vec::with_capacity(54 + img_size as usize);
        out.extend_from_slice(b"BM");
        out.extend_from_slice(&(54 + img_size).to_le_bytes());
        out.extend_from_slice(&[0u8; 4]);
        out.extend_from_slice(&54u32.to_le_bytes());
        out.extend_from_slice(&40u32.to_le_bytes());
        out.extend_from_slice(&w.to_le_bytes());
        out.extend_from_slice(&h.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&24u16.to_le_bytes());
        out.extend_from_slice(&[0u8; 24]);
        for y in (0..h as usize).rev() {
            for x in 0..w as usize {
                let p = self.pixels.get(y * w as usize + x).copied().unwrap_or(0);
                out.push((p & 0xFF) as u8);
                out.push(((p >> 8) & 0xFF) as u8);
                out.push(((p >> 16) & 0xFF) as u8);
            }
            out.extend(std::iter::repeat_n(0u8, pad));
        }
        if let Some(par) = path.parent() {
            let _ = std::fs::create_dir_all(par);
        }
        std::fs::write(path, out).map_err(|e| e.to_string())
    }
}

fn rasterize_glyph<F: ab_glyph::Font>(fref: &F, use_gid: GlyphId, spx: f32) -> Glyph {
    let mut extents = (f32::NEG_INFINITY, f32::INFINITY);
    rasterize_visible(fref, use_gid, spx, f32::NEG_INFINITY, f32::INFINITY, &mut extents)
}

fn rasterize_visible<F: ab_glyph::Font>(
    fref: &F, use_gid: GlyphId, spx: f32, left: f32, right: f32, extents: &mut (f32, f32),
) -> Glyph {
    if extents.1 <= left || extents.0 >= right {
        return Glyph { left: 0, top: 0, w: 0, alpha: Vec::new() };
    }
    let face = fref.as_scaled(em(fref, spx));
    let glyph = use_gid.with_scale_and_position(face.scale(), point(0.0, 0.0));
    if let Some(og) = fref.outline_glyph(glyph) {
        let bb = og.px_bounds();
        *extents = (bb.min.x, bb.max.x);
        // Ink can extend beyond the advance. Cull the actual outline, not the
        // text metrics, so edge glyphs and shadows keep their original pixels.
        if bb.max.x <= left || bb.min.x >= right {
            return Glyph { left: 0, top: 0, w: 0, alpha: Vec::new() };
        }
        let gw = (bb.width().ceil() as usize).max(1);
        let gh = (bb.height().ceil() as usize).max(1);
        let mut alpha = vec![0u8; gw * gh];
        og.draw(|gx, gy, cov| {
            if let Some(slot) = alpha.get_mut((gy as usize) * gw + (gx as usize)) {
                *slot = (cov * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        });
        Glyph { left: bb.min.x.floor() as i32, top: bb.min.y.floor() as i32, w: gw, alpha }
    } else {
        *extents = (f32::INFINITY, f32::NEG_INFINITY);
        Glyph { left: 0, top: 0, w: 0, alpha: Vec::new() }
    }
}

pub(crate) fn blend_px(bg: u32, fg: u32, alpha: u8) -> u32 {
    let ba=bg>>24;
    if ba==0 && alpha>0{return (fg&0x00ff_ffff)|(u32::from(alpha)<<24);}
    if ba<255 {
        // Canvas stores straight-alpha BGRA. Blend glyph coverage into it
        // without leaving opaque boxes around antialiased edges.
        let a=u32::from(alpha);
        let b=ba*(255-a);
        let weight=a*255+b;
        if weight==0 {return 0;}
        let ch=|n:u32|((((fg>>n)&255)*a*255+((bg>>n)&255)*b+weight/2)/weight)<<n;
        return (((weight+127)/255)<<24)|ch(16)|ch(8)|ch(0);
    }
    let a = u32::from(alpha);
    let inv = 255 - a;
    let r = (((bg >> 16) & 0xFF) * inv + ((fg >> 16) & 0xFF) * a) / 255;
    let g = (((bg >> 8) & 0xFF) * inv + ((fg >> 8) & 0xFF) * a) / 255;
    let b = ((bg & 0xFF) * inv + ((fg & 0xFF) * a)) / 255;
    0xFF00_0000 | (r << 16) | (g << 8) | b
}

/// Blends anti-aliased centered Cyrillic/Latin/CJK text onto an arbitrary `w × h` straight-alpha `BGRA8` buffer
/// (works on both opaque Watch D3 photo canvases and transparent PNG video overlay layers).
#[allow(clippy::too_many_arguments)]
pub fn draw_text_onto_bgra(
    bgra: &mut [u8],
    w: u32,
    h: u32,
    brand_font: bool,
    px: f32,
    center_x: f32,
    center_y: f32,
    rgb: u32,
    shadow: bool,
    text: &str,
) {
    if text.is_empty() || w == 0 || h == 0 || bgra.len() < (w as usize) * (h as usize) * 4 {
        return;
    }
    let Ok(f_main) = FontRef::try_from_slice(system_font(if brand_font {2} else {1})) else {
        return;
    };
    let Ok(f_sym) = FontRef::try_from_slice(FONT_SYMBOLS) else {
        return;
    };
    let primary = f_main.as_scaled(em(&f_main, px));
    let symbols = f_sym.as_scaled(em(&f_sym, px));

    // Center the full string without allocating an additional per-byte glyph list.
    let plan = text.chars().map(|ch| {
        let gid = primary.glyph_id(ch);
        if gid.0 != 0 {
            (0usize, None, gid, primary.h_advance(gid))
        } else {
            let sg = symbols.glyph_id(ch);
            if sg.0 != 0 {
                (1, None, sg, symbols.h_advance(sg))
            } else if let Some((fi, fb, fg)) = resolve_fallback(ch) {
                (fi, Some(fb), fg, fb.as_scaled(em(fb, px)).h_advance(fg))
            } else {
                let sp = primary.glyph_id(' ');
                (0, None, sp, primary.h_advance(sp))
            }
        }
    });
    let total_w = plan.clone().fold(0.0f32, |width, (_, _, _, advance)| width + advance);

    let start_x = center_x - total_w * 0.5;
    let baseline = (center_y + f32::midpoint(primary.ascent(), primary.descent())).round() as i32;
    let passes: [(i32, i32, u32, u8); 2] = if shadow {
        let sh = (px * 0.07).round().clamp(1.0, 4.0) as i32;
        [(sh, sh, 0x00_0000, 195), (0, 0, rgb, 255)]
    } else {
        [(0, 0, 0, 0), (0, 0, rgb, 255)]
    };

    // Cache horizontal extents only, not a bitmap per character. These bounds
    // are valid at this size and are shared by the shadow and foreground passes.
    let mut extents = HashMap::new();
    for (ox, oy, col, max_a) in passes {
        if max_a == 0 {
            continue;
        }
        let (sr, sg, sb) = (((col >> 16) & 0xFF) as u8, ((col >> 8) & 0xFF) as u8, (col & 0xFF) as u8);
        let mut cx = start_x;
        for (kind, fb_ref, gid, adv) in plan.clone() {
            let left = -cx.round() - ox as f32;
            let right = left + w as f32;
            let bb = extents.entry((kind, gid)).or_insert((f32::NEG_INFINITY, f32::INFINITY));
            let g = if let Some(fb) = fb_ref {
                rasterize_visible(fb, gid, px, left, right, bb)
            } else if kind == 1 {
                rasterize_visible(&f_sym, gid, px, left, right, bb)
            } else {
                rasterize_visible(&f_main, gid, px, left, right, bb)
            };
            if let Some(gh) = g.alpha.len().checked_div(g.w) {
                let gx0 = cx.round() as i32 + g.left + ox;
                let gy0 = baseline + g.top + oy;
                for row in 0..gh {
                    let py = gy0 + row as i32;
                    if py < 0 || py >= h as i32 {
                        continue;
                    }
                    let dst_row = (py as usize) * (w as usize) * 4;
                    let src_row = row * g.w;
                    for col_i in 0..g.w {
                        let px_i = gx0 + col_i as i32;
                        if px_i < 0 || px_i >= w as i32 {
                            continue;
                        }
                        if let Some(&cov) = g.alpha.get(src_row + col_i)
                            && cov > 0
                        {
                            let sa = ((u16::from(cov) * u16::from(max_a)) / 255) as u8;
                            let idx = dst_row + (px_i as usize) * 4;
                            if let Some(dst) = bgra.get_mut(idx..idx + 4) {
                                blend_bgra_over(dst, sb, sg, sr, sa);
                            }
                        }
                    }
                }
            }
            cx += adv;
        }
    }
}

/// Porter-Duff source-over alpha composite onto straight-alpha `BGRA8`.
pub fn blend_bgra_over(dst: &mut [u8], sb: u8, sg: u8, sr: u8, sa: u8) {
    if sa == 0 {
        return;
    }
    let Some([db, dg, dr, da_ref]) = dst.first_chunk_mut::<4>() else {
        return;
    };
    if sa == 255 {
        *db = sb;
        *dg = sg;
        *dr = sr;
        *da_ref = 255;
        return;
    }
    let da = u32::from(*da_ref);
    let sa32 = u32::from(sa);
    let inv = 255 - sa32;
    let out_a = sa32 + (da * inv) / 255;
    if out_a == 0 {
        return;
    }
    let denom = out_a * 255;
    *db = ((u32::from(sb) * sa32 * 255 + u32::from(*db) * da * inv) / denom).min(255) as u8;
    *dg = ((u32::from(sg) * sa32 * 255 + u32::from(*dg) * da * inv) / denom).min(255) as u8;
    *dr = ((u32::from(sr) * sa32 * 255 + u32::from(*dr) * da * inv) / denom).min(255) as u8;
    *da_ref = out_a.min(255) as u8;
}

#[cfg(all(test, feature = "study"))]
#[test]
fn numeric_limits_centered_text_keeps_visible_glyphs_and_shadows() {
    // All layers are synthetic. Fingerprints let us compare a before/after
    // pair on the same fonts without hard-coding an OS-specific pixel hash.
    let mut row = vec![0u8; 408 * 100 * 4];
    let long = "Workshop ".repeat(512);
    for &(font, px, x, shadow, line) in &[
        (false, 14., 204., false, "Studio 07:25"),
        (true, 23., 0., true, "Left + \u{2605}"),
        (false, 32., 408., true, "\u{041c}\u{0430}\u{0439} + Right"),
        (false, 42., 203.5, true, long.as_str()),
    ] {
        row.fill(0);
        let start = std::time::Instant::now();
        draw_text_onto_bgra(&mut row,408,100,font,px,x,50.,0xff8540,shadow,line);
        let elapsed = start.elapsed();
        assert!(row.chunks_exact(4).any(|p| p[3] != 0));
        if shadow {
            assert!(row.chunks_exact(4).any(|p| p[3] != 0 && p[2] == 0));
        }
        let fingerprint = row.iter().fold(0xcbf29ce484222325u64, |v,&n| {
            (v ^ u64::from(n)).wrapping_mul(0x100000001b3)
        });
        eprintln!("{} chars, {fingerprint:016x}, {elapsed:?}",line.chars().count());
    }
}
