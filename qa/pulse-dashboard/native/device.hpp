#pragma once
#include <windows.h>
#include <objidl.h>
#include <gdiplus.h>
#include <wrl/client.h>
#include <d3d11.h>
#include <dxgi.h>
#include <cstring>
#include "contract.hpp"
namespace ny {
struct GdiSetup {
    ULONG_PTR token{};
    GdiSetup(){
        Gdiplus::GdiplusStartupInput input;
        if(Gdiplus::GdiplusStartup(&token,&input,nullptr)!=Gdiplus::Ok)token=0;
    }
    bool ok()const{return token!=0;}
    ~GdiSetup(){if(token)Gdiplus::GdiplusShutdown(token);}
    GdiSetup(const GdiSetup&)=delete;
    GdiSetup& operator=(const GdiSetup&)=delete;
};
struct Frame {
    u32 width,height;
    bool overflow=false;
    std::vector<u32> pixels;
    explicit Frame(u32 w=u32(W),u32 h=u32(H)):width(w),height(h),pixels(size_t(w)*h,0xff0a1018){}
    Gdiplus::Bitmap image(){
        return Gdiplus::Bitmap(int(width),int(height),int(width)*4,PixelFormat32bppPARGB,reinterpret_cast<BYTE*>(pixels.data()));
    }
    bool opaque()const{return std::all_of(pixels.begin(),pixels.end(),[](u32 p){return (p>>24)==255;});}
    bool save(const wchar_t* path){
        const CLSID png={0x557cf406,0x1a04,0x11d3,{0x9a,0x73,0x00,0x00,0xf8,0x1e,0xf3,0x2e}};
        auto bm=image();
        return bm.Save(path,&png,nullptr)==Gdiplus::Ok;
    }
};
class Upload {
    template<class T>using Com=Microsoft::WRL::ComPtr<T>;
    Com<ID3D11Device> device_;
    Com<ID3D11DeviceContext> context_;
    Com<ID3D11Texture2D> main_,thumb_;
    bool make(Com<ID3D11Texture2D>& dst,u32 w,u32 h){
        D3D11_TEXTURE2D_DESC desc{};
        desc.Width=w;desc.Height=h;desc.MipLevels=1;desc.ArraySize=1;
        desc.Format=DXGI_FORMAT_B8G8R8A8_UNORM;desc.SampleDesc.Count=1;
        desc.Usage=D3D11_USAGE_DEFAULT;
        desc.BindFlags=D3D11_BIND_RENDER_TARGET|D3D11_BIND_SHADER_RESOURCE;
        return SUCCEEDED(device_->CreateTexture2D(&desc,nullptr,&dst));
    }
    bool create(IDXGIAdapter* adapter,D3D_DRIVER_TYPE type){
        if(FAILED(D3D11CreateDevice(adapter,type,nullptr,D3D11_CREATE_DEVICE_BGRA_SUPPORT,nullptr,0,
              D3D11_SDK_VERSION,&device_,nullptr,&context_)))return false;
        return make(main_,u32(W),u32(H)) && make(thumb_,256,256);
    }
public:
    bool warp(){return create(nullptr,D3D_DRIVER_TYPE_WARP);}
    bool forRuntime(vr::IVRSystem& sys){
        int32_t i=-1;sys.GetDXGIOutputInfo(&i);
        Com<IDXGIFactory1> factory;Com<IDXGIAdapter1> adapter;
        if(i<0 || FAILED(CreateDXGIFactory1(IID_PPV_ARGS(&factory))) ||
            FAILED(factory->EnumAdapters1(static_cast<u32>(i),&adapter)))return false;
        return create(adapter.Get(),D3D_DRIVER_TYPE_UNKNOWN);
    }
    template<class Overlay>bool push(Overlay& overlay,vr::VROverlayHandle_t handle,const Frame& f,bool icon=false){
        auto* tx=icon?thumb_.Get():main_.Get();
        if(!tx || f.width!=(icon?256u:u32(W)) || f.height!=(icon?256u:u32(H)))return false;
        context_->UpdateSubresource(tx,0,nullptr,f.pixels.data(),f.width*4,0);
        context_->Flush();
        if(FAILED(device_->GetDeviceRemovedReason()))return false;
        vr::Texture_t image{tx,vr::TextureType_DirectX,vr::ColorSpace_Gamma};
        return overlay.SetOverlayTexture(handle,&image)==vr::VROverlayError_None;
    }
    bool matches(const Frame& f){
        D3D11_TEXTURE2D_DESC desc{};main_->GetDesc(&desc);
        if(desc.Width!=f.width||desc.Height!=f.height)return false;
        desc.Usage=D3D11_USAGE_STAGING;desc.BindFlags=0;desc.CPUAccessFlags=D3D11_CPU_ACCESS_READ;
        Com<ID3D11Texture2D> readback;
        if(FAILED(device_->CreateTexture2D(&desc,nullptr,&readback)))return false;
        context_->CopyResource(readback.Get(),main_.Get());
        D3D11_MAPPED_SUBRESOURCE mapped{};
        if(FAILED(context_->Map(readback.Get(),0,D3D11_MAP_READ,0,&mapped)))return false;
        bool same=true;
        for(u32 y=0;y<f.height;y++)if(std::memcmp(static_cast<BYTE*>(mapped.pData)+size_t(y)*mapped.RowPitch,
            f.pixels.data()+size_t(y)*f.width,size_t(f.width)*4)!=0){same=false;break;}
        context_->Unmap(readback.Get(),0);
        return same;
    }
};
}
