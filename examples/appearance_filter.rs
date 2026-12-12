//! Render only local, synthetic windows. The only input is a generated BGRA
//! texture. There is no HWND, no camera or desktop/window capture, no network.
//! Direct2D uses the same Gaussian, boundary mode and sigma as the live brush.
use std::{path::Path, fs};
use windows::{core::{Interface,Result,Error},Win32::{
    Foundation::{HMODULE,E_FAIL},
    Graphics::{Direct2D::{*,Common::*},Direct3D::D3D_DRIVER_TYPE_HARDWARE,
        Direct3D11::{D3D11CreateDevice,D3D11_SDK_VERSION,D3D11_CREATE_DEVICE_BGRA_SUPPORT,ID3D11Device},
        Dxgi::{IDXGIDevice,Common::DXGI_FORMAT_B8G8R8A8_UNORM}}
}};
fn filter(ctx:&ID2D1DeviceContext, data:&[u8],w:u32,h:u32,sigma:f32)->Result<Vec<u8>> {
    if data.len()!=(w*h*4) as usize || !(2.0..=96.0).contains(&sigma) {return Err(Error::new(E_FAIL,"Invalid input"));}
    let size=D2D_SIZE_U{width:w,height:h};
    let props=|bitmap_options|D2D1_BITMAP_PROPERTIES1{
        pixelFormat:D2D1_PIXEL_FORMAT{format:DXGI_FORMAT_B8G8R8A8_UNORM,alphaMode:D2D1_ALPHA_MODE_PREMULTIPLIED},
        dpiX:96.,dpiY:96.,bitmapOptions:bitmap_options,..Default::default()
    };
    unsafe{
        let b=ctx.CreateBitmap(size,Some(data.as_ptr().cast()),w*4,&props(D2D1_BITMAP_OPTIONS_NONE))?;
        let dst=ctx.CreateBitmap(size,None,0,&props(D2D1_BITMAP_OPTIONS_TARGET))?;
        let cpu=ctx.CreateBitmap(size,None,0,&props(D2D1_BITMAP_OPTIONS_CPU_READ|D2D1_BITMAP_OPTIONS_CANNOT_DRAW))?;
        let gaussian=ctx.CreateEffect(&CLSID_D2D1GaussianBlur)?;
        gaussian.SetInput(0,&b,true);
        gaussian.SetValue(0,D2D1_PROPERTY_TYPE_FLOAT,&sigma.to_le_bytes())?;
        gaussian.SetValue(1,D2D1_PROPERTY_TYPE_ENUM,&1u32.to_le_bytes())?;
        gaussian.SetValue(2,D2D1_PROPERTY_TYPE_ENUM,&1u32.to_le_bytes())?;
        ctx.SetTarget(&dst);
        ctx.BeginDraw();
        let image=gaussian.GetOutput()?;
        ctx.DrawImage(&image,None,None,D2D1_INTERPOLATION_MODE_LINEAR,D2D1_COMPOSITE_MODE_SOURCE_COPY);
        let done=ctx.EndDraw(None,None);
        ctx.SetTarget(None);
        done?;
        cpu.CopyFromBitmap(None,&dst,None)?;
        let m=cpu.Map(D2D1_MAP_OPTIONS_READ)?;
        let mut out=Vec::with_capacity(data.len());
        for y in 0..h as usize{
            let row=m.bits.add(m.pitch as usize*y);
            out.extend_from_slice(std::slice::from_raw_parts(row,(w*4) as usize));
        }
        cpu.Unmap()?;
        Ok(out)
    }
}
fn main()->std::result::Result<(),Box<dyn std::error::Error>>{
    let mut device:Option<ID3D11Device>=None;
    let ctx=unsafe{
        D3D11CreateDevice(None,D3D_DRIVER_TYPE_HARDWARE,HMODULE::default(),D3D11_CREATE_DEVICE_BGRA_SUPPORT,None,D3D11_SDK_VERSION,Some(&raw mut device),None,None)?;
        let dxgi:IDXGIDevice=device.ok_or("no local GPU")?.cast()?;
        D2D1CreateDevice(&dxgi,None)?.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?
    };
    let root=Path::new("target/appearance/board");
    let list=fs::read_to_string(root.join("gaussians.tsv"))?;
    let mut n=0;
    for line in list.lines(){
        let mut parts=line.split('\t');
        let id=parts.next().ok_or("id")?.parse::<u32>()?;
        let dpi=parts.next().ok_or("dpi")?.parse::<u32>()?;
        let sigma=parts.next().ok_or("sigma")?.parse::<f32>()?;
        if id>100 || !matches!(dpi,100|125|150){return Err("invalid size".into());}
        let data=fs::read(root.join(format!("{id:02}.bgra")))?;
        let output=filter(&ctx,&data,1220*dpi/100,700*dpi/100,sigma)?;
        fs::write(root.join(format!("{id:02}-{}.bgra",(sigma*1000.).round() as u32)),output)?;
        n+=1;
    }
    println!("Direct2D CLSID_GaussianBlur: {n} GPU renders from generated textures only");
    Ok(())
}