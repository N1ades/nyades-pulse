#pragma once
#include "optical.hpp"
#include <mutex>
#include <openvr_driver.h>
namespace nyades::reference {
#if defined(NYADES_FOREARM_OUTPUT) || defined(NYADES_FOREARM_BOOTSTRAP)
inline constexpr char name[]="nyades_pulse_forearm";
inline constexpr char settings_section[]="driver_nyades_pulse_forearm";
inline constexpr auto serial(Hand h) noexcept {
    return h==Hand::Left?"NYADES-PULSE-FOREARM-L":"NYADES-PULSE-FOREARM-R";
}
#else
inline constexpr char name[]="nyades_pulse_ref_acceptance";
inline constexpr char settings_section[]="driver_nyades_pulse_ref_acceptance";
inline constexpr auto serial(Hand h) noexcept {
    return h==Hand::Left?"NYADES-PULSE-REFERENCE-ACCEPT-L":"NYADES-PULSE-REFERENCE-ACCEPT-R";
}
#endif
enum class State{NotAuthorized, Waiting, TrialProbeOnly, Rejected, Standby};
struct Packet {
    std::optional<Arm> arm;
    std::optional<Captured> next;
    std::uint64_t token{};
};
class Feed {
public:
    virtual void listen() noexcept=0;
    virtual void suspend() noexcept=0;
    virtual auto poll() noexcept ->Packet=0;
    virtual void accept(const Id&,Tick) noexcept=0;
    virtual void submitted(const Submission&) noexcept{}
    virtual auto active(const Id&,Tick) noexcept ->bool=0;
    virtual auto version() const noexcept ->std::uint64_t=0;
protected:
    ~Feed()=default;
};
using Clock=Tick(*)() noexcept;
using Closed=bool(*)() noexcept;
class Provider final:public vr::IServerTrackedDeviceProvider, public vr::ITrackedDeviceServerDriver {
    Feed& feed_;
    Hand side_;
    Clock clock_;
    Closed closed_;
    Gate gate_;
    // Access only from callbacks, never directly from the named-pipe thread.
    std::recursive_mutex mutex_;
    vr::IVRServerDriverHost* host_{};
    vr::IVRProperties* properties_{};
    vr::IVRSettings* settings_{};
    vr::TrackedDeviceIndex_t index_{vr::k_unTrackedDeviceIndexInvalid};
    std::optional<Id> id_;
    std::uint64_t token_{},published_{};
    bool attempted_{},adding_{},registered_{},standby_{},glowing_{},ever_valid_{};
    std::optional<bool> connected_;
    State status_{State::NotAuthorized};
    auto runtime() noexcept ->bool;
    auto world(Tick) noexcept ->bool;
    auto available() noexcept ->bool;
    auto events() noexcept ->bool;
    auto unassigned() noexcept ->bool;
    void invalid(bool connection) noexcept;
    void stop(State,bool connection=false) noexcept;
    auto final_fence(Tick universe) noexcept ->bool;
public:
    Provider(Feed& f,Hand side,Digest reference,Rigid map,Clock clock,Closed closed) noexcept:
        feed_(f),side_(side),clock_(clock),closed_(closed),gate_(side,reference,map){}
    auto Init(vr::IVRDriverContext*) noexcept ->vr::EVRInitError override;
    void Cleanup() noexcept override;
    auto GetInterfaceVersions() noexcept ->const char* const* override;
    void RunFrame() noexcept override;
    auto ShouldBlockStandbyMode() noexcept ->bool override;
    void EnterStandby() noexcept override;
    void LeaveStandby() noexcept override;
    auto Activate(vr::TrackedDeviceIndex_t) noexcept ->vr::EVRInitError override;
    void Deactivate() noexcept override;
    auto GetComponent(const char*) noexcept ->void* override;
    void DebugRequest(const char*,char*,std::uint32_t) noexcept override;
    auto GetPose() noexcept ->vr::DriverPose_t override;
};
}
