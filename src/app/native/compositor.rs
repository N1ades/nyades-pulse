//! Windows.UI.Composition underlay and GPU-backed, premultiplied content.
//! The system, not Pulse, samples the host. There is no capture API here.
use super::{Dib, DwmSetWindowAttribute, H};
use std::cell::OnceCell;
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
        backdrop.SetBrush(&host_brush)?;
        // A measured fraction of clear transmission remains below the system-
        // sampled blur, even on dark desktops or while another app has focus.
        backdrop.SetOpacity(0.68)?;
        let lens = composer.CreateSpriteVisual()?;
        lens.SetBrush(&host_brush)?;
        lens.SetOpacity(0.82)?;
        lens.SetIsVisible(false)?;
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
        children.InsertAtTop(&content)?;
        let scene = Self {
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
    fn layout(&self, w: u32, h: u32) -> Result<()> {
        let mut size = self.layer.Size()?;
        size.X = w as f32;
        size.Y = h as f32;
        self.layer.SetSize(size)?;
        self.backdrop.SetSize(size)?;
        self.lens.SetSize(size)?;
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
            size.X = r.h * 0.5;
            size.Y = size.X;
            self.geometry.SetCornerRadius(size)?;
            size.X = r.x;
            size.Y = r.y;
            self.geometry.SetOffset(size)?;
        }
        self.lens.SetIsVisible(rect.is_some())?;
        self.backdrop.SetIsVisible(rect.is_some())?;
        self.focus = rect;
        Ok(())
    }
    pub(super) fn submit(&mut self, frame: &Dib) -> Result<()> {
        let (w, h) = (frame.w as u32, frame.h as u32);
        if self.size != (w, h) {
            unsafe {
                self.swap.ResizeBuffers(
                    2,
                    w,
                    h,
                    DXGI_FORMAT_B8G8R8A8_UNORM,
                    Dxgi::DXGI_SWAP_CHAIN_FLAG(0),
                )?;
            }
            self.layout(w, h)?;
            self.size = (w, h);
        }
        unsafe {
            let buffer: ID3D11Texture2D = self.swap.GetBuffer(0)?;
            self.ctx
                .UpdateSubresource(&buffer, 0, None, frame.bits.cast(), w * 4, 0);
            self.swap.Present(0, Dxgi::DXGI_PRESENT(0)).ok()
        }
    }
}
impl Drop for Scene {
    fn drop(&mut self) {
        let _ = self.target.Close();
        let _ = self.composer.Close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::WorkArea;
    #[test]
    #[ignore = "explicit hidden WinRT host composition probe"]
    fn native_host_accepts_first_frame_and_dpi_resize() -> std::result::Result<(), String> {
        let mut surface = super::super::Surface::new(700, 500, &WorkArea::default(), true)?;
        let scene = surface.scene.as_mut().ok_or("GPU unavailable")?;
        for (w, h) in [(700, 500), (1470, 1050), (980, 700)] {
            let mut frame = Dib::new(w, h)?;
            frame.pixels().fill(0x40201234);
            let scale = w as f32 / 980.;
            let capsule =
                crate::canvas::Rect::new(266. * scale, 20. * scale, 112. * scale, 40. * scale);
            scene
                .aperture(Some(capsule))
                .map_err(|e| format!("Material: {e:?}"))?;
            let pos = scene
                .geometry
                .Offset()
                .map_err(|e| format!("Offset: {e:?}"))?;
            assert_eq!(pos.X, capsule.x);
            assert_eq!(pos.Y, capsule.y);
            scene
                .submit(&frame)
                .map_err(|e| format!("Submit {w} {h}: {e:?}"))?;
            println!("Host and swapchain: {w}x{h}");
        }
        Ok(())
    }
}
