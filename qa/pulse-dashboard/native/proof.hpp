#pragma once
#include "runtime.hpp"
#include "example.hpp"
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
    Frame example(ExampleWidth,ExampleHeight);
    for(u32 side=0;side<2;side++)for(u32 view=0;view<3;view++)
        if(!drawExample(example,side,view,0) || !drawExample(example,side,view,15) ||
           !drawExample(example,side,view,45) || drawExample(example,side,view,60))return 47;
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
        // A fixed wrist / rotating origin regression across the real C ABI.
        const float sign=side?1.f:-1.f;
        p.head={0,1.62f,0};p.hand={sign*.66f,1.39f,.07f};
        const auto first=nyades_baseline(p);
        const auto t=millis();
        SkeletalPreview w{p,t,t,1,17,3,3,side,1,{sign*.71f,1.39f,.07f}};
        const auto a=nyades_skeletal_preview(w);
        w.optical.hand.x=sign*.76f;
        const auto second=nyades_baseline(w.optical);
        const auto b=nyades_skeletal_preview(w);
        if(first.ok!=1 || second.ok!=1 || a.ok!=1 || b.ok!=1 ||
           std::abs(distance(first.elbow,second.elbow)-.09249f)>.00002f ||
           distance(a.elbow,b.elbow)>1.e-6f)return 51;
        auto invalid=w;invalid.index=4;if(nyades_skeletal_preview(invalid).ok)return 52;
        invalid=w;invalid.origin=0;if(nyades_skeletal_preview(invalid).ok)return 52;
        invalid=w;invalid.level=0;if(nyades_skeletal_preview(invalid).ok)return 52;
        invalid=w;invalid.side=1-side;if(nyades_skeletal_preview(invalid).ok)return 52;
        invalid=w;invalid.epoch++;if(nyades_skeletal_preview(invalid).ok)return 52;
        invalid=w;invalid.observed_ms-=81;if(nyades_skeletal_preview(invalid).ok)return 52;
        invalid=w;invalid.observed_ms=invalid.accepted_ms=t-1000;
        if(nyades_skeletal_preview(invalid).ok)return 52;
    }
    return GetModuleHandleW(L"openvr_api.dll")?49:0;
}
}
