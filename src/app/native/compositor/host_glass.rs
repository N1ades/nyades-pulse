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
        _: &PCWSTR,
        _: *mut u32,
        _: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING,
    ) -> Result<()> {
        Err(E_INVALIDARG.into())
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
        let sc = r.w / 220.;
        let mut size = bands
            .first()
            .ok_or_else(|| windows::core::Error::from_hresult(E_FAIL))?
            .Size()?;
        size.X = w as f32;
        size.Y = h as f32;
        for (band, (x0, y0, x1, y1)) in bands.iter().zip([
            (15., 46., 28., 654.),
            (220., 46., 233., 654.),
            (46., 15., 202., 28.),
            (46., 672., 202., 685.),
        ]) {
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
