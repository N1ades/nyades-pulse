//! Windows samples the outside world internally. Four clipped, shifted samples
//! of the mandated blur approximate the shoulder; not per-pixel ray tracing.
use super::{Compositor, Rect, SpriteVisual};
use std::sync::Mutex;
use windows::Foundation::{IPropertyValue, PropertyValue as P};
use windows::Graphics::Effects::*;
use windows::UI::Composition::{
    CompositionBackdropBrush, CompositionEffectSourceParameter, VisualCollection,
};
use windows::Win32::Foundation::{E_FAIL, E_INVALIDARG};
use windows::Win32::System::WinRT::Graphics::Direct2D::*;
use windows::core::{GUID, HSTRING, Interface, PCWSTR, Result, implement};
const BLUR: GUID = GUID::from_u128(0x1feb6d69_2fe6_4ac9_8c58_1d7f93e7a6a5);
const AFFINE: GUID = GUID::from_u128(0x6aa97485_6354_4cfc_908c_e4a74f62c96c);

#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
struct Node {
    id: GUID,
    name: Mutex<HSTRING>,
    properties: Vec<IPropertyValue>,
    source: IGraphicsEffectSource,
}
impl IGraphicsEffectSource_Impl for Node_Impl {}
impl IGraphicsEffect_Impl for Node_Impl {
    fn Name(&self) -> Result<HSTRING> {
        Ok(self
            .name
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone())
    }
    fn SetName(&self, name: &HSTRING) -> Result<()> {
        *self
            .name
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = name.clone();
        Ok(())
    }
}
impl IGraphicsEffectD2D1Interop_Impl for Node_Impl {
    fn GetEffectId(&self) -> Result<GUID> {
        Ok(self.id)
    }
    fn GetNamedPropertyMapping(
        &self,
        name: &PCWSTR,
        index: *mut u32,
        mapping: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING,
    ) -> Result<()> {
        if self.id!=BLUR || name.is_null() || index.is_null() || mapping.is_null() {
            return Err(E_INVALIDARG.into());
        }
        // WinRT guarantees a NUL-terminated property and writable out-pointers.
        // Never translate any other property to the standard-deviation slot.
        if unsafe { name.to_string() }.ok().as_deref()!=Some("StandardDeviation") {
            return Err(E_INVALIDARG.into());
        }
        unsafe{index.write(0);mapping.write(GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT);}
        Ok(())
    }
    fn GetPropertyCount(&self) -> Result<u32> {
        Ok(self.properties.len() as u32)
    }
    fn GetProperty(&self, i: u32) -> Result<IPropertyValue> {
        self.properties
            .get(i as usize)
            .cloned()
            .ok_or_else(|| E_INVALIDARG.into())
    }
    fn GetSourceCount(&self) -> Result<u32> {
        Ok(1)
    }
    fn GetSource(&self, i: u32) -> Result<IGraphicsEffectSource> {
        if i != 0 {
            return Err(E_INVALIDARG.into());
        }
        Ok(self.source.clone())
    }
}
pub(super) fn build(
    comp: &Compositor,
    host: &CompositionBackdropBrush,
    children: &VisualCollection,
) -> Result<Vec<SpriteVisual>> {
    let key = HSTRING::from("BackdropSrc");
    let mut out = Vec::new();
    for (dx, dy) in [(-3.5, 0.), (3.5, 0.), (0., -3.5), (0., 3.5)] {
        let blur: IGraphicsEffect = Node {
            id: BLUR,
            name: Mutex::new("RequiredBlur".into()),
            properties: vec![
                P::CreateSingle(2.)?.cast()?,
                P::CreateUInt32(1)?.cast()?,
                P::CreateUInt32(1)?.cast()?,
            ],
            source: CompositionEffectSourceParameter::Create(&key)?.cast()?,
        }
        .into();
        let transform: IGraphicsEffect = Node {
            id: AFFINE,
            name: Mutex::new("Refraction".into()),
            properties: vec![
                P::CreateUInt32(1)?.cast()?,
                P::CreateUInt32(1)?.cast()?,
                P::CreateSingleArray(&[1., 0., 0., 1., dx, dy])?.cast()?,
                P::CreateSingle(0.)?.cast()?,
            ],
            source: blur.cast()?,
        }
        .into();
        let factory = comp.CreateEffectFactory(&transform)?;
        let brush = factory.CreateBrush()?;
        brush.SetSourceParameter(&key, host)?;
        let band = comp.CreateSpriteVisual()?;
        band.SetBrush(&brush)?;
        band.SetOpacity(0.82)?;
        band.SetIsVisible(false)?;
        out.push(band);
    }
    for band in &out {
        children.InsertAtTop(band)?;
    }
    Ok(out)
}
pub(super) fn layout(
    comp: &Compositor,
    bands: &[SpriteVisual],
    (w, h): (u32, u32),
    rect: Option<Rect>,
) -> Result<()> {
    if let Some(r) = rect {
        let sc = r.w / if cfg!(feature="rust-glass-ui"){260.}else{220.};
        let mut size = bands
            .first()
            .ok_or_else(|| windows::core::Error::from_hresult(E_FAIL))?
            .Size()?;
        size.X = w as f32;
        size.Y = h as f32;
        // Full-height material beneath the sidebar. Only its document
        // edge has an exposed shoulder. The other edges meet the window.
        let clips=if cfg!(feature="rust-glass-ui") {
            [(0.,32.,6.,668.),(233.,30.,240.,670.),(16.,0.,210.,5.),(16.,695.,210.,700.)]
        }else{
            [(15.,46.,28.,654.),(220.,46.,233.,654.),(46.,15.,202.,28.),(46.,672.,202.,685.)]
        };
        for (band, (x0, y0, x1, y1)) in bands.iter().zip(clips) {
            band.SetSize(size)?;
            let clip = comp.CreateInsetClipWithInsets(
                x0 * sc,
                y0 * sc,
                (size.X - x1 * sc).max(0.),
                (size.Y - y1 * sc).max(0.),
            )?;
            band.SetClip(&clip)?;
            band.SetIsVisible(true)?;
        }
    } else {
        for b in bands {
            b.SetIsVisible(false)?;
        }
    }
    Ok(())
}

// Filter the Windows host, not our text and not an image of the desktop.
// D2D uses a Gaussian standard deviation (not a kernel radius). The property
// is updated in place, keeping effect creation out of the drag path.
#[cfg(feature="rust-glass-ui")]
pub(super) struct Backdrop {
    pub(super) brush: windows::UI::Composition::CompositionEffectBrush,
    key: HSTRING,
    pub(super) sigma:f32,
}
#[cfg(feature="rust-glass-ui")]
impl Backdrop {
    pub(super) fn new(comp:&Compositor,source:&CompositionBackdropBrush)->Result<Self> {
        let key:HSTRING="PulseBlur.StandardDeviation".into();
        let name:HSTRING="BackdropSrc".into();
        let effect:IGraphicsEffect=Node{
            id:BLUR,name:Mutex::new("PulseBlur".into()),
            properties:vec![P::CreateSingle(2.)?.cast()?,P::CreateUInt32(1)?.cast()?,P::CreateUInt32(1)?.cast()?],
            source:CompositionEffectSourceParameter::Create(&name)?.cast()?,
        }.into();
        let props:windows_collections::IIterable<HSTRING>=vec![key.clone()].into();
        let factory=comp.CreateEffectFactoryWithProperties(&effect,&props)?;
        let brush=factory.CreateBrush()?;
        brush.SetSourceParameter(&name,source)?;
        let mut b=Self{brush,key,sigma:-1.};
        b.set(2.)?;
        Ok(b)
    }
    pub(super) fn set(&mut self,sigma:f32)->Result<()> {
        if self.sigma!=sigma {
            self.brush.Properties()?.InsertScalar(&self.key,sigma)?;
            self.sigma=sigma;
        }
        Ok(())
    }
    #[cfg(feature="rust-glass-study")]
    pub(super) fn read(&self)->Result<f32>{
        let mut value=-1.;
        let status=self.brush.Properties()?.TryGetScalar(&self.key,&mut value)?;
        if status!=windows::UI::Composition::CompositionGetValueStatus::Succeeded || (value-self.sigma).abs()>1e-4{
            return Err(windows::core::Error::new(E_FAIL,"Gaussian setting was not applied"));
        }
        Ok(value)
    }
}
/// The strongest slider value fully filters high-frequency text behind the
/// window. It never multiplies or writes Pulse's independent content alpha.
/// Blur=0 bypasses all host filters. The neutral tone follows opacity, never blur.
#[cfg(feature="rust-glass-ui")]
pub(super) fn host_parameters(opacity:f32,blur:f32,scale:f32,solid:bool)->(f32,f32){
    let b=blur.clamp(0.,1.);
    if !(0.0..1.0).contains(&opacity) || solid || !b.is_finite() || b<=0. {return (0.,0.)}
    let amount=1.-(1.-b).powi(4);
    let sigma=(2.+28.*b*b)*scale.clamp(0.5,3.0);
    (amount,sigma.max(2.))
}

#[cfg(all(test,feature="rust-glass-ui"))]
mod tests {
    use super::*;
    #[test] fn appearance_blur_works_without_fill_and_bypasses_opaque_or_solid(){
        for sc in [1.,1.25,1.5]{
            let mut last=(0.,0.);
            for n in 0..=100{
                let b=n as f32/100.;
                let now=host_parameters(0.2,b,sc,false);
                assert!(now.0>=last.0 && now.1>=last.1);
                for a in [0.,0.01,0.16,0.2,0.7,0.99]{assert_eq!(now,host_parameters(a,b,sc,false));}
                assert_eq!(host_parameters(1.,b,sc,false),(0.,0.));
                assert_eq!(host_parameters(0.,b,sc,true),(0.,0.));
                assert_eq!(host_parameters(0.7,b,sc,true),(0.,0.));
                last=now;
            }
            assert_eq!(host_parameters(0.7,0.,sc,false),(0.,0.));
            assert_eq!(last,(1.,30.*sc));
        }
    }
}

// A single adaptive neutral tint in the composition stack. Unlike an
// outline it does not depend on glyphs, focus, rows, boundaries or blur.
// Zero fill has no colour layer. The host may still be optically blurred.
#[cfg(feature="rust-glass-ui")]
pub(super) struct Tone {
    pub(super) visual: SpriteVisual,
    dark: windows::UI::Composition::CompositionColorBrush,
    light: windows::UI::Composition::CompositionColorBrush,
    state:f32,
}
#[cfg(feature="rust-glass-ui")]
impl Tone {
    pub(super) fn new(comp:&Compositor,children:&VisualCollection)->Result<Self> {
        let color = |x|windows::UI::Color{A:255,R:x,G:x,B:x};
        let dark=comp.CreateColorBrushWithColor(color(0))?;
        let light=comp.CreateColorBrushWithColor(color(255))?;
        let visual=comp.CreateSpriteVisual()?;
        visual.SetIsVisible(false)?;
        visual.SetOpacity(0.)?;
        children.InsertAtTop(&visual)?;
        Ok(Self{visual,dark,light,state:0.})
    }
    pub(super) fn set(&mut self,alpha:f32,dark:bool)->Result<()> {
        let next=Self::strength(alpha,dark);
        if next!=self.state {
            self.visual.SetBrush(if dark {&self.dark}else{&self.light})?;
            self.visual.SetOpacity(next.abs())?;
            self.visual.SetIsVisible(next!=0.)?;
            self.state=next;
        }
        Ok(())
    }
    fn strength(alpha:f32,dark:bool)->f32{
        let a=alpha.clamp(0.,1.);
        // Transmission of a white/black step is (1-a)*(1-|tone|).
        // Keep it strictly decreasing. A matte that recedes too early makes
        // small moves at 20–35% run back toward transparency.
        if a>=1. {return 0.;}
        let x=(a/0.23).min(1.);
        let range=x*x*(3.-2.*x);
        range * if dark {-0.717}else{0.552}
    }
    #[cfg(feature="rust-glass-study")]
    pub(super) fn read(&self)->Result<f32>{
        let opacity=self.visual.Opacity()?;
        if self.visual.IsVisible()? != (self.state!=0.) || (opacity-self.state.abs()).abs()>1e-4{
            return Err(windows::core::Error::new(E_FAIL,"Tone opacity mismatch"));
        }
        Ok(opacity.copysign(self.state))
    }
}
#[cfg(all(test,feature="rust-glass-ui"))]
#[test]
fn appearance_plain_type_is_single_sample_and_endpoints_have_no_tint() {
    let source=include_str!("../compose_glass.hlsl");
    assert_eq!(source.matches("ink.Load(").count(),1);
    assert!(source.contains("ink.Load(texel)"));
    assert!(!source.contains("glyph.a<"));
    for dark in [false,true] {
        assert_eq!(Tone::strength(0.,dark),0.);
        assert_eq!(Tone::strength(1.,dark),0.);
        for n in 1..100 {assert!(Tone::strength(n as f32/100.,dark).abs()<0.73);}
    }
}

#[cfg(all(test,feature="rust-glass-ui"))]
#[test]
fn appearance_effective_transmission_is_monotone_in_both_themes(){
    for dark in [false,true] {
        let mut old=1.0;
        for i in 0..=100 {
            let a=i as f32/100.;
            let tone=Tone::strength(a,dark);
            let transmitted=(1.-a)*(1.-tone.abs());
            assert!(transmitted<=old+1e-6,"{i}: brightness jumped");
            old=transmitted;
        }
    }
}
