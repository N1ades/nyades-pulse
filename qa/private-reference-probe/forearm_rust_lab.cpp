#include "../../vr-driver/private_reference/forearm_mux.hpp"
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <utility>
#include <memory>
using namespace nyades::reference;
#define CHECK(x) do {if(!(x)){std::fprintf(stderr,"FAIL lab %d %s\n",__LINE__,#x);std::exit(2);} } while(false)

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
auto clock_now() noexcept->Tick{return nyades::elbow::diag::qpc_now();}
auto closed() noexcept->bool{return true;}
auto self(void*,DWORD pid) noexcept->bool{return pid==GetCurrentProcessId();}
wire::Key key,bootstrap_key;
std::wstring boot_name;
Host host;
std::unique_ptr<ForearmMux> feed;
std::unique_ptr<Provider> provider;
}
extern "C" __declspec(dllexport) int start_lab(const wchar_t* name_) noexcept{
    if(!name_ || !key.generate())return 0;
    const auto pub=key.public_blob();if(!pub || !bootstrap_key.generate())return 0;
    const auto bpub=bootstrap_key.public_blob();if(!bpub || *bpub==*pub)return 0;
    boot_name=name_;
    const auto located=boot_name.find(L"Forearm.v3");
    if(located==std::wstring::npos)return 0;
    boot_name.replace(located,10,L"ForearmBootstrap.v3");
    Digest reference{};reference.fill(15);
    host.hand="NYADES-PULSE-FOREARM-L";host.permission=true;host.universe=9;
    const Rigid map{{0.,0.,0.},{0.,0.,0.,1.}};
    feed=std::make_unique<ForearmMux>(
        LocalPolicy{boot_name,*bpub,Hand::Left,reference,self,nullptr,closed,wire::Scope::ForearmBootstrap},
        LocalPolicy{name_,*pub,Hand::Left,reference,self,nullptr,closed,wire::Scope::Forearm},closed);
    provider=std::make_unique<Provider>(*feed,Hand::Left,reference,map,clock_now,closed);
    return provider->Init(&host)==vr::VRInitError_None?1:0;
}
extern "C" __declspec(dllexport) int sign_lab(const std::uint8_t* src,std::uint8_t* out) noexcept{
    wire::Bytes raw{};if(!src || !out)return 0;
    std::copy_n(src,wire::body,raw.begin());
    if(!key.sign(raw))return 0;
    std::copy_n(raw.begin()+wire::body,wire::signature,out);return 1;
}
namespace {
using nyades::elbow::win_channel::Handle;
void step() {provider->RunFrame();std::this_thread::yield();}
template<std::size_t N> auto io(HANDLE pipe,std::array<std::uint8_t,N>& b,bool write)->bool{
    Handle event{CreateEventW(nullptr,TRUE,FALSE,nullptr)};
    if(!event)return false;
    OVERLAPPED o{};o.hEvent=event.value;DWORD moved{};
    if(write?WriteFile(pipe,b.data(),N,&moved,&o):ReadFile(pipe,b.data(),N,&moved,&o))return moved==N;
    if(GetLastError()!=ERROR_IO_PENDING)return false;
    const auto stop=clock_now()+180*ms;
    while(clock_now()<stop && WaitForSingleObject(event.value,0)==WAIT_TIMEOUT)step();
    if(WaitForSingleObject(event.value,0)!=WAIT_OBJECT_0){
        CancelIoEx(pipe,&o);GetOverlappedResult(pipe,&o,&moved,TRUE); return false;
    }
    return GetOverlappedResult(pipe,&o,&moved,FALSE) && moved==N;
}
}
extern "C" __declspec(dllexport) int bootstrap_lab(double* result) noexcept {
    if(!result || !provider || host.valid || host.attempts!=0)return 0;
    HANDLE h=INVALID_HANDLE_VALUE;
    const auto deadline=clock_now()+500*ms;
    while(clock_now()<deadline && h==INVALID_HANDLE_VALUE){
        step();
        h=CreateFileW(boot_name.c_str(),GENERIC_READ|GENERIC_WRITE,0,nullptr,OPEN_EXISTING,FILE_FLAG_OVERLAPPED,nullptr);
    }
    Handle channel{h};if(!channel)return 0;
    DWORD mode=PIPE_READMODE_MESSAGE;
    if(!SetNamedPipeHandleState(h,&mode,nullptr,nullptr))return 0;
    wire::Challenge challenge{};
    if(!io(h,challenge,false) || challenge[1]!='Y' || challenge[6]!=1)return 0;
    Digest reference{},binding{};reference.fill(15);binding.fill(16);
    const Id id{Hand::Left,clock_now(),host.universe,1,1,reference,binding};
    auto arm=wire::command(challenge,id,wire::Kind::Arm,1,clock_now());
    wire::Ack ack{};
    if(!bootstrap_key.sign(arm) || !io(h,arm,true) || !io(h,ack,false))return 0;
    for(unsigned i=0;i<25;++i){
        const auto now=clock_now();
        const auto x=0.2+static_cast<double>(i)*0.01;
        const Captured f{id,2+i,now,now,now,{x,1.21,-.28},{0.,0.,0.,1.},{0.,1.6,0.}};
        auto pose=wire::command(challenge,id,wire::Kind::PhysicalUpperArmProbe,f.sequence,now,f);
        wire::Receipt receipt{};
        if(!bootstrap_key.sign(pose) || !io(h,pose,true) || !io(h,receipt,false) ||
           receipt[1]!='Y' || wire::num(receipt,40)!=f.sequence || wire::num(receipt,48)!=f.start ||
           !host.last.poseIsValid || host.valid!=i+1 || host.attempts!=1)return 0;
        if(i%8==0)std::copy_n(host.last.vecPosition,3,result+(i/8)*3);
        Sleep(2);
    }
    auto stop=wire::command(challenge,id,wire::Kind::Stop,27,clock_now());
    if(!bootstrap_key.sign(stop) || !io(h,stop,true))return 0;
    CloseHandle(channel.value);channel.value=nullptr;
    const auto until=clock_now()+100*ms;
    while(host.last.poseIsValid && clock_now()<until)step();
    return !host.last.poseIsValid && host.attempts==1 ? 1:0;
}
extern "C" __declspec(dllexport) int attest_lab(const std::uint8_t* b,std::size_t n,std::uint8_t* s) noexcept{
    return b && s && n==944 && bootstrap_key.attest(std::span<const std::uint8_t>{b,n},std::span<std::uint8_t,64>{s,64})?1:0;
}
extern "C" __declspec(dllexport) int check_lab(const std::uint8_t* b,std::size_t n,const std::uint8_t* s) noexcept{
    const auto pinned=bootstrap_key.public_blob();wire::Key public_only;
    return pinned && public_only.import(*pinned) && b && s && n==944 &&
      public_only.check_attestation(std::span<const std::uint8_t>{b,n},std::span<const std::uint8_t,64>{s,64})?1:0;
}
extern "C" __declspec(dllexport) unsigned step_lab() noexcept {
    provider->RunFrame();return host.valid;
}
extern "C" __declspec(dllexport) int last_lab(double* p) noexcept {
    if(!p)return -1;
    std::copy_n(host.last.vecPosition,3,p);
    return host.last.poseIsValid?1:0;
}
extern "C" __declspec(dllexport) void close_lab() noexcept {if(provider)provider->Cleanup();provider.reset();feed.reset();}
