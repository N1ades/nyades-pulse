#include "../../vr-driver/private_reference/pipe.hpp"
#include <atomic>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <utility>
#include <string_view>
using namespace nyades::reference;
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
    bool TrackedDeviceAdded(const char* tracked,vr::ETrackedDeviceClass c,vr::ITrackedDeviceServerDriver* d) override {
        ++attempts; tracked_name=tracked;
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
        CHECK(std::strcmp(s,"driver_nyades_pulse_forearm")==0 && std::strcmp(k,"allow_registration")==0); *e=vr::VRSettingsError_None;
        return permission;
    }
    std::int32_t GetInt32(const char*,const char*,vr::EVRSettingsError*) override { CHECK(false); return 0; }
    float GetFloat(const char*,const char*,vr::EVRSettingsError*) override { CHECK(false); return 0; }
    void GetString(const char* s,const char* k,char* out,std::uint32_t size,vr::EVRSettingsError* e) override {
        const char* value{};
        if (std::strcmp(s,"trackers")==0) {

            char expected[128]{};
            std::snprintf(expected,sizeof(expected),"/devices/nyades_pulse_forearm/%s",hand);
            CHECK(std::strcmp(expected,k)==0); ++read_role; value=role;
        } else {
            CHECK(std::strcmp(s,"driver_nyades_pulse_forearm")==0 && std::strcmp(k,"side")==0);
            value=hand;
        }
        *e=vr::VRSettingsError_None; std::snprintf(out,size,"%s",value);
    }
    void RemoveSection(const char*,vr::EVRSettingsError*) override { ++settings_writes; CHECK(false); }
    void RemoveKeyInSection(const char*,const char*,vr::EVRSettingsError*) override { ++settings_writes; CHECK(false); }
};

namespace {
std::atomic<bool> game_closed{true};
auto closed() noexcept ->bool{return game_closed.load();}
auto self(void*,DWORD pid) noexcept ->bool{return pid==GetCurrentProcessId();}
auto test_qpc() noexcept ->Tick{return nyades::elbow::diag::qpc_now();}
using nyades::elbow::win_channel::Handle;
void pump(Provider& p,unsigned ms_=1) {for(unsigned i=0;i<ms_;++i){p.RunFrame();Sleep(1);}}
auto connect(const std::wstring& name_,Provider& p) -> HANDLE{
    const auto limit=test_qpc()+700*ms;
    while(test_qpc()<limit){
        auto h=CreateFileW(name_.c_str(),GENERIC_READ|GENERIC_WRITE,0,nullptr,OPEN_EXISTING,FILE_FLAG_OVERLAPPED,nullptr);
        if(h!=INVALID_HANDLE_VALUE){
            DWORD mode=PIPE_READMODE_MESSAGE;
            CHECK(SetNamedPipeHandleState(h,&mode,nullptr,nullptr));
            return h;
        }
        pump(p,1);
    }
    return INVALID_HANDLE_VALUE;
}
template<std::size_t N> auto io(HANDLE pipe,std::array<std::uint8_t,N>& b,Provider& p,bool write)->bool{
    Handle e{CreateEventW(nullptr,TRUE,FALSE,nullptr)}; CHECK(e);
    OVERLAPPED o{};o.hEvent=e.value;
    DWORD moved{};
    const auto ready=(write?WriteFile(pipe,b.data(),N,&moved,&o):ReadFile(pipe,b.data(),N,&moved,&o));
    if(ready)return moved==N;
    if(GetLastError()!=ERROR_IO_PENDING)return false;
    const auto end=test_qpc()+350*ms;
    while(test_qpc()<end && WaitForSingleObject(e.value,0)==WAIT_TIMEOUT)pump(p);
    if(WaitForSingleObject(e.value,0)!=WAIT_OBJECT_0){
        CancelIoEx(pipe,&o);GetOverlappedResult(pipe,&o,&moved,TRUE);return false;
    }
    return GetOverlappedResult(pipe,&o,&moved,FALSE) && moved==N;
}
auto nonce_path() ->std::wstring {
    std::array<std::uint8_t,16> x{};
    CHECK(BCryptGenRandom(nullptr,x.data(),sizeof(x),BCRYPT_USE_SYSTEM_PREFERRED_RNG)==0);
    std::wstring s=L"\\\\.\\pipe\\Nyades.Pulse.Forearm.v3.Offline.";
    constexpr wchar_t hex[]=L"0123456789abcdef";
    for(auto byte:x){s+=hex[byte>>4];s+=hex[byte&15];}
    return s;
}
}
struct DirectFeed final:Feed {
    Packet input{};
    std::uint64_t token=100;
    bool available=true,acked=false;
    void listen() noexcept override{}
    void suspend() noexcept override{available=false;++token;}
    auto poll() noexcept ->Packet override {
        Packet b{std::exchange(input.arm,std::nullopt),std::exchange(input.next,std::nullopt),token};
        return b;
    }
    void accept(const Id&,Tick) noexcept override{acked=true;}
    auto active(const Id&,Tick) noexcept->bool override{return available;}
    auto version() const noexcept->std::uint64_t override{return token;}
};
namespace {
void fence_test() {
    for(const auto side:{Hand::Left,Hand::Right})for(unsigned operation=0;operation<7;++operation){
        Host h; h.hand=serial(side);h.permission=true; game_closed=true;
        Digest ref{};ref.fill(42);
        DirectFeed f;
        const Rigid world{{-.1,2.4,.2},{0.,0.,1.,0.}};
        Provider p{f,side,ref,world,test_qpc,closed};
        CHECK(p.Init(&h)==vr::VRInitError_None);
        p.RunFrame(); CHECK(h.attempts==1 && h.valid==0);
        Digest binding{};binding.fill(121);
        const Id id{side,33,h.universe,41,21,ref,binding};
        f.input.arm=Arm{id,test_qpc()};p.RunFrame();CHECK(f.acked && h.valid==0);
        const auto t=test_qpc();f.input.next=Captured{id,2,t,t,t,{.22,1.12,-.28},{0.,0.,.6,.8},{0.,1.60,0.}};
        struct Mutation{Host* h;DirectFeed* f;unsigned operation;};
        Mutation state{&h,&f,operation};
        h.universe_data=&state;
        if(operation)h.during_universe=[](void* data){
            const auto& m=*static_cast<Mutation*>(data);
            switch(m.operation){
                case 1:game_closed=false;break;
                case 2:m.h->role="TrackerRole_Waist";break;
                case 3:m.h->evt=vr::VREvent_StandingZeroPoseReset;break;
                case 4:m.h->exiting=true;break;
                case 5:++m.f->token;break;
                case 6:++m.h->universe;break;
                default:break;
            }
        };
        p.RunFrame();
        CHECK(h.valid==((operation && operation!=2)?0u:1u));
        CHECK(h.last.poseIsValid==(!operation || operation==2));
        h.during_universe=nullptr;h.role="";h.exiting=false;game_closed=true;
        if(operation && operation!=2){p.RunFrame();CHECK(h.valid==0);}
        p.Cleanup();
        CHECK(h.settings_writes==0);
    }
}
}
int main() {
    fence_test();
    wire::Key good,bad;
    CHECK(good.generate() && bad.generate());
    CHECK(good.public_blob()!=bad.public_blob());
    unsigned updates{};
    for(const auto side:{Hand::Left,Hand::Right}) {
        Host h;
        h.hand=serial(side);
        Digest reference{};reference.fill(side==Hand::Left?31:17);
        const auto channel=nonce_path();
        LocalFeed feed{LocalPolicy{channel,*good.public_blob(),side,reference,self,nullptr,closed}};
        const Rigid world{{-.1,2.4,.2},{0.,0.,1.,0.}};
        Provider p{feed,side,reference,world,test_qpc,closed};
        CHECK(p.Init(&h)==vr::VRInitError_None);
        pump(p,3);CHECK(h.attempts==0 && h.valid==0);
        h.permission=true; game_closed=false;pump(p,3);CHECK(h.attempts==0);
        game_closed=true;pump(p,3);CHECK(h.attempts==1 && h.valid==0 && h.settings_writes==0);
        CHECK(std::strcmp(h.tracked_name,serial(side))==0);
        for(unsigned route=0;route<10;++route) {
            Handle pipe{connect(channel,p)};CHECK(pipe);
            wire::Challenge challenge{};CHECK(io(pipe.value,challenge,p,false));
            CHECK(challenge[2]=='H' && challenge[5]==static_cast<std::uint8_t>(side));
            Digest binding{};binding.fill(121);
            Id id{side,test_qpc(),h.universe,41,21,reference,binding};
            if(route==1)id.reference[0]=255;
            auto arm=wire::command(challenge,id,wire::Kind::Arm,1,test_qpc());
            CHECK((route==0?bad:good).sign(arm) && io(pipe.value,arm,p,true));
            wire::Ack ack{};
            const auto v=h.valid;
            if(route<2){
                CHECK(!io(pipe.value,ack,p,false));pump(p,3);CHECK(h.valid==v);continue;
            }
            CHECK(io(pipe.value,ack,p,false));
            CHECK(ack[2]=='K' && wire::num(ack,40)==id.generation && wire::num(ack,48)<=test_qpc() && wire::num(ack,56)==h.universe);
            CHECK(h.valid==v);
            const auto count=route==2?10u:1u;
            for(unsigned j=0;j<count;++j){
                const auto t=test_qpc();
                const auto captured=route==3?t-60*ms:t;
                const auto x=.23+static_cast<double>(j)*.002;
                const Captured f{id,2+j,captured,captured,t,{x,1.12,-.28},{0.,0.,.6,.8},{0.,1.60,0.}};
                auto raw=wire::command(challenge,id,wire::Kind::PhysicalUpperArmProbe,f.sequence,t,f);
                if(route==4)raw[7]=3; // invalid old multiplexed gameplay scope
                if(route==9)raw[216]^=1; // signed origin context roll while same device and lease
                CHECK(good.sign(raw));
                if(route==5)raw[256]^=1; // changed signature
                if(route==6){h.during_universe=[](void*){game_closed=false;};}
                if(route==7){h.permission=false;}
                if(route==8){h.evt=vr::VREvent_StandingZeroPoseReset;}
                const auto written=io(pipe.value,raw,p,true); if(!written)std::fprintf(stderr,"wire write closed route=%u seq=%u\n",route,j); CHECK(written || route>=6);
                if(route==2){
                    const auto deadline=test_qpc()+35*ms;
                    while(h.valid<v+j+1 && test_qpc()<deadline)pump(p);
                    CHECK(h.valid==v+j+1 && h.last.poseIsValid); ++updates;
                    wire::Receipt receipt{};
                    CHECK(io(pipe.value,receipt,p,false));
                    CHECK(receipt[2]=='U' && receipt[3]=='3' && wire::num(receipt,40)==f.sequence && wire::num(receipt,48)==f.start);
                    CHECK(std::equal(id.capture_binding.begin(),id.capture_binding.end(),receipt.begin()+144));
                    const auto applied=wire::num(receipt,56);
                    CHECK(applied>=f.start && applied-f.start<50*ms);
                    CHECK(wire::num(receipt,64)==id.universe && wire::num(receipt,72)==id.origin && wire::num(receipt,136)==id.generation);
                    CHECK(std::abs(wire::read<3>(receipt,80)[0]-(-.1-x))<1e-10);
                    CHECK(std::abs(wire::read<4>(receipt,104)[2]-.8)<1e-10);
                    CHECK(std::abs(h.last.vecPosition[0]-(-.1-x))<1e-10);
                    CHECK(std::abs(h.last.vecPosition[1]-1.28)<1e-10);
                    CHECK(std::abs(h.last.vecPosition[2]+.08)<1e-10);
                    CHECK(std::abs(h.last.qRotation.z-.8)<1e-10 && std::abs(h.last.qRotation.w+.6)<1e-10);
                    CHECK(h.last.poseTimeOffset<=0. && h.last.poseTimeOffset>-.05);
                    char status[128]{};p.DebugRequest("",status,sizeof(status));
                    CHECK(std::string_view{status}=="EstimatedForearm; ReadyForGame=false; D3=false");
                    pump(p,1);
                }else{
                    wire::Receipt rejected{};CHECK(!io(pipe.value,rejected,p,false));
                    pump(p,6);CHECK(h.valid==v);
                }
            }
            if(route==2){
                p.EnterStandby();
                CHECK(!h.last.poseIsValid && !p.GetPose().poseIsValid);
                p.LeaveStandby();
            }
            h.during_universe=nullptr;h.role="";h.permission=true;game_closed=true;
            // force disconnect before the next separately armed trial
            CloseHandle(pipe.value);pipe.value=nullptr;
            pump(p,24);
            CHECK(!h.last.poseIsValid && !p.GetPose().poseIsValid);
        }
        p.Cleanup();CHECK(h.settings_writes==0);
    }
    CHECK(updates==20);
    std::printf("PASS private optical CNG/ACL/mock Valve assertions=%u six_dof=%u settings_writes=0\n",assertions,updates);
}
