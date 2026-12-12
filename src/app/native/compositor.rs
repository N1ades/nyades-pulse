//! Windows.UI.Composition underlay and GPU-backed, premultiplied content.
//! The system, not Pulse, samples the host. There is no capture API here.
use super::{DwmSetWindowAttribute, H};
use crate::canvas::{Canvas, Rect};
use std::cell::OnceCell;
use windows::Win32::Graphics::{
    Direct3D::{D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, Fxc::D3DCompile},
    Direct3D11::*,
};
use windows::core::PCSTR;
use windows::{
    System::DispatcherQueueController,
    UI::Composition::{
        CompositionRoundedRectangleGeometry, Compositor, ContainerVisual,
        Desktop::DesktopWindowTarget, SpriteVisual,
    },
    Win32::{
        Foundation::{E_FAIL, HMODULE, HWND},
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_HARDWARE,
            Direct3D11::{
                D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice,
                ID3D11DeviceContext, ID3D11Texture2D,
            },
            Dxgi::{
                self,
                Common::{
                    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
                },
            },
        },
        System::WinRT::{
            Composition::{ICompositorDesktopInterop, ICompositorInterop},
            CreateDispatcherQueueController, DQTAT_COM_STA, DQTYPE_THREAD_CURRENT,
            DispatcherQueueOptions,
        },
    },
    core::{Error, Interface, Result},
};
mod host_glass;
const USE_HOST_BRUSH: u32 = 17;
struct Dispatcher(DispatcherQueueController);
impl Drop for Dispatcher {
    fn drop(&mut self) {
        let _ = self.0.ShutdownQueueAsync();
    }
}
thread_local! {static QUEUE:OnceCell<Dispatcher>=const{OnceCell::new()};}
fn ensure_dispatcher() -> Result<()> {
    QUEUE.with(|slot| {
        if slot.get().is_none() {
            let options = DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            };
            let controller = unsafe { CreateDispatcherQueueController(options)? };
            let _ = slot.set(Dispatcher(controller));
        }
        Ok(())
    })
}
pub(super) struct Scene {
    target: DesktopWindowTarget,
    layer: ContainerVisual,
    backdrop: SpriteVisual,
    lens: SpriteVisual,
    geometry: CompositionRoundedRectangleGeometry,
    focus: Option<crate::canvas::Rect>,
    content: SpriteVisual,
    swap: Dxgi::IDXGISwapChain1,
    ctx: ID3D11DeviceContext,
    size: (u32, u32),
    composer: Compositor,
    pipeline: Pass,
    #[cfg(feature = "rust-glass-ui")]
    pub(super) glass: crate::rust_layer::Engine,
    pub presents: usize,
    bands: Vec<SpriteVisual>,
    #[cfg(feature = "rust-glass-ui")]
    host_strength: f32,
    #[cfg(feature = "rust-glass-ui")]
    softness: host_glass::Backdrop,
    #[cfg(feature = "rust-glass-ui")]
    tone: host_glass::Tone,
}
fn request(host: H) -> Result<()> {
    let yes = 1u32;
    windows::core::HRESULT(unsafe {
        DwmSetWindowAttribute(host, USE_HOST_BRUSH, (&raw const yes).cast(), 4)
    })
    .ok()
}
impl Scene {
    pub(super) fn new(host: H, w: u32, h: u32) -> Result<Self> {
        request(host)?;
        ensure_dispatcher()?;
        let composer = Compositor::new()?;
        let desktop: ICompositorDesktopInterop = composer.cast()?;
        let raw: ICompositorInterop = composer.cast()?;
        let target = unsafe { desktop.CreateDesktopWindowTarget(HWND(host as *mut _), true)? };
        let layer = composer.CreateContainerVisual()?;
        let backdrop = composer.CreateSpriteVisual()?;
        let content = composer.CreateSpriteVisual()?;
        let host_brush = composer.CreateHostBackdropBrush()?;
        #[cfg(feature="rust-glass-ui")]
        let softness = host_glass::Backdrop::new(&composer, &host_brush)?;
        #[cfg(feature="rust-glass-ui")] backdrop.SetBrush(&softness.brush)?;
        #[cfg(not(feature="rust-glass-ui"))] backdrop.SetBrush(&host_brush)?;
        // A measured fraction of clear transmission remains below the system-
        // sampled blur, even on dark desktops or while another app has focus.
        backdrop.SetOpacity(0.64)?;
        let lens = composer.CreateSpriteVisual()?;
        #[cfg(feature="rust-glass-ui")] lens.SetBrush(&softness.brush)?;
        #[cfg(not(feature="rust-glass-ui"))] lens.SetBrush(&host_brush)?;
        lens.SetOpacity(0.72)?;
        lens.SetIsVisible(false)?;
        backdrop.SetIsVisible(false)?;
        let geometry = composer.CreateRoundedRectangleGeometry()?;
        let clip = composer.CreateGeometricClipWithGeometry(&geometry)?;
        lens.SetClip(&clip)?;
        let mut dev = None;
        let mut ctx = None;
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&raw mut dev),
                None,
                Some(&raw mut ctx),
            )?;
        }
        let dev = dev.ok_or_else(|| Error::from_hresult(E_FAIL))?;
        let ctx = ctx.ok_or_else(|| Error::from_hresult(E_FAIL))?;
        let factory: Dxgi::IDXGIFactory2 =
            unsafe { Dxgi::CreateDXGIFactory2(Dxgi::DXGI_CREATE_FACTORY_FLAGS(0))? };
        let desc = Dxgi::DXGI_SWAP_CHAIN_DESC1 {
            Width: w,
            Height: h,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: Dxgi::DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: Dxgi::DXGI_SCALING_STRETCH,
            SwapEffect: Dxgi::DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
            ..Default::default()
        };
        let swap = unsafe { factory.CreateSwapChainForComposition(&dev, &raw const desc, None)? };
        let front = unsafe { raw.CreateCompositionSurfaceForSwapChain(&swap)? };
        let brush = composer.CreateSurfaceBrushWithSurface(&front)?;
        content.SetBrush(&brush)?;
        let children = layer.Children()?;
        children.InsertAtBottom(&backdrop)?;
        children.InsertAtTop(&lens)?;
        let bands = host_glass::build(&composer, &host_brush, &children).unwrap_or_default();
        // The tint is a single window-wide compositor layer, not a zone
        // per text run. The same transform is used under empty areas.
        #[cfg(feature = "rust-glass-ui")]
        let tone=host_glass::Tone::new(&composer,&children)?;
        children.InsertAtTop(&content)?;
        let pipeline = Pass::new(dev, w, h)?;
        let scene = Self {
            pipeline,
            #[cfg(feature = "rust-glass-ui")]
            glass: Default::default(),
            bands,
            #[cfg(feature = "rust-glass-ui")]
            host_strength: -1.,
            #[cfg(feature="rust-glass-ui")] softness,
            #[cfg(feature="rust-glass-ui")] tone,
            presents: 0,
            target,
            layer,
            backdrop,
            lens,
            geometry,
            focus: None,
            content,
            swap,
            ctx,
            size: (w, h),
            composer,
        };
        scene.layout(w, h)?;
        scene.target.SetRoot(&scene.layer)?;
        Ok(scene)
    }
    #[cfg(feature = "study")]
    pub(super) fn bands(&self) -> usize {
        self.bands.len()
    }
    fn layout(&self, w: u32, h: u32) -> Result<()> {
        let mut size = self.layer.Size()?;
        size.X = w as f32;
        size.Y = h as f32;
        self.layer.SetSize(size)?;
        self.backdrop.SetSize(size)?;
        self.lens.SetSize(size)?;
        #[cfg(feature="rust-glass-ui")] self.tone.visual.SetSize(size)?;
        self.content.SetSize(size)
    }
    pub(super) fn aperture(&mut self, rect: Option<crate::canvas::Rect>) -> Result<()> {
        if self.focus == rect {
            return Ok(());
        }
        if let Some(r) = rect {
            let mut size = self.layer.Size()?;
            size.X = r.w;
            size.Y = r.h;
            self.geometry.SetSize(size)?;
            size.X = r.w * if cfg!(feature="rust-glass-ui"){20. / 260.}else{32. / 220.};
            size.Y = size.X;
            self.geometry.SetCornerRadius(size)?;
            size.X = r.x;
            size.Y = r.y;
            self.geometry.SetOffset(size)?;
        }
        if !self.bands.is_empty()
            && host_glass::layout(&self.composer, &self.bands, self.size, rect).is_err()
        {
            for band in self.bands.drain(..) {
                let _ = band.SetIsVisible(false);
            }
        }
        self.lens.SetIsVisible(rect.is_some())?;
        self.backdrop.SetIsVisible(rect.is_some())?;
        self.focus = rect;
        Ok(())
    }
    #[cfg(feature = "rust-glass-study")]
    pub(super) fn host_status(&self) -> Result<String> {
        let (mut visible,mut opacity) = (0,0.0f32);
        for b in &self.bands {
            visible += usize::from(b.IsVisible()?);
            opacity=opacity.max(b.Opacity()?);
        }
        let bg=self.backdrop.IsVisible()?;
        let lens=self.lens.IsVisible()?;
        let bg_op=self.backdrop.Opacity()?;
        let lens_op=self.lens.Opacity()?;
        if self.host_strength<=0. && (bg||lens||visible>0||bg_op!=0.||lens_op!=0.||opacity!=0.) {
            return Err(Error::new(E_FAIL,"Hidden host still active"));
        }
        let sigma=self.softness.read()?;
        let tone=self.tone.read()?;
        Ok(format!("host={bg}/{bg_op:.6} lens={lens}/{lens_op:.6} bands={visible}/{opacity:.6} sigma={sigma:.5} tone={tone:.6}"))
    }
    pub(super) fn frame(
        &mut self,
        back: &[u32],
        front: &Canvas,
        params: &[f32; 24],
        read: bool,
    ) -> Result<Vec<u32>> {
        let (w, h) = front.size();
        let (w, h) = (w as u32, h as u32);
        if self.size != (w, h) {
            unsafe {
                self.ctx.ClearState();
                self.swap.ResizeBuffers(
                    2,
                    w,
                    h,
                    DXGI_FORMAT_B8G8R8A8_UNORM,
                    Dxgi::DXGI_SWAP_CHAIN_FLAG(0),
                )?;
            }
            self.pipeline.textures = Textures::new(&self.pipeline.dev, w, h)?;
            self.layout(w, h)?;
            self.size = (w, h);
        }
        let sc = params[2];
        // Backdrop blur stays below the ink and works even without a fill.
        // Blur=0 or an opaque surface bypasses the filter. Tone follows fill.
        #[cfg(feature = "rust-glass-ui")]
        let active = {
            self.tone.set(params[4],params[3]>0.5)?;
            let (k,sigma)=host_glass::host_parameters(params[4],params[11],sc,params[18]>=0.5);
            // Empty requests bypass a required non-zero blur by hiding the
            // visual. The cached positive sigma is harmless and never sampled.
            if sigma>0.{self.softness.set(sigma)?;}
            if self.host_strength != k {
                self.backdrop.SetOpacity(k)?;
                self.lens.SetOpacity(0.40*k)?;
                // A faint shoulder only at intermediate strengths. Never
                // punch sharp streaks through a fully blurred text window.
                for band in &self.bands {band.SetOpacity(0.24*k*(1.-k))?;}
                self.host_strength=k;
            }
            k>0.
        };
        #[cfg(not(feature = "rust-glass-ui"))]
        let active=params[4]<1.;
        let rail=if cfg!(feature="rust-glass-ui"){
            Rect::new(-20.*sc,0.,260.*sc,700.*sc)
        }else{
            Rect::new(14.*sc,14.*sc,220.*sc,672.*sc)
        };
        self.aperture(active.then_some(rail))?;
        unsafe {
            let buffer: ID3D11Texture2D = self.swap.GetBuffer(0)?;
            #[cfg(feature = "rust-glass-ui")]
            let back = self
                .glass
                .draw(back, front, params)
                .map_err(|why| Error::new(E_FAIL, why))?;
            #[cfg(not(feature = "rust-glass-ui"))]
            let back =
                std::slice::from_raw_parts(back.as_ptr().cast::<u8>(), std::mem::size_of_val(back));
            let result = self
                .pipeline
                .paint(&self.ctx, &buffer, w, h, back, front, params, read)?;
            self.swap.Present(0, Dxgi::DXGI_PRESENT(0)).ok()?;
            self.presents += 1;
            Ok(result)
        }
    }
}
impl Drop for Scene {
    fn drop(&mut self) {
        let _ = self.target.Close();
        let _ = self.composer.Close();
    }
}
fn compile(entry: &'static [u8], target: &'static [u8]) -> Result<Vec<u8>> {
    #[cfg(not(feature = "rust-glass-ui"))]
    let source = include_bytes!("material.hlsl");
    #[cfg(feature = "rust-glass-ui")]
    let source = include_bytes!("compose_glass.hlsl");
    let (mut code, mut error) = (None, None);
    unsafe {
        let hr = D3DCompile(
            source.as_ptr().cast(),
            source.len(),
            PCSTR::null(),
            None,
            None,
            PCSTR(entry.as_ptr()),
            PCSTR(target.as_ptr()),
            1 << 15,
            0,
            &raw mut code,
            Some(&raw mut error),
        );
        if let Some(e) = error
            && hr.is_err()
        {
            let bytes =
                std::slice::from_raw_parts(e.GetBufferPointer().cast::<u8>(), e.GetBufferSize());
            return Err(Error::new(
                E_FAIL,
                String::from_utf8_lossy(bytes).into_owned(),
            ));
        }
        hr?;
        let blob = code.ok_or_else(|| Error::from_hresult(E_FAIL))?;
        Ok(
            std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize())
                .to_vec(),
        )
    }
}
struct Textures {
    back: ID3D11Texture2D,
    ink: ID3D11Texture2D,
    #[cfg(feature = "rust-glass-ui")]
    fills: ID3D11Texture2D,
    views: [Option<ID3D11ShaderResourceView>; 3],
}
fn texture(dev: &ID3D11Device, w: u32, h: u32, staging: bool) -> Result<ID3D11Texture2D> {
    let d = D3D11_TEXTURE2D_DESC {
        Width: w,
        Height: h,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: if staging {
            D3D11_USAGE_STAGING
        } else {
            D3D11_USAGE_DEFAULT
        },
        BindFlags: if staging {
            0
        } else {
            D3D11_BIND_SHADER_RESOURCE.0 as u32
        },
        CPUAccessFlags: if staging {
            D3D11_CPU_ACCESS_READ.0 as u32
        } else {
            0
        },
        ..Default::default()
    };
    let mut t = None;
    unsafe {
        dev.CreateTexture2D(&d, None, Some(&raw mut t))?;
    }
    t.ok_or_else(|| Error::from_hresult(E_FAIL))
}
impl Textures {
    fn new(dev: &ID3D11Device, w: u32, h: u32) -> Result<Self> {
        let back = texture(dev, w, h, false)?;
        let ink = texture(dev, w, h, false)?;
        #[cfg(feature = "rust-glass-ui")]
        let fills = texture(dev,w,h,false)?;
        let mut views = [None, None, None];
        unsafe {
            dev.CreateShaderResourceView(&back, None, Some(&raw mut views[0]))?;
            dev.CreateShaderResourceView(&ink, None, Some(&raw mut views[1]))?;
            #[cfg(feature = "rust-glass-ui")]
            dev.CreateShaderResourceView(&fills,None,Some(&raw mut views[2]))?;
        }
        Ok(Self { back, ink, views,
            #[cfg(feature = "rust-glass-ui")]
            fills
        })
    }
}
struct Pass {
    dev: ID3D11Device,
    v: ID3D11VertexShader,
    p: ID3D11PixelShader,
    uniforms: [Option<ID3D11Buffer>; 1],
    sampler: [Option<ID3D11SamplerState>; 1],
    textures: Textures,
}
impl Pass {
    fn new(dev: ID3D11Device, w: u32, h: u32) -> Result<Self> {
        let (mut v, mut p, mut b, mut s) = (None, None, None, None);
        unsafe {
            dev.CreateVertexShader(&compile(b"vert\0", b"vs_5_0\0")?, None, Some(&raw mut v))?;
            dev.CreatePixelShader(&compile(b"frag\0", b"ps_5_0\0")?, None, Some(&raw mut p))?;
            let buffer = D3D11_BUFFER_DESC {
                ByteWidth: 96,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                ..Default::default()
            };
            dev.CreateBuffer(&buffer, None, Some(&raw mut b))?;
            let sampler = D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                MaxAnisotropy: 1,
                ComparisonFunc: D3D11_COMPARISON_NEVER,
                MaxLOD: 0.,
                ..Default::default()
            };
            dev.CreateSamplerState(&sampler, Some(&raw mut s))?;
        }
        let missing = || Error::from_hresult(E_FAIL);
        let textures = Textures::new(&dev, w, h)?;
        Ok(Self {
            dev,
            textures,
            v: v.ok_or_else(missing)?,
            p: p.ok_or_else(missing)?,
            uniforms: [b],
            sampler: [s],
        })
    }
    fn paint(
        &self,
        ctx: &ID3D11DeviceContext,
        buffer: &ID3D11Texture2D,
        w: u32,
        h: u32,
        back: &[u8],
        ink: &Canvas,
        u: &[f32; 24],
        read: bool,
    ) -> Result<Vec<u32>> {
        assert_eq!(back.len(), w as usize * h as usize * 4);
        assert_eq!(ink.size(), (w as usize, h as usize));
        let mut rt = None;
        unsafe {
            self.dev
                .CreateRenderTargetView(buffer, None, Some(&raw mut rt))?;
            let t = &self.textures;
            ctx.UpdateSubresource(&t.back, 0, None, back.as_ptr().cast(), w * 4, 0);
            ctx.UpdateSubresource(&t.ink, 0, None, ink.pixels().as_ptr().cast(), w * 4, 0);
            #[cfg(feature = "rust-glass-ui")]
            {
                if ink.surfaces.len()!=w as usize*h as usize {return Err(Error::new(E_FAIL,"Fill plane size"));}
                ctx.UpdateSubresource(&t.fills, 0, None, ink.surfaces.as_ptr().cast(), w * 4, 0);
            }
            let constant = self.uniforms[0]
                .as_ref()
                .ok_or_else(|| Error::from_hresult(E_FAIL))?;
            ctx.UpdateSubresource(constant, 0, None, u.as_ptr().cast(), 0, 0);
            ctx.OMSetRenderTargets(Some(&[rt]), None);
            ctx.RSSetViewports(Some(&[D3D11_VIEWPORT {
                Width: w as f32,
                Height: h as f32,
                MaxDepth: 1.,
                ..Default::default()
            }]));
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.VSSetShader(&self.v, None);
            ctx.PSSetShader(&self.p, None);
            ctx.PSSetSamplers(0, Some(&self.sampler));
            ctx.PSSetConstantBuffers(0, Some(&self.uniforms));
            ctx.PSSetShaderResources(0, Some(&t.views));
            ctx.Draw(3, 0);
            ctx.PSSetShaderResources(0, Some(&[None, None, None]));
            ctx.OMSetRenderTargets(None, None);
        }
        if !read {
            return Ok(Vec::new());
        }
        // Only our pre-compositor texture, with its own alpha. Never capture
        // a monitor, another window or a desktop backdrop.
        let stage = texture(&self.dev, w, h, true)?;
        let mut pixels = vec![0u32; (w * h) as usize];
        unsafe {
            ctx.CopyResource(&stage, buffer);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            ctx.Map(&stage, 0, D3D11_MAP_READ, 0, Some(&raw mut mapped))?;
            for y in 0..h as usize {
                let row = mapped
                    .pData
                    .cast::<u8>()
                    .add(y * mapped.RowPitch as usize)
                    .cast::<u32>();
                std::ptr::copy_nonoverlapping(
                    row,
                    pixels.as_mut_ptr().add(y * w as usize),
                    w as usize,
                );
            }
            ctx.Unmap(&stage, 0);
        }
        Ok(pixels)
    }
}
