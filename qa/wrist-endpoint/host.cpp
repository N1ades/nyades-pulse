// Full host event loop, fake SteamVR and input tables; D3D11 software only.
#include "mocks.hpp"
#include "host.hpp"
namespace ny {
extern "C" FrameBytes nyades_replay(u32, u32){return {};}
extern "C" Result nyades_baseline(Optical p){return {1,{0,1.3f,0},p.hand+Vec{0,0,.2f}};}
extern "C" Result nyades_skeletal_preview(SkeletalPreview v){return {1,{0,1.3f,0},v.position+Vec{0,0,.1f}};}
}
namespace {
u64 tick=100;
u64 timeMs(){return tick;}
struct TestSystem:FakeSystem{
    u32 event{},onRead{};
    void AcknowledgeQuit_Exiting(){}
    bool PollNextEvent(VREvent_t* e,u32){
        if(!event)return false;
        e->eventType=event;event=0;return true;
    }
    ETrackedDeviceClass GetTrackedDeviceClass(u32 i)const{
        return i==0?TrackedDeviceClass_HMD:FakeSystem::GetTrackedDeviceClass(i);
    }
    bool IsTrackedDeviceConnected(u32 i)const{return i==0 || FakeSystem::IsTrackedDeviceConnected(i);}
    void GetDeviceToAbsoluteTrackingPose(ETrackingUniverseOrigin space,float prediction,TrackedDevicePose_t* out,u32 count){
        assert(space==TrackingUniverseStanding && prediction==0.f && count==64);
        out[0]=pose(0,{0,1.62f,0});
        out[3]=pose(0,{side?.45f:-.45f,1.31f,-.2f});
        event=onRead;onRead=0;
    }
};
struct TestOverlay {
    u32 calls=0,holdAt=0,pushes=0;
    EVROverlayError CreateDashboardOverlay(const char*,const char*,VROverlayHandle_t* a,VROverlayHandle_t* b){*a=1;*b=2;return VROverlayError_None;}
    EVROverlayError SetOverlayTexture(VROverlayHandle_t,const Texture_t* t){assert(t->handle);++pushes;return VROverlayError_None;}
    EVROverlayError SetOverlayWidthInMeters(VROverlayHandle_t,float){return VROverlayError_None;}
    EVROverlayError SetOverlayInputMethod(VROverlayHandle_t,VROverlayInputMethod){return VROverlayError_None;}
    EVROverlayError SetOverlayMouseScale(VROverlayHandle_t,const HmdVector2_t*){return VROverlayError_None;}
    void ClearOverlayTexture(VROverlayHandle_t){}
    void DestroyOverlay(VROverlayHandle_t){}
    bool IsOverlayVisible(VROverlayHandle_t){if(++calls==holdAt)tick+=210;return true;}
    bool IsActiveDashboardOverlay(VROverlayHandle_t){return true;}
    bool PollNextOverlayEvent(VROverlayHandle_t,VREvent_t*,u32){return false;}
};
}
int main(){
    GdiSetup gdip;Upload gpu;assert(gdip.ok() && gpu.warp());
    int failures=0;
    for(u32 side=0;side<2;side++){
        TestSystem sys;sys.side=side;TestOverlay ov;
        Loop loop(sys,ov,gpu,timeMs);
        loop.ui.side=side;assert(loop.start());
        auto sample=[&](bool wanted,const char* why){
            tick+=10;ov.calls=0;assert(loop.step());assert(gpu.matches(loop.frame));
            if(bool(loop.ui.snap)!=wanted){++failures;std::printf("FAIL: %s\n",why);}
        };
        sample(true,"normal");
        sys.fault=Flaw::DuplicateRole;sample(false,"both roles point to same index");
        sys.fault=Flaw::None;sample(true,"restore normal");
        sys.onRead=VREvent_EnterStandbyMode;sample(false,"standby");
        sample(false,"still sleeping");
        sys.event=VREvent_LeaveStandbyMode;sample(false,"leave fence");
        sample(true,"wake");
        ov.holdAt=3;sample(false,"late visibility check");
        ov.holdAt=0;sample(true,"recover delayed overlay");
        assert(ov.pushes>=10);
        FakeInput input;input.side=side;
        input.world=pose(0,{side?.45f:-.45f,1.31f,-.2f});
        loop.attachOwnedInput(input);
        sample(true,"with wrist");
        assert(loop.ui.wrist && loop.ui.snap && distance(loop.ui.snap->hand,column(input.world,3))<1.e-6f);
        assert(distance(loop.ui.wrist->wrist.position,loop.ui.snap->hand)>.049f);
        assert(loop.frame.save(side?L"12-wrist-full.png":L"13-wrist-partial.png"));
        loop.ui.mode=2;sample(true,"watch view never consumes wrist");
        assert(!loop.ui.wrist && loop.ui.recovery()==RecoverBase);
        loop.ui.mode=0;input.fault=Flaw::Estimated;sample(true,"raw fallback");
        assert(!loop.ui.wrist);
        input.fault=Flaw::None;sample(true,"back to wrist");
        assert(loop.ui.wrist);
        sys.onRead=VREvent_EnterStandbyMode;sample(false,"withdraw wrist in standby");
        assert(!loop.ui.wrist);
    }
    assert(!GetModuleHandleW(L"openvr_api.dll"));
    if(!failures)std::puts("PASS: host event loop, role alias, standby, delayed visibility, D3D11 WARP readback");
    return failures;
}
