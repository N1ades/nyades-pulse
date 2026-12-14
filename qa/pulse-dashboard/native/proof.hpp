#pragma once
#include "runtime.hpp"
namespace ny {
struct SelfSink {
    vr::EVROverlayError SetOverlayTexture(vr::VROverlayHandle_t,const vr::Texture_t* t){
        return t && t->handle && t->eType==vr::TextureType_DirectX?vr::VROverlayError_None:vr::VROverlayError_InvalidTexture;
    }
};
inline int selfTest(){
    if(GetModuleHandleW(L"openvr_api.dll"))return 49;
    GdiSetup gdip;
    if(!gdip.ok())return 41;
    Frame frame;Upload gpu;SelfSink sink;
    if(!gpu.warp())return 42;
    auto demo=teachingUi();draw(frame,demo);
    if(!demo.snap || !frame.opaque() || frame.overflow || !gpu.push(sink,1,frame) || !gpu.matches(frame))return 46;
    for(u32 side=0;side<2;side++){
        Ui ui;ui.demo=true;ui.clip=true;ui.mode=3;ui.side=side;
        unsigned many=0,fresh=0,stale=0;
        for(u32 i=0;i<65;i++){
            ui.at=i*203/2;ui.tick(0);
            if(!ui.snap){stale++;continue;}
            fresh++;many+=ui.snap->views[2].state==Many;
            if(i==46){
                draw(frame,ui);
                if(!frame.opaque() || frame.overflow || !gpu.push(sink,1,frame) || !gpu.matches(frame))return 43;
            }
        }
        if(fresh!=60 || stale!=5 || many!=6 || ui.snap)return 44;
        Optical p{1,side,0,{0,1.66f,0},{side?.36f:-.36f,1.25f,-.21f},{1,0,0},{0,1,0},{0,0,-1}};
        if(nyades_baseline(p).ok!=1)return 45;
    }
    return GetModuleHandleW(L"openvr_api.dll")?49:0;
}
}