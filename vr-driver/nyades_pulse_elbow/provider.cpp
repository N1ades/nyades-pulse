#include "provider.hpp"
#include <cmath>
#include <cstdio>
#include <cstring>

namespace nyades::elbow {
namespace {
#if defined(NYADES_FOREARM_DISCOVERY)
constexpr char own_section[]="driver_nyades_pulse_forearm";
constexpr char own_driver[]="nyades_pulse_forearm";
constexpr char own_model[]="Nyades Pulse Forearm (discovery only)";
constexpr auto serial(Hand h) noexcept ->const char* {
    return h==Hand::Left?"NYADES-PULSE-FOREARM-L":"NYADES-PULSE-FOREARM-R";
}
#else
constexpr char own_driver[]="nyades_pulse_elbow";
constexpr char own_section[]="driver_nyades_pulse_elbow";
constexpr auto serial(Hand h) noexcept -> const char* {
    return h==Hand::Left ? "NYADES-PULSE-ELBOW-L" : "NYADES-PULSE-ELBOW-R";
}
constexpr auto role(Hand h) noexcept -> const char* {
    return h==Hand::Left ? "TrackerRole_LeftElbow" : "TrackerRole_RightElbow";
}
#endif
constexpr auto valid(vr::TrackedDeviceIndex_t i) noexcept -> bool { return i>0 && i<vr::k_unMaxTrackedDeviceCount; }
auto invalid_pose(bool connected) noexcept -> vr::DriverPose_t {
    vr::DriverPose_t p{};
    p.qWorldFromDriverRotation.w=p.qDriverFromHeadRotation.w=p.qRotation.w=1.;
    p.result=connected ? vr::TrackingResult_Running_OutOfRange : vr::TrackingResult_Uninitialized;
    p.deviceIsConnected=connected;
    return p;
}
auto pose(const Frame& f,Tick now) noexcept -> vr::DriverPose_t {
    auto p=invalid_pose(true);
    p.poseTimeOffset=-static_cast<double>(now-f.fused)*1e-9;
    for(std::size_t i=0;i<3;++i) p.vecPosition[i]=f.raw_position_m[i];
    const auto& q=f.raw_rotation_xyzw;
    const auto norm=std::sqrt(q[0]*q[0]+q[1]*q[1]+q[2]*q[2]+q[3]*q[3]);
    p.qRotation={q[3]/norm,q[0]/norm,q[1]/norm,q[2]/norm};
    p.result=vr::TrackingResult_Running_OK;
    p.poseIsValid=true;
    return p;
}
template<class T> auto interface(vr::IVRDriverContext& c,const char* version) noexcept -> T* {
    vr::EVRInitError error=vr::VRInitError_Init_InterfaceNotFound;
    void* v=c.GetGenericInterface(version,&error);
    return error==vr::VRInitError_None ? static_cast<T*>(v) : nullptr;
}
template<std::size_t N> auto setting(vr::IVRSettings& settings,const char* section,const char* key,
                                      char (&value)[N]) noexcept -> bool {
    auto err=vr::VRSettingsError_UnsetSettingHasNoDefault;
    settings.GetString(section,key,value,static_cast<std::uint32_t>(N),&err);
    return err==vr::VRSettingsError_None && std::memchr(value,0,N)!=nullptr;
}
auto reason(Failure x) noexcept -> Reason {
    switch(x){
        case Failure::None: return Reason::None;
        case Failure::NoClock: return Reason::NoClock;
        case Failure::Lease: return Reason::Lease;
        case Failure::Time: return Reason::Time;
        case Failure::Orientation: return Reason::Orientation;
        case Failure::Envelope: return Reason::Envelope;
        case Failure::Jump: return Reason::Jump;
        case Failure::Sequence: return Reason::Sequence;
        case Failure::Reference: return Reason::Reference;
    }
    return Reason::None;
}
auto reason(Status x) noexcept -> Reason {
    switch(x){
        case Status::Disabled: return Reason::Disabled;
        case Status::WaitingForRole: return Reason::WaitingRole;
        case Status::WaitingForSource: return Reason::WaitingSource;
        case Status::NeedsQualifiedPose: return Reason::Unqualified;
        case Status::AwaitingStart: return Reason::AwaitingStart;
        case Status::AwaitingFreshPose: return Reason::WaitingPose;
        case Status::CalibrateInGame: return Reason::Valid;
        case Status::Lost: return Reason::Lost;
        case Status::Standby: return Reason::Paused;
        case Status::HostRejected: return Reason::HostRejected;
        case Status::AmbiguousInput: return Reason::Ambiguous;
        case Status::DiagnosticOnly: return Reason::DiagnosticOnly;
        case Status::DiagnosticStale: return Reason::Stale;
    }
    return Reason::None;
}
auto name(Status x) noexcept -> const char* {
    switch(x){
        case Status::Disabled: return "Virtual tracker disabled";
        case Status::WaitingForRole: return "Assign the Nyades tracker an elbow role in SteamVR";
        case Status::WaitingForSource: return "Waiting for a verified Pulse connection";
        case Status::NeedsQualifiedPose: return "No verified upper-arm pose";
        case Status::AwaitingStart: return "Start elbow tracking in Pulse";
        case Status::AwaitingFreshPose: return "Waiting for fresh watch and VR data";
        case Status::CalibrateInGame: return "Tracker has a valid pose; calibrate in VRChat";
        case Status::Lost: return "Elbow tracking paused; no pose is sent";
        case Status::Standby: return "SteamVR in standby; no pose is sent";
        case Status::HostRejected: return "SteamVR rejected the Nyades tracker";
        case Status::AmbiguousInput: return "The wrist data allows more than one upper-arm position";
        case Status::DiagnosticOnly: return "Pulse connected in diagnostics mode; no pose is sent";
        case Status::DiagnosticStale: return "Pulse observation expired; no pose is sent";
    }
    return "No valid pose";
}
}
auto Provider::Init(vr::IVRDriverContext* context) noexcept -> vr::EVRInitError {
    const std::lock_guard lock{state_};
    const auto fail=[this](vr::EVRInitError code) noexcept {
        note(Event::DriverInit,Reason::InitFailed);
        if(lifecycle_) (void)lifecycle_->startup_failure();
        return code;
    };
    if(host_ || side_) return fail(vr::VRInitError_Init_InvalidInterface);
    if(attempted_ && trace_) trace_->start();
    attempted_=true;
    if(!context) return fail(vr::VRInitError_Init_InvalidInterface);
    auto* host=interface<vr::IVRServerDriverHost>(*context,vr::IVRServerDriverHost_Version);
    auto* props=interface<vr::IVRProperties>(*context,vr::IVRProperties_Version);
    auto* settings=interface<vr::IVRSettings>(*context,vr::IVRSettings_Version);
    if (!host || !props || !settings) return fail(vr::VRInitError_Init_InterfaceNotFound);
    host_=host; props_=props; settings_=settings;
    note(Event::DriverInit);
    if(lifecycle_) lifecycle_->start();
    return vr::VRInitError_None;
}
auto Provider::GetInterfaceVersions() noexcept -> const char* const* { return vr::k_InterfaceVersions; }
auto Provider::ShouldBlockStandbyMode() noexcept -> bool { return false; }
auto Provider::selected() const noexcept -> std::optional<Hand> {
    if (!settings_) return {};
    auto error=vr::VRSettingsError_UnsetSettingHasNoDefault;
    if (!settings_->GetBool(own_section,"allow_registration",&error) || error!=vr::VRSettingsError_None) return {};
    char side[16]{};
    if (!setting(*settings_,own_section,"side",side)) return {};
    if (std::strcmp(side,"left")==0) return Hand::Left;
    if (std::strcmp(side,"right")==0) return Hand::Right;
    return {};
}
auto Provider::role_ready() const noexcept -> bool {
#if defined(NYADES_FOREARM_DISCOVERY)
    return false; // wrist discovery is never an elbow and cannot publish.
#else
    if (!settings_ || !side_) return false;
    char key[96]{}; char assigned[48]{};
    std::snprintf(key,sizeof(key),"/devices/nyades_pulse_elbow/%s",serial(*side_));
    return setting(*settings_,"trackers",key,assigned) && std::strcmp(assigned,role(*side_))==0;
#endif
}
auto Provider::world_matches(Tick universe) const noexcept -> bool {
    if(!universe)return !feed_.requires_universe();
    if(!props_)return false;
    vr::CVRPropertyHelpers properties{props_};
    const auto hmd=properties.TrackedDeviceToPropertyContainer(vr::k_unTrackedDeviceIndex_Hmd);
    if(!hmd)return false;
    auto error=vr::TrackedProp_UnknownProperty;
    const auto current=properties.GetUint64Property(hmd,vr::Prop_CurrentUniverseId_Uint64,&error);
    return error==vr::TrackedProp_Success && current==universe;
}
auto Provider::ready_to_sample() const noexcept -> bool {
    return host_ && !host_->IsExiting() && added_ && enabled_ && !standby_ && valid(index_);
}
auto Provider::sound_events() noexcept -> bool {
    bool intact=true;
    for (unsigned i=0;i<64;++i) {
        vr::VREvent_t e{};
        if (!host_->PollNextEvent(&e,sizeof(e))) return intact;
        switch(e.eventType) {
            case vr::VREvent_EnterStandbyMode:
                standby_=true; note(Event::Standby,Reason::Callback); intact=false; break;
            case vr::VREvent_LeaveStandbyMode:
                standby_=false; note(Event::Wake,Reason::Callback); intact=false; break;
            case vr::VREvent_ChaperoneUniverseHasChanged:
            case vr::VREvent_SeatedZeroPoseReset:
            case vr::VREvent_StandingZeroPoseReset:
            case vr::VREvent_ChaperoneDataHasChanged:
                note(Event::OriginChange,Reason::OriginReset); intact=false; break;
            case vr::VREvent_TrackersSectionSettingChanged:
            case vr::VREvent_TrackedDeviceRoleChanged:
                note(Event::RoleChange,Reason::FixedRoleChanged); intact=false; break;
            default: break;
        }
    }
    note(Event::OriginChange,Reason::EventOverflow);
    return false; // Do not publish with unread origin/role events in the queue.
}
void Provider::note(Event type,Reason why,const Frame* frame) noexcept {
    if(!trace_) return;
    const auto now=clock_.now();
    if(type==Event::PoseAccepted) {
        if(last_trace_ && now>=last_trace_ && now-last_trace_<100*ms) return;
        last_trace_=now;
    }
    trace_->record({now,frame?frame->sequence:0,frame?frame->fused:0,
                    frame?frame->lease.origin_epoch:origin_,type,why,side_,
                    frame?frame->lease.channel:0,frame?frame->lease.generation:0,frame?frame->lease.optical_epoch:0});
}
void Provider::report(Status s) noexcept {
    if (s!=state_label_) { state_label_=s; note(Event::StateChanged,reason(s)); feed_.status(s); }
}
void Provider::submit(const vr::DriverPose_t& p) noexcept {
    if (!host_ || !valid(index_)) return;
    live_=p.poseIsValid;
    seen_live_ |= live_;
    last_connected_=p.deviceIsConnected;
    host_->TrackedDevicePoseUpdated(index_,p,sizeof(p));
}
void Provider::invalid(bool connected) noexcept {
    if (!live_ && last_connected_ && *last_connected_==connected) return;
    if(live_) note(Event::PoseWithdrawn,reason(state_label_));
    submit(invalid_pose(connected));
}
void Provider::lose(Status s) noexcept {
    gate_.stop();
    if (armed_) { armed_=false; feed_.retire(); }
    report(s);
}
void Provider::RunFrame() noexcept {
    const std::lock_guard lock{state_};
    if (!host_) return;
    if (host_->IsExiting()) {
        feed_.pause(); lose(Status::Lost); invalid(false); return;
    }
    const auto hand=selected();
    if (!hand || (side_ && side_!=hand)) {
        enabled_=false; feed_.pause(); lose(Status::Disabled); invalid(false); return;
    }
    const auto intact=sound_events();
    enabled_=true;
    if (standby_ || !intact) {
        feed_.pause(); lose(standby_?Status::Standby:Status::Lost); invalid(false); return;
    }
    if (!side_) {
        side_=hand; // Stable across this runtime, even if the host rejects or delays Activate.
        // Set the candidate flag for a synchronous Activate callback.
        added_=true;
        added_=host_->TrackedDeviceAdded(serial(*side_),vr::TrackedDeviceClass_GenericTracker,this);
        note(Event::Register,added_?Reason::None:Reason::HostRejected);
        if (!added_) { enabled_=false; index_=vr::k_unTrackedDeviceIndexInvalid; }
    }
    if (!added_) { lose(Status::HostRejected); return; }
    if (!ready_to_sample()) return;
    if (!role_ready()) {
#if defined(NYADES_FOREARM_DISCOVERY)
        feed_.pause(); lose(Status::WaitingForSource); invalid(!seen_live_); return;
#else
        feed_.pause(); lose(Status::WaitingForRole); invalid(!seen_live_); return;
#endif
    }

    feed_.listen(*side_);
    auto packet=feed_.poll();
    // Device settings, ownership and events may have changed during the read.
    const auto still_intact=sound_events();
    if (!ready_to_sample() || !still_intact || selected()!=side_ || !role_ready()) {
        feed_.pause(); lose(Status::Lost); invalid(false); return;
    }
    if (packet.notice) {
        switch (*packet.notice) {
            case Notice::Waiting: lose(Status::WaitingForSource); break;
            case Notice::Ambiguous: lose(Status::AmbiguousInput); break;
            case Notice::DiagnosticOnly: lose(Status::DiagnosticOnly); break;
            case Notice::Stale: lose(Status::DiagnosticStale); break;
        }
        invalid(!seen_live_);
        return;
    }
    auto& e=packet.evidence;
    const auto now=clock_.now();
    if (packet.stop || !e.authenticated || !e.on_wrist) {
        lose(packet.stop ? Status::Lost : Status::WaitingForSource); invalid(!packet.stop && !seen_live_); return;
    }
    if (e.lease.hand!=*side_ || !e.exclusive_role || e.claim!=Claim::VerifiedHardware || !e.independent_origin || !e.mapped_time) {
        lose(Status::NeedsQualifiedPose); invalid(!seen_live_); return;
    }
    if(!feed_.active(e.lease,now) || !world_matches(e.lease.universe) ||
       feed_.authority_epoch()!=packet.authority_epoch) {
        feed_.pause(); lose(Status::Lost); invalid(false); return;
    }
    const auto accept_at=clock_.now();
    if (packet.explicit_start && !armed_) {
        armed_=gate_.begin(e,accept_at);
        if(armed_)feed_.arm_accepted(e.lease,accept_at);
    }
    if (!armed_) {
        report(Status::AwaitingStart); invalid(!seen_live_); return;
    }
    if (packet.next && !gate_.offer(*packet.next,e,accept_at)) {
        note(Event::PoseRejected,reason(gate_.failure()),&*packet.next);
        lose(Status::Lost); invalid(false); return;
    }
    const auto submit_at=clock_.now();
    if (const auto next=gate_.next(e,submit_at)) {
        // Feed checks and runtime queries can take time. Re-read all host
        // predicates after that callback, then verify the in-process lease
        // token without another callback into the host or pipe worker.
        if(!feed_.active(next->lease,clock_.now()) || !ready_to_sample() ||
           selected()!=side_ || !role_ready() || !world_matches(next->lease.universe) ||
           !sound_events() || !ready_to_sample()) {
            feed_.pause(); lose(Status::Lost); invalid(false); return;
        }
        const auto call_at=clock_.now();
        if(feed_.authority_epoch()!=packet.authority_epoch) {
            feed_.pause(); lose(Status::Lost); invalid(false); return;
        }
        if(!gate_.view(call_at)){
            note(Event::PoseRejected,Reason::Time,&*next);
            lose(Status::Lost); invalid(false); return;
        }
        origin_=next->lease.origin_epoch;
        published_sequence_=next->sequence;
        published_channel_=next->lease.channel;
        published_authority_=packet.authority_epoch;
        submit(pose(*next,call_at));
        if(valid(index_) && live_){
            note(Event::PoseAccepted,Reason::Valid,&*next);
            report(Status::CalibrateInGame);
        }
    } else if (!gate_.armed()) {
        note(Event::PoseRejected,reason(gate_.failure()),packet.next?&*packet.next:nullptr);
        lose(Status::Lost); invalid(false);
    } else if (!gate_.view(submit_at)) {
        report(Status::AwaitingFreshPose); invalid(!seen_live_);
    }
}
auto Provider::Activate(vr::TrackedDeviceIndex_t index) noexcept -> vr::EVRInitError {
    const std::lock_guard lock{state_};
    if (!added_ || !side_ || !enabled_ || !host_ || !props_ || !valid(index) || valid(index_)) {
        return vr::VRInitError_Driver_Failed;
    }
    vr::CVRPropertyHelpers properties{props_};
    const auto container=properties.TrackedDeviceToPropertyContainer(index);
    if (!container) return vr::VRInitError_Driver_Failed;
    char registered[80]{};
    std::snprintf(registered,sizeof(registered),"%s/%s",own_driver,serial(*side_));
#if defined(NYADES_FOREARM_DISCOVERY)
    if (properties.SetStringProperty(container,vr::Prop_ManufacturerName_String,"Nyades Lab")!=vr::TrackedProp_Success ||
        properties.SetStringProperty(container,vr::Prop_ModelNumber_String,own_model)!=vr::TrackedProp_Success ||
        properties.SetStringProperty(container,vr::Prop_RegisteredDeviceType_String,registered)!=vr::TrackedProp_Success ||
        properties.SetStringProperty(container,vr::Prop_SerialNumber_String,serial(*side_))!=vr::TrackedProp_Success)
        return vr::VRInitError_Driver_Failed;
#else
    if (properties.SetStringProperty(container,vr::Prop_ManufacturerName_String,"Nyades Lab")!=vr::TrackedProp_Success ||
        properties.SetStringProperty(container,vr::Prop_ModelNumber_String,*side_==Hand::Left?"Nyades Pulse Left Elbow":"Nyades Pulse Right Elbow")!=vr::TrackedProp_Success ||
        properties.SetStringProperty(container,vr::Prop_RegisteredDeviceType_String,registered)!=vr::TrackedProp_Success ||
        properties.SetStringProperty(container,vr::Prop_ControllerType_String,"nyades_pulse_elbow")!=vr::TrackedProp_Success ||
        properties.SetStringProperty(container,vr::Prop_InputProfilePath_String,"{nyades_pulse_elbow}/input/nyades_pulse_elbow_profile.json")!=vr::TrackedProp_Success) {
        return vr::VRInitError_Driver_Failed;
    }
#endif
    index_=index;
    note(Event::Activate);
    last_connected_.reset();
    return vr::VRInitError_None;
}
void Provider::Deactivate() noexcept {
    const std::lock_guard lock{state_};
    if(valid(index_)) note(Event::Deactivate);
    index_=vr::k_unTrackedDeviceIndexInvalid;
    last_connected_.reset(); live_=false;
    feed_.pause();
    lose(Status::Lost);
}
void Provider::Cleanup() noexcept {
    const std::lock_guard lock{state_};
    note(Event::Cleanup);
    Deactivate();
    host_=nullptr; props_=nullptr; settings_=nullptr; enabled_=false;
    side_.reset(); added_=standby_=seen_live_=false; last_trace_=origin_=0;
    if(lifecycle_) lifecycle_->stop();
}
void Provider::EnterStandby() noexcept {
    const std::lock_guard lock{state_};
    standby_=true; note(Event::Standby,Reason::Callback); feed_.pause(); lose(Status::Standby); invalid(false);
}
void Provider::LeaveStandby() noexcept {
    const std::lock_guard lock{state_};
    if (standby_) { standby_=false; note(Event::Wake,Reason::Callback); lose(Status::Lost); }
}
auto Provider::GetComponent(const char*) noexcept -> void* { return nullptr; }
void Provider::DebugRequest(const char* request,char* response,std::uint32_t size) noexcept {
    const std::lock_guard lock{state_};
    if(request && std::strcmp(request,trace_request)==0 && trace_) { trace_->dump(response,size); return; }
    if (response && size) std::snprintf(response,size,"%s",name(state_label_));
}
auto Provider::GetPose() noexcept -> vr::DriverPose_t {
    const std::lock_guard lock{state_};
    if (host_ && enabled_ && valid(index_) && !standby_) {
        const auto now=clock_.now();
        if (const auto f=gate_.view(now);f && f->sequence==published_sequence_ &&
            f->lease.channel==published_channel_ && live_) {
            if(!f->lease.universe)return pose(*f,now); // No v1 release feed can produce a frame.
            if(feed_.active(f->lease,clock_.now()) && world_matches(f->lease.universe) &&
               selected()==side_ && role_ready() && !host_->IsExiting()){
                const auto call_at=clock_.now();
                if(feed_.authority_epoch()==published_authority_ && gate_.view(call_at))return pose(*f,call_at);
            }
        }
        return invalid_pose(!seen_live_);
    }
    return invalid_pose(false);
}
}
