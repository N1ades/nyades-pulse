#include "provider.hpp"
#include <cstdio>
#include <cstring>

namespace nyades::reference {
namespace {
template<class T> auto lookup(vr::IVRDriverContext& c,const char* name_) noexcept ->T* {
    vr::EVRInitError e=vr::VRInitError_Init_InterfaceNotFound;
    auto* p=c.GetGenericInterface(name_,&e);
    return e==vr::VRInitError_None?static_cast<T*>(p):nullptr;
}
auto valid(vr::TrackedDeviceIndex_t i) noexcept {return i>0 && i<vr::k_unMaxTrackedDeviceCount;}
auto invalid_pose(bool connected) noexcept ->vr::DriverPose_t {
    vr::DriverPose_t p{};
    p.qWorldFromDriverRotation.w=p.qDriverFromHeadRotation.w=p.qRotation.w=1.;
    p.deviceIsConnected=connected;
    p.result=connected?vr::TrackingResult_Running_OutOfRange:vr::TrackingResult_Uninitialized;
    return p;
}
auto pose(const ProbePose& f,Tick now) noexcept ->vr::DriverPose_t {
    auto p=invalid_pose(true);
    p.poseTimeOffset=-static_cast<double>(now-f.captured)*1e-9; // query lower bound, not hardware timestamp
    for(std::size_t i=0;i<3;++i)p.vecPosition[i]=f.writer[i];
    p.qRotation={f.q[3],f.q[0],f.q[1],f.q[2]};
    p.poseIsValid=true; p.result=vr::TrackingResult_Running_OK;
    return p;
}
}
auto Provider::Init(vr::IVRDriverContext* c) noexcept ->vr::EVRInitError {
    const std::lock_guard lock{mutex_};
    if(!c || host_ || !valid_side(side_) || !clock_ || !closed_)return vr::VRInitError_Init_InvalidInterface;
    auto* h=lookup<vr::IVRServerDriverHost>(*c,vr::IVRServerDriverHost_Version);
    auto* p=lookup<vr::IVRProperties>(*c,vr::IVRProperties_Version);
    auto* s=lookup<vr::IVRSettings>(*c,vr::IVRSettings_Version);
    if(!h || !p || !s)return vr::VRInitError_Init_InterfaceNotFound;
    host_=h;properties_=p;settings_=s;
    return vr::VRInitError_None;
}
auto Provider::GetInterfaceVersions() noexcept ->const char* const* {return vr::k_InterfaceVersions;}
auto Provider::ShouldBlockStandbyMode() noexcept ->bool {return false;}
auto Provider::runtime() noexcept ->bool {
    return host_ && !host_->IsExiting() && settings_ && properties_ && !standby_;
}
auto Provider::available() noexcept ->bool {
    if(!runtime())return false;
    auto e=vr::VRSettingsError_UnsetSettingHasNoDefault;
    const auto value=settings_->GetBool(settings_section,"allow_registration",&e);
    return value && e==vr::VRSettingsError_None;
}
auto Provider::unassigned() noexcept ->bool {
#ifdef NYADES_FOREARM_OUTPUT
    // A generic forearm device never claims an elbow role or writes roles.
    return settings_!=nullptr;
#else
    if(!settings_)return false;
    char key[96]{},role[48]{};
    const auto n=std::snprintf(key,sizeof(key),"/devices/%s/%s",name,serial(side_));
    if(n<=0 || static_cast<std::size_t>(n)>=sizeof(key))return false;
    auto e=vr::VRSettingsError_UnsetSettingHasNoDefault;
    settings_->GetString("trackers",key,role,sizeof(role),&e);
    // Geometry-only: the private device cannot serve as a role-assigned
    // elbow. Never touch roles, including the three existing Vive roles.
    return e==vr::VRSettingsError_UnsetSettingHasNoDefault ||
        (e==vr::VRSettingsError_None && std::memchr(role,0,sizeof(role)) &&
         (!role[0] || std::strcmp(role,"TrackerRole_Disabled")==0 || std::strcmp(role,"TrackerRole_None")==0));
#endif
}
auto Provider::world(Tick expected) noexcept ->bool {
    if(!properties_ || !expected)return false;
    vr::CVRPropertyHelpers p{properties_};
    const auto hmd=p.TrackedDeviceToPropertyContainer(vr::k_unTrackedDeviceIndex_Hmd);
    if(!hmd)return false;
    auto err=vr::TrackedProp_UnknownProperty;
    const auto actual=p.GetUint64Property(hmd,vr::Prop_CurrentUniverseId_Uint64,&err);
    return err==vr::TrackedProp_Success && actual==expected;
}
auto Provider::events() noexcept ->bool {
    bool intact=true;
    for(unsigned i=0;i<64;++i){
        vr::VREvent_t event{};
        if(!host_->PollNextEvent(&event,sizeof(event)))return intact;
        switch(event.eventType){
            case vr::VREvent_EnterStandbyMode:standby_=true;intact=false;break;
            case vr::VREvent_LeaveStandbyMode:standby_=false;[[fallthrough]];
            case vr::VREvent_StandingZeroPoseReset:case vr::VREvent_SeatedZeroPoseReset:
            case vr::VREvent_ChaperoneUniverseHasChanged:case vr::VREvent_ChaperoneDataHasChanged:
            case vr::VREvent_TrackersSectionSettingChanged:case vr::VREvent_TrackedDeviceRoleChanged:
                intact=false;break;
            default:break;
        }
    }
    return false;
}
void Provider::invalid(bool connection) noexcept {
    if(!host_ || !valid(index_) || (!glowing_ && connected_ && *connected_==connection))return;
    glowing_=false;connected_=connection;
    const auto p=invalid_pose(connection);
    host_->TrackedDevicePoseUpdated(index_,p,sizeof(p));
}
void Provider::stop(State s,bool connection) noexcept {
    status_=s;id_.reset();gate_.stop();token_=published_=0;feed_.suspend();invalid(connection);
}
auto Provider::final_fence(Tick universe) noexcept ->bool {
    // All possibly blocking callbacks precede the monotonic expiry/version
    // check in the caller. SteamVR cannot give a global atomic snapshot.
    return available() && world(universe) && unassigned() && events() && runtime() && closed_() && registered_ && valid(index_);
}
void Provider::RunFrame() noexcept {
    const std::lock_guard lock{mutex_};
    if(!host_)return;
    if(!events() || !available() || !closed_() || !unassigned()){
        stop(standby_?State::Standby:State::NotAuthorized);return;
    }
    if(!attempted_){
        attempted_=true;adding_=true;
        registered_=host_->TrackedDeviceAdded(serial(side_),vr::TrackedDeviceClass_GenericTracker,this);
        adding_=false;
        if(!registered_)index_=vr::k_unTrackedDeviceIndexInvalid;
    }
    if(!registered_ || !valid(index_))return;
    feed_.listen();
    auto packet=feed_.poll();
    if(packet.arm){
        const auto& a=*packet.arm;
        const auto already=id_.has_value();
        if(already || !packet.token || !feed_.active(a.id,clock_()) || !final_fence(a.id.universe) ||
           feed_.version()!=packet.token || !gate_.arm(a,clock_())){
            stop(State::Rejected); return;
        }
        id_=a.id;token_=packet.token;feed_.accept(a.id,clock_());
    }
    if(!id_) {
        status_=State::Waiting;
        invalid(!ever_valid_);
        return;
    }
    if(packet.token!=token_ || !feed_.active(*id_,clock_()) || !final_fence(id_->universe)){
        stop(State::Rejected);return;
    }
    if(packet.next && !gate_.offer(*packet.next,clock_())){
        stop(State::Rejected);return;
    }
    const auto now=clock_();
    if(feed_.version()!=token_){stop(State::Rejected);return;}
    const auto p=gate_.view(now);
    if(!p){
        if(published_ || !gate_.active(*id_,now))stop(State::Rejected);
        else invalid(!ever_valid_);
        return;
    }
    if(published_!=p->sequence){
        published_=p->sequence;status_=State::TrialProbeOnly;glowing_=ever_valid_=true;connected_=true;
        const auto native=pose(*p,now);
        const auto id=*id_;
        host_->TrackedDevicePoseUpdated(index_,native,sizeof(native));
        // A reentrant host callback may already have torn down this frame.
        // This is a submission witness, not acknowledgement by SteamVR or a game.
        if(id_ && *id_==id && published_==p->sequence && glowing_ && feed_.version()==token_)
            feed_.submitted(Submission{id,*p,now});
    }
}
auto Provider::Activate(vr::TrackedDeviceIndex_t index) noexcept ->vr::EVRInitError {
    const std::lock_guard lock{mutex_};
    if((!adding_ && !registered_) || !properties_ || !valid(index) || valid(index_))return vr::VRInitError_Driver_Failed;
    vr::CVRPropertyHelpers p{properties_};
    const auto c=p.TrackedDeviceToPropertyContainer(index);
    #ifdef NYADES_FOREARM_OUTPUT
    constexpr char model_label[]="Nyades Pulse Forearm - Estimated";
#elif defined(NYADES_FOREARM_BOOTSTRAP)
    constexpr char model_label[]="Nyades Forearm Geometry Auto Check - Temporary";
#else
    constexpr char model_label[]="Nyades Optical Reference - Geometry Probe Only";
#endif
    char id[96]{};
    const auto n=std::snprintf(id,sizeof(id),"%s/%s",name,serial(side_));
    if(!c || n<=0 || static_cast<std::size_t>(n)>=sizeof(id) ||
       p.SetStringProperty(c,vr::Prop_ManufacturerName_String,"Nyades Lab")!=vr::TrackedProp_Success ||
       p.SetStringProperty(c,vr::Prop_TrackingSystemName_String,"nyades")!=vr::TrackedProp_Success ||
       p.SetStringProperty(c,vr::Prop_SerialNumber_String,serial(side_))!=vr::TrackedProp_Success ||
       p.SetStringProperty(c,vr::Prop_ModelNumber_String,model_label)!=vr::TrackedProp_Success ||
       p.SetStringProperty(c,vr::Prop_RegisteredDeviceType_String,id)!=vr::TrackedProp_Success)return vr::VRInitError_Driver_Failed;
    index_=index;return vr::VRInitError_None;
}
void Provider::Deactivate() noexcept {
    const std::lock_guard lock{mutex_};
    stop(State::Rejected);index_=vr::k_unTrackedDeviceIndexInvalid;connected_.reset();
}
void Provider::Cleanup() noexcept {
    const std::lock_guard lock{mutex_};
    Deactivate();host_=nullptr;settings_=nullptr;properties_=nullptr;adding_=registered_=attempted_=standby_=ever_valid_=false;
}
void Provider::EnterStandby() noexcept {const std::lock_guard lock{mutex_};standby_=true;stop(State::Standby);}
void Provider::LeaveStandby() noexcept {const std::lock_guard lock{mutex_};standby_=false;stop(State::Waiting);}
auto Provider::GetComponent(const char*) noexcept ->void* {return nullptr;}
void Provider::DebugRequest(const char*,char* out,std::uint32_t size) noexcept {
    const std::lock_guard lock{mutex_};
    if(!out || !size)return;
    const char* state="NotAuthorized";
    switch(status_){
        case State::Waiting:state="WaitingForExplicitPhysicalProbe";break;
        case State::TrialProbeOnly:
#ifdef NYADES_FOREARM_OUTPUT
         state="EstimatedForearm";break;
#else
         state="PhysicalGeometryProbeOnly";break;
#endif
        case State::Rejected:state="ProbeRevoked";break;
        case State::Standby:state="Standby";break;
        default:break;
    }
    std::snprintf(out,size,"%s; ReadyForGame=false; D3=false",state);
}
auto Provider::GetPose() noexcept ->vr::DriverPose_t {
    const std::lock_guard lock{mutex_};
    if(id_ && glowing_ && feed_.active(*id_,clock_()) && final_fence(id_->universe) && feed_.version()==token_){
        const auto now=clock_();
        if(auto f=gate_.view(now);f && f->sequence==published_)return pose(*f,now);
    }
    return invalid_pose(connected_.value_or(false) && !ever_valid_);
}
}
