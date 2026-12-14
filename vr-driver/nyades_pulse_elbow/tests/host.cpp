#include "../provider.hpp"
#if defined(ELBOW_DLL_TEST)
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <bit>
#endif
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <cmath>
#include <utility>
#include <string_view>
using namespace nyades::elbow;
static unsigned assertions{};
#define CHECK(x) do { ++assertions; if(!(x)) {std::fprintf(stderr,"FAIL line %d: %s\n",__LINE__,#x); std::exit(2);} } while(false)

struct Host final : vr::IVRDriverContext,vr::IVRServerDriverHost,vr::IVRProperties,vr::IVRSettings {
    bool permission=false, reject=false, exiting=false, immediate=true, interfaces=true, universe_readable=true;
    Tick universe=17;
    void (*during_universe)(void*){};
    void* universe_data{};
    const char* hand="left"; const char* role="";
    const char* tracked_name{};
    unsigned attempts{}, writes{}, valid{}, invalid{}, read_role{}, settings_writes{}, discovery{};
    vr::EVREventType evt=vr::VREvent_None;
    vr::DriverPose_t last{};
    vr::ITrackedDeviceServerDriver* tracker{};
    void* GetGenericInterface(const char* x, vr::EVRInitError* e) override {
        *e=vr::VRInitError_None;
        if (interfaces) {
            if (std::strcmp(x,vr::IVRServerDriverHost_Version)==0) return static_cast<vr::IVRServerDriverHost*>(this);
            if (std::strcmp(x,vr::IVRSettings_Version)==0) return static_cast<vr::IVRSettings*>(this);
            if (std::strcmp(x,vr::IVRProperties_Version)==0) return static_cast<vr::IVRProperties*>(this);
        }
        *e=vr::VRInitError_Init_InterfaceNotFound; return nullptr;
    }
    vr::DriverHandle_t GetDriverHandle() override { return 455; }
    bool TrackedDeviceAdded(const char* name,vr::ETrackedDeviceClass c,vr::ITrackedDeviceServerDriver* d) override {
        ++attempts; tracked_name=name;
        CHECK(attempts==1 && c==vr::TrackedDeviceClass_GenericTracker && d);
        if (reject) return false;
        tracker=d;
        if(immediate) CHECK(d->Activate(8)==vr::VRInitError_None);
        return true;
    }
    void TrackedDevicePoseUpdated(std::uint32_t index,const vr::DriverPose_t& p,std::uint32_t sz) override {
        CHECK(index==8 && sz==sizeof(vr::DriverPose_t));
        CHECK(p.qWorldFromDriverRotation.w==1. && p.qDriverFromHeadRotation.w==1.);
        if (p.poseIsValid) { CHECK(p.deviceIsConnected && p.result==vr::TrackingResult_Running_OK); ++valid; }
        else { CHECK(p.result!=vr::TrackingResult_Running_OK); ++invalid; if(p.deviceIsConnected) ++discovery; }
        last=p;
    }
    bool IsExiting() override { return exiting; }
    void VsyncEvent(double) override { CHECK(false); }
    void VendorSpecificEvent(std::uint32_t,vr::EVREventType,const vr::VREvent_Data_t&,double) override { CHECK(false); }
    bool PollNextEvent(vr::VREvent_t* e,std::uint32_t sz) override {
        CHECK(sz==sizeof(*e));
        if(evt==vr::VREvent_None) return false;
        e->eventType=std::exchange(evt,vr::VREvent_None); return true;
    }
    void GetRawTrackedDevicePoses(float,vr::TrackedDevicePose_t*,std::uint32_t) override { CHECK(false); }
    void RequestRestart(const char*,const char*,const char*,const char*) override { CHECK(false); }
    std::uint32_t GetFrameTimings(vr::Compositor_FrameTiming*,std::uint32_t) override { CHECK(false); return 0; }
    void SetDisplayEyeToHead(std::uint32_t,const vr::HmdMatrix34_t&,const vr::HmdMatrix34_t&) override { CHECK(false); }
    void SetDisplayProjectionRaw(std::uint32_t,const vr::HmdRect2_t&,const vr::HmdRect2_t&) override { CHECK(false); }
    void SetRecommendedRenderTargetSize(std::uint32_t,std::uint32_t,std::uint32_t) override { CHECK(false); }
    vr::ETrackedPropertyError ReadPropertyBatch(vr::PropertyContainerHandle_t c,vr::PropertyRead_t* p,std::uint32_t n) override {
        if(during_universe)during_universe(universe_data);
        if(c!=100 || !universe_readable)return vr::TrackedProp_UnknownProperty;
        CHECK(n==1 && p && p->prop==vr::Prop_CurrentUniverseId_Uint64 && p->unBufferSize>=sizeof(universe));
        p->unTag=vr::k_unUint64PropertyTag; p->unRequiredBufferSize=sizeof(universe); p->eError=vr::TrackedProp_Success;
        std::memcpy(p->pvBuffer,&universe,sizeof(universe));return vr::TrackedProp_Success;
    }
    vr::ETrackedPropertyError WritePropertyBatch(vr::PropertyContainerHandle_t c,vr::PropertyWrite_t* p,std::uint32_t n) override {
        CHECK(c==8+100 && p && n>0); writes+=n;
        for(std::uint32_t i=0;i<n;++i) {
            CHECK(p[i].prop!=vr::Prop_ControllerRoleHint_Int32 && p[i].prop!=vr::Prop_CurrentUniverseId_Uint64);
            p[i].eError=vr::TrackedProp_Success;
        }
        return vr::TrackedProp_Success;
    }
    const char* GetPropErrorNameFromEnum(vr::ETrackedPropertyError) override { return "fixture"; }
    vr::PropertyContainerHandle_t TrackedDeviceToPropertyContainer(vr::TrackedDeviceIndex_t i) override { CHECK(i==8 || i==vr::k_unTrackedDeviceIndex_Hmd); return 100+i; }
    const char* GetSettingsErrorNameFromEnum(vr::EVRSettingsError) override {return "fixture";}
    void SetBool(const char*,const char*,bool,vr::EVRSettingsError*) override { ++settings_writes; CHECK(false); }
    void SetInt32(const char*,const char*,std::int32_t,vr::EVRSettingsError*) override { ++settings_writes; CHECK(false); }
    void SetFloat(const char*,const char*,float,vr::EVRSettingsError*) override { ++settings_writes; CHECK(false); }
    void SetString(const char*,const char*,const char*,vr::EVRSettingsError*) override { ++settings_writes; CHECK(false); }
    bool GetBool(const char* s,const char* k,vr::EVRSettingsError* e) override {
        CHECK(std::strcmp(s,"driver_nyades_pulse_elbow")==0 && std::strcmp(k,"allow_registration")==0); *e=vr::VRSettingsError_None;
        return permission;
    }
    std::int32_t GetInt32(const char*,const char*,vr::EVRSettingsError*) override { CHECK(false); return 0; }
    float GetFloat(const char*,const char*,vr::EVRSettingsError*) override { CHECK(false); return 0; }
    void GetString(const char* s,const char* k,char* out,std::uint32_t size,vr::EVRSettingsError* e) override {
        const char* value{};
        if (std::strcmp(s,"trackers")==0) {
            CHECK(tracked_name);
            char expected[128]{};
            std::snprintf(expected,sizeof(expected),"/devices/nyades_pulse_elbow/%s",tracked_name);
            CHECK(std::strcmp(expected,k)==0); ++read_role; value=role;
        } else {
            CHECK(std::strcmp(s,"driver_nyades_pulse_elbow")==0 && std::strcmp(k,"side")==0);
            value=hand;
        }
        *e=vr::VRSettingsError_None; std::snprintf(out,size,"%s",value);
    }
    void RemoveSection(const char*,vr::EVRSettingsError*) override { ++settings_writes; CHECK(false); }
    void RemoveKeyInSection(const char*,const char*,vr::EVRSettingsError*) override { ++settings_writes; CHECK(false); }
};
struct ClockF final : Clock {
    Tick t=1000*ms;
    auto now() noexcept -> Tick override { return t; }
};
struct FeedF final : Feed {
    Packet packet{};
    Status state=Status::Disabled;
    unsigned polls{}, retires{}, starts{}, accepted{};
    bool strict_space{};
    Tick armed_time{},authority{};
    unsigned activity{};
    void (*during_active)(void*){};
    auto active(const Lease&,Tick) noexcept -> bool override {
        if(++activity==2 && during_active)during_active(data);
        return true;
    }
    auto authority_epoch() const noexcept -> Tick override {return authority;}
    auto requires_universe() const noexcept -> bool override {return strict_space;}
    void arm_accepted(const Lease& l,Tick t) noexcept override {CHECK(l==packet.evidence.lease); ++accepted; armed_time=t;}
    void (*during)(void*){};
    void* data{};
    auto poll() noexcept -> Packet override {
        ++polls;
        if(during) during(data);
        Packet p=packet; p.authority_epoch=authority;
        packet.explicit_start=false;
        packet.stop=false;
        packet.next.reset();
        if(p.explicit_start) ++starts;
        return p;
    }
    void retire() noexcept override { ++retires; }
    void status(Status s) noexcept override { state=s; }
};
struct Fixture {
    Host h; ClockF time; FeedF f; Provider p{f,time,{80*ms,80*ms,120*ms,115*ms,4*ms}};
    void init() { CHECK(p.Init(&h)==vr::VRInitError_None); CHECK(h.attempts==0); }
    void expose(Hand side=Hand::Left) {
        init(); h.permission=true; h.hand=(side==Hand::Left?"left":"right"); p.RunFrame();
        CHECK(h.attempts==1 && h.tracker);
        CHECK(std::strcmp(h.tracked_name,side==Hand::Left?"NYADES-PULSE-ELBOW-L":"NYADES-PULSE-ELBOW-R")==0);
        CHECK(!h.last.poseIsValid && h.discovery==1 && h.writes>=4);
    }
    void qualified(Hand side=Hand::Left,Tick world=0) {
        f.strict_space=world!=0;
        expose(side); h.role=(side==Hand::Left?"TrackerRole_LeftElbow":"TrackerRole_RightElbow");
        f.packet.evidence={{side,1,1,2,3,4,5,6,world},Claim::VerifiedHardware,true,true,true,true,true};
        p.RunFrame();
        CHECK(f.state==Status::AwaitingStart && h.valid==0 && f.retires==0);
    }
    void start() { f.packet.explicit_start=true;p.RunFrame(); CHECK(f.state==Status::AwaitingFreshPose && h.valid==0); }
    void offer(Tick sequence=1,Tick latency=0) {
        time.t+=10*ms; const auto t=time.t; const auto& id=f.packet.evidence.lease;
        f.packet.next=Frame{id,sequence,t-latency,t-latency,t-latency-4*ms,t-latency-2*ms,t-latency-ms,t,Reference::UpperArmTracker,{-.3,1.35,-.4},{0,0,.6,.8},{0.,1.65,0.},{-.42,1.16,-.51}};
        p.RunFrame();
    }
    void live(Hand side=Hand::Left) {
        qualified(side); start(); offer();
        CHECK(h.valid==1 && f.state==Status::CalibrateInGame && h.tracker->GetPose().poseIsValid && h.settings_writes==0);
        CHECK(std::abs(h.last.vecPosition[1]-1.35)<1.e-9 && std::abs(h.last.qRotation.w-.8)<1.e-9);
        CHECK(h.last.poseTimeOffset==0.);
    }
    void gone() {
        CHECK(!h.last.poseIsValid && !h.last.deviceIsConnected && !p.GetPose().poseIsValid);
        CHECK(f.retires==1 && h.valid==1 && h.settings_writes==0);
    }
};
#if defined(ELBOW_DLL_TEST)
int wmain(int argc,wchar_t** argv){
    CHECK(argc==2);
    const auto dll=LoadLibraryExW(argv[1],nullptr,LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR|LOAD_LIBRARY_SEARCH_SYSTEM32);
    CHECK(dll);
    using Factory=void*(*)(const char*,int*) noexcept;
    const auto sym=GetProcAddress(dll,"HmdDriverFactory");
    CHECK(sym);
    const auto factory=std::bit_cast<Factory>(sym);
    int err=-1;
    CHECK(!factory(nullptr,&err) && err==vr::VRInitError_Init_InterfaceNotFound);
    CHECK(!factory("IServerTrackedDeviceProvider_003",&err) && err==vr::VRInitError_Init_InterfaceNotFound);
    auto* p=static_cast<vr::IServerTrackedDeviceProvider*>(factory(vr::IServerTrackedDeviceProvider_Version,&err));
    CHECK(p && err==vr::VRInitError_None && !p->ShouldBlockStandbyMode() && p->GetInterfaceVersions());
    Host fake;
    CHECK(p->Init(&fake)==vr::VRInitError_None);
    p->RunFrame();CHECK(fake.attempts==0 && fake.valid==0 && fake.writes==0);
    fake.permission=true;
    p->RunFrame();CHECK(fake.attempts==1 && fake.valid==0 && fake.discovery==1 && fake.writes==5);
    fake.role="TrackerRole_LeftElbow";
    for(unsigned i=0;i<32;++i) { p->RunFrame(); CHECK(!fake.tracker->GetPose().poseIsValid); }
    char help[128]{};fake.tracker->DebugRequest(nullptr,help,sizeof(help));
    CHECK(std::strcmp(help,"Waiting for a verified Pulse connection")==0);
    CHECK(fake.valid==0 && fake.settings_writes==0 && fake.attempts==1);
    std::array<char,32768> trace_response{};
    fake.tracker->DebugRequest(trace_request,trace_response.data(),static_cast<std::uint32_t>(trace_response.size()));
    const auto stored=std::string_view(trace_response.data());
#if defined(EXPECT_STABLE_HEALTH)
    CHECK(stored.find("\"schema\":\"nyades-elbow-health/v1\"")!=stored.npos && stored.find("\"enabled\":true")!=stored.npos);
    CHECK(stored.find("\"event\":\"factory\"")!=stored.npos && stored.find("\"elapsed_ms\"")!=stored.npos);
    CHECK(stored.find("\"seq\"")==stored.npos && stored.find("created_qpc_ns")==stored.npos && stored.find("\"age_ms\"")==stored.npos);
#elif defined(EXPECT_QA_TRACE)
    CHECK(stored.find("\"enabled\":true")!=stored.npos && stored.find("\"startup\":")!=stored.npos);
    CHECK(stored.find("\"event\":\"factory\"")!=stored.npos && stored.find("\"reason\":\"wrong_interface\"")!=stored.npos);
    CHECK(stored.find("\"event\":\"driver_init\"")!=stored.npos && stored.find("\"event\":\"register\"")!=stored.npos);
#else
    CHECK(stored.find("\"enabled\":false")!=stored.npos && stored.find("\"event\"")==stored.npos);
#endif
    fake.tracker->Deactivate();p->Cleanup();CHECK(FreeLibrary(dll));
    std::printf("PASS actual DLL factory and inactive producer: %u assertions, Valve fake host only\n",assertions);
}
#else
int main(){
    static_assert(sizeof(vr::DriverPose_t)==280);
    { Fixture x; x.h.permission=true; x.h.interfaces=false; CHECK(x.p.Init(&x.h)!=vr::VRInitError_None); x.p.RunFrame(); CHECK(x.h.attempts==0); }
    { Fixture x; x.init(); for(int i=0;i<5;++i)x.p.RunFrame(); CHECK(x.h.attempts==0 && x.f.polls==0); }
    { Fixture x; x.expose(); for(int i=0;i<5;++i)x.p.RunFrame(); CHECK(x.f.state==Status::WaitingForRole && x.f.polls==0 && x.h.valid==0); }
    { Fixture x; x.expose(); x.h.role="TrackerRole_RightElbow"; x.f.packet.explicit_start=true; x.p.RunFrame(); CHECK(!x.h.valid && x.f.polls==0); }
    { Fixture x; x.live(); x.f.packet.stop=true; x.p.RunFrame(); x.gone(); x.offer(2); CHECK(!x.p.GetPose().poseIsValid); }
    { Fixture x; x.live(Hand::Right); x.h.permission=false; x.p.RunFrame(); x.gone(); }
    { Fixture x; x.live(); x.f.packet.evidence.claim=Claim::Ambiguous; x.p.RunFrame(); x.gone(); }
    { Fixture x; x.live(); x.f.packet.evidence.exclusive_role=false; x.p.RunFrame(); x.gone(); }
    { Fixture x; x.live(); ++x.f.packet.evidence.lease.watch_session; x.p.RunFrame(); x.gone(); }
    { Fixture x; x.live(); x.time.t+=80*ms; CHECK(!x.h.tracker->GetPose().poseIsValid); x.p.RunFrame(); x.gone(); }
    { Fixture x; x.live(); x.p.EnterStandby(); x.gone(); const auto n=x.h.invalid; x.p.RunFrame(); CHECK(x.h.invalid==n); }
    { Fixture x; x.live(); x.h.evt=vr::VREvent_StandingZeroPoseReset; x.p.RunFrame(); x.gone(); }
    { Fixture x; x.live(); x.h.tracker->Deactivate(); const auto n=x.h.invalid; x.p.RunFrame(); x.p.Cleanup(); CHECK(x.h.invalid==n && x.h.valid==1); }
    { Fixture x; x.live(); x.f.during=[](void* data){static_cast<Host*>(data)->role="TrackerRole_RightElbow";}; x.f.data=&x.h; x.offer(2); x.gone(); }
    { Fixture x; x.live(); x.h.exiting=true; x.p.RunFrame(); x.gone(); }
    { Fixture x; x.init(); x.h.permission=true; x.h.reject=true; x.p.RunFrame(); x.p.RunFrame(); CHECK(x.h.attempts==1 && x.h.valid==0 && x.f.polls==0); }
    { Fixture x; x.init(); x.h.permission=true; x.h.immediate=false; x.p.RunFrame(); CHECK(x.h.attempts==1 && x.h.invalid==0);
      CHECK(x.h.tracker->Activate(0)!=vr::VRInitError_None); CHECK(x.h.tracker->Activate(8)==vr::VRInitError_None);
      CHECK(x.h.tracker->Activate(8)!=vr::VRInitError_None); x.p.RunFrame(); CHECK(x.h.discovery==1 && x.h.valid==0); }
    { Fixture x; x.live(); x.h.tracker->Deactivate(); x.p.Cleanup(); Host new_host;
      CHECK(x.p.Init(&new_host)==vr::VRInitError_None); x.p.RunFrame(); CHECK(new_host.attempts==0 && new_host.valid==0); x.p.Cleanup(); }
    for(const auto side:{Hand::Left,Hand::Right}) {
        { Fixture x; x.qualified(side,17); x.start();
          CHECK(x.f.accepted==1 && x.f.armed_time==x.time.t && !x.h.last.poseIsValid);
          x.offer(2,3*ms); CHECK(x.h.valid==1 && x.h.last.poseIsValid);
          CHECK(std::abs(x.h.last.poseTimeOffset+.003)<1.e-9 && x.h.last.vecVelocity[0]==0. && x.h.last.vecAngularVelocity[1]==0.);
          x.h.universe=18; CHECK(!x.h.tracker->GetPose().poseIsValid); x.p.RunFrame(); x.gone(); }
        { Fixture x; x.qualified(side,17); x.h.universe=18; x.f.packet.explicit_start=true; x.p.RunFrame();
          CHECK(x.f.accepted==0 && !x.h.last.poseIsValid); x.h.universe=17; x.offer(2); CHECK(!x.p.GetPose().poseIsValid); }
        { Fixture x; x.qualified(side,17); x.h.universe_readable=false; x.f.packet.explicit_start=true; x.p.RunFrame();
          CHECK(x.f.accepted==0 && !x.h.last.poseIsValid); }
        { Fixture x; x.qualified(side,17); x.start(); x.offer(2,3*ms);
          x.f.during=[](void* data){static_cast<Host*>(data)->universe=18;}; x.f.data=&x.h; x.offer(3); x.gone(); }
        { Fixture x; x.qualified(side,17); x.f.packet.evidence.lease.universe=0;
          x.f.packet.explicit_start=true; x.p.RunFrame(); CHECK(x.f.accepted==0 && !x.h.last.poseIsValid); }
    }
    for(const auto side:{Hand::Left,Hand::Right}) {
        for(int mode=0;mode<7;++mode) {
            Fixture x;x.qualified(side,17);x.start();x.f.activity=0;
            struct Race{Fixture& x;int mode;};
            Race race{x,mode};
            x.f.data=&race;
            x.f.during_active=[](void* data){
                auto& r=*static_cast<Race*>(data);
                auto& y=r.x;
                switch(r.mode){
                    case 0:y.h.role="TrackerRole_Waist";break;
                    case 1:y.h.universe=18;break;
                    case 2:y.h.evt=vr::VREvent_StandingZeroPoseReset;break;
                    case 3:y.h.exiting=true;break;
                    case 4:y.h.permission=false;break;
                    case 5:++y.f.authority;break;
                    case 6:
                        y.h.universe_data=&y.f;
                        y.h.during_universe=[](void* feed){++static_cast<FeedF*>(feed)->authority;};
                        break;
                    default:CHECK(false);
                }
            };
            x.offer(2,3*ms);
            CHECK(x.f.activity==2 && x.h.valid==0 && !x.h.last.poseIsValid && !x.p.GetPose().poseIsValid);
        }
    }
    std::printf("PASS OpenVR Provider004, own GenericTracker and final authority/world fence: %u assertions, no real runtime\n",assertions);
}

#endif
