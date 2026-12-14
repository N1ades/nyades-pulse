#pragma once
#include "draw.hpp"
#include "inbox.hpp"
#include "wrist.hpp"
namespace ny {
inline u64 millis(){return GetTickCount64();}
template<class System,class Overlay>
class Loop final {
    System& sys;
    Overlay& ov;
    Upload& gpu;
    u64 (*clock)();
    u64 last{},stamp=0;
    u32 index=Invalid;
    const Inbox* inbox=nullptr;
    using Sample=std::optional<MatchedWrist> (*)(void*,WristReader&,System&,const ControllerRaw&,u64(*)(),Optical);
    Sample sampleWrist=nullptr;
    void* actionOwner=nullptr;
    WristReader reader;
    std::optional<MatchedWrist> current;
    bool fromParent=false;
    void selectSource(bool parent){
        if(parent!=fromParent){ui.drop();fromParent=parent;}
    }
    u64 rebindAfter=0;
    vr::VROverlayHandle_t main=0,thumb=0;
    bool visible=false,quit=false,changed=false,standby=false;
    void reset(){index=Invalid;ui.drop();rebindAfter=clock();reader.reset();current.reset();}
    void receive(const vr::VREvent_t& e){
        using namespace vr;
        auto event=e.eventType;
        if(event==VREvent_Quit || event==VREvent_DriverRequestedQuit || event==VREvent_RestartRequested){
            if(!quit && event==VREvent_Quit)sys.AcknowledgeQuit_Exiting();
            quit=true;
        }
        if(event==VREvent_EnterStandbyMode || event==VREvent_LeaveStandbyMode){
            standby=event==VREvent_EnterStandbyMode;changed=true;reset();
        }
        if((event>=800 && event<=808) || event==VREvent_TrackedDeviceRoleChanged ||
           event==VREvent_TrackedDeviceActivated || event==VREvent_TrackedDeviceDeactivated ||
           event==VREvent_WirelessDisconnect || event==VREvent_WirelessReconnect){
            changed=true;reset();
        }
    }
    void systemEvents(){
        for(unsigned n=0;n<128;n++){
            vr::VREvent_t e{};
            if(!sys.PollNextEvent(&e,sizeof(e)))return;
            receive(e);
            if(quit)return;
        }
        changed=true;reset();
    }
    std::optional<Snapshot> read(){
        using namespace vr;
        const u64 start=clock();
        const auto role=ui.side==0?TrackedControllerRole_LeftHand:TrackedControllerRole_RightHand;
        const auto other=ui.side==0?TrackedControllerRole_RightHand:TrackedControllerRole_LeftHand;
        const u32 expected=sys.GetTrackedDeviceIndexForControllerRole(role);
        if(sys.GetTrackedDeviceIndexForControllerRole(other)==expected)return {};
        if(expected==0 || expected>=k_unMaxTrackedDeviceCount)return {};
        std::array<TrackedDevicePose_t,k_unMaxTrackedDeviceCount> rows{};
        sys.GetDeviceToAbsoluteTrackingPose(TrackingUniverseStanding,0,rows.data(),k_unMaxTrackedDeviceCount);
        if(sys.GetTrackedDeviceClass(0)!=TrackedDeviceClass_HMD || !sys.IsTrackedDeviceConnected(0) || !validPose(rows[0]))return {};
        u32 selected=Invalid;
        for(u32 i=1;i<k_unMaxTrackedDeviceCount;i++){
            if(!rows[i].bDeviceIsConnected || sys.GetTrackedDeviceClass(i)!=TrackedDeviceClass_Controller)continue;
            if(sys.GetControllerRoleForTrackedDeviceIndex(i)!=role || !sys.IsTrackedDeviceConnected(i))continue;
            if(selected!=Invalid)return {};
            selected=i;
        }
        if(selected!=expected || !validPose(rows[selected]) || sys.GetTrackedDeviceIndexForControllerRole(role)!=selected ||
            sys.GetTrackedDeviceIndexForControllerRole(other)==selected || sys.GetControllerRoleForTrackedDeviceIndex(selected)!=role)return {};
        systemEvents();
        const u64 now=clock();
        if(changed || quit || now<start || now-start>80)return {};
        if(index!=selected){
            reset();index=selected;
            if(++stamp==0)++stamp;
        }
        Optical p{stamp,ui.side,static_cast<u32>(now-start),column(rows[0],3),column(rows[selected],3),
            column(rows[0],0),column(rows[selected],1),column(rows[0],2)*-1.f};
        Snapshot s{};s.epoch=stamp;s.side=p.side;s.source_ms=start;s.observed=Hmd|Hand;
        s.head=p.head;s.hand=p.hand;s.d3_age_ms=s.waist_age_ms=Invalid;
        if(std::hypot(p.right.x,p.right.z)>.30f)ui.heading=std::atan2(p.right.z,p.right.x);
        else if(std::hypot(p.forward.x,p.forward.z)>.30f)ui.heading=std::atan2(-p.forward.x,-p.forward.z);
        s.views[1]=unavailable(NeedWaist);s.views[2]=unavailable(NeedWatch);
        auto baseline=nyades_baseline(p);
        if(baseline.ok==1){
            auto& e=s.views[0];e.state=Inferred;e.shoulder=baseline.shoulder;e.point=baseline.elbow;
        }
        // Action ownership must be established by the embedding application.
        // The shipping reader has no owner and does not request IVRInput.
        if(ui.mode==0 && sampleWrist){
            current=sampleWrist(actionOwner,reader,sys,{stamp,start,p.side,index,rows[selected]},clock,p);
            systemEvents();
            if(changed || quit || standby)return {};
            if(current){selectSource(false);return s;}
        }
        if(inbox){if(auto richer=inbox->match(s,now,rebindAfter)){selectSource(true);return richer;}}
        selectSource(false);
        return s;
    }
    bool showing(){return ov.IsOverlayVisible(main) && ov.IsActiveDashboardOverlay(main);}
    bool hide(){
        ui.cancel();reset();
        if(!visible)return true;
        visible=false;
        // An inactive overlay must not retain an image of the prior arm pose.
        drawPoster(frame);
        return gpu.push(ov,main,frame);
    }
public:
    Ui ui;
    Frame frame;
    bool failed=false;
    Loop(System& s,Overlay& o,Upload& g,u64(*time)()=millis):sys(s),ov(o),gpu(g),clock(time){}
    Loop(const Loop&)=delete;Loop& operator=(const Loop&)=delete;
    ~Loop(){
        for(auto h:{thumb,main})if(h){
            ov.ClearOverlayTexture(h);
            ov.DestroyOverlay(h);
        }
    }
    bool start(){
        using namespace vr;
        if(main || thumb)return false;
        VROverlayHandle_t a=0,b=0;
        if(ov.CreateDashboardOverlay("dev.nyades.pulse.elbow.preview.02","Nyades • Локоть",&a,&b)!=VROverlayError_None)return false;
        main=a;thumb=(b!=a?b:0);
        const HmdVector2_t scale{{W,H}};
        if(!main || !thumb || ov.SetOverlayWidthInMeters(main,2.4f)!=VROverlayError_None ||
           ov.SetOverlayInputMethod(main,VROverlayInputMethod_Mouse)!=VROverlayError_None ||
           ov.SetOverlayMouseScale(main,&scale)!=VROverlayError_None)return false;
        Frame icon(256,256);drawIcon(icon);drawPoster(frame);
        last=clock();
        return gpu.push(ov,thumb,icon,true) && gpu.push(ov,main,frame);
    }
    void setInbox(const Inbox* src){inbox=src;}
    // An opt-in API for offline injection. Production never calls it.
    // The owner must outlive Loop; the active set cannot be swapped in place.
    template<class Input>void attachOwnedInput(Input& owner){
        if(actionOwner)return;
        reset();actionOwner=&owner;
        sampleWrist=[](void* context,WristReader& r,System& sysRef,const ControllerRaw& raw,
                       u64(*time)(),Optical p){
            return readEndpoint(r,*static_cast<Input*>(context),sysRef,raw,time,p);
        };
    }
    bool active()const{return visible;}
    bool step(){
        using namespace vr;
        if(!main || quit || failed)return false;
        const auto now=clock();
        const auto elapsed=visible && now>=last?u32(std::min<u64>(now-last,125)):0;
        last=now;changed=false;systemEvents();
        if(quit)return false;
        bool activeNow=showing(),dirty=!visible,blocked=false;
        for(auto h:{main,thumb}){
            for(unsigned n=0;n<192;n++){
                VREvent_t e{};
                if(!ov.PollNextOverlayEvent(h,&e,sizeof(e)))break;
                if(e.eventType==VREvent_OverlayClosed){quit=true;return false;}
                receive(e);
                if(quit)return false;
                if(h==main){
                    if(e.eventType==VREvent_OverlayHidden || e.eventType==VREvent_DashboardDeactivated){
                        ui.cancel();reset();blocked=true;dirty=true;
                    }else if(activeNow && !blocked){
                        if(e.eventType==VREvent_MouseMove || e.eventType==VREvent_MouseButtonUp ||
                           e.eventType==VREvent_MouseButtonDown || e.eventType==VREvent_MouseLeave ||
                           e.eventType==VREvent_OverlayShown){
                            ui.event(e);dirty=true;
                        }
                    }
                }
                if(n==191){ui.cancel();blocked=true;}
            }
        }
        if(blocked || !activeNow || !showing()){
            failed=!hide();return !failed;
        }
        visible=true;
        if(ui.demo){
            index=Invalid;
            if(ui.paused && ui.snap && !dirty)return true;
            ui.tick(elapsed);
        }else{
            current.reset();
            auto input=(changed || standby)?std::optional<Snapshot>{}:read();
            if(quit)return false;
            if(!input)reset();
            ui.sample(input,clock(),current);
        }
        draw(frame,ui);
        // Overlay visibility is a runtime call, so do not put it between
        // the final age check and the texture handoff.
        if(!showing()){failed=!hide();return !failed;}
        // Rendering can itself cross a sensor deadline. Redraw if even one
        // source (not just the HMD/controller pair) expired. At most three
        // source masks plus three estimate slots can be withdrawn; never
        // re-accept the older pixels or keep a pose alive by re-stamping it.
        for(int pass=0;!ui.demo && ui.snap;pass++){
            auto fresh=validated(*ui.snap,ui.side,clock());
            if(!fresh || pass>=7){reset();draw(frame,ui);break;}
            if(sameCoverage(*ui.snap,*fresh))break;
            ui.sample(fresh,clock(),ui.wrist);draw(frame,ui);
        }
        failed=!gpu.push(ov,main,frame);
        return !failed;
    }
};
}
