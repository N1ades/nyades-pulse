#pragma once
#include "gate.hpp"
#include "trace.hpp"
#include <mutex>
#include <openvr_driver.h>

namespace nyades::elbow {
enum class Status {
    Disabled, WaitingForRole, WaitingForSource, NeedsQualifiedPose, AwaitingStart,
    AwaitingFreshPose, CalibrateInGame, Lost, Standby, HostRejected,
    AmbiguousInput, DiagnosticOnly, DiagnosticStale
};
enum class Notice { Waiting, Ambiguous, DiagnosticOnly, Stale };
struct Packet {
    Evidence evidence{};
    bool explicit_start{}, stop{};
    std::optional<Frame> next;
    std::optional<Notice> notice;
    Tick authority_epoch{}; // Process-only token, not a wire timestamp.
};
class Feed {
public:
    // Nonblocking, authenticated ownership verifier is responsible for making Evidence.
    // Unknown authority must return the all-zero packet; fixtures do not ship in the DLL.
    virtual void listen(Hand) noexcept {}
    virtual void pause() noexcept {}
    virtual auto requires_universe() const noexcept -> bool { return false; }
    virtual auto active(const Lease&,Tick) noexcept -> bool { return true; }
    virtual auto authority_epoch() const noexcept -> Tick { return 0; }
    virtual void arm_accepted(const Lease&,Tick) noexcept {}
    virtual auto poll() noexcept -> Packet = 0;
    virtual void retire() noexcept = 0;
    virtual void status(Status) noexcept = 0;
protected:
    ~Feed() = default;
};
class Clock {
public:
    virtual auto now() noexcept -> Tick = 0;
protected:
    ~Clock() = default;
};

class Provider final : public vr::IServerTrackedDeviceProvider, public vr::ITrackedDeviceServerDriver {
    Feed& feed_;
    Clock& clock_;
    Gate gate_;
    Trace* trace_{};
    TraceLifecycle* lifecycle_{};
    bool attempted_{};
    Tick last_trace_{}, origin_{}, published_sequence_{}, published_channel_{}, published_authority_{};
    // Host reentry on the submitting thread is allowed. No worker calls host interfaces.
    std::recursive_mutex state_;
    vr::IVRServerDriverHost* host_{};
    vr::IVRProperties* props_{};
    vr::IVRSettings* settings_{};
    vr::TrackedDeviceIndex_t index_{vr::k_unTrackedDeviceIndexInvalid};
    std::optional<Hand> side_;
    std::optional<bool> last_connected_;
    bool added_{}, enabled_{}, standby_{}, live_{}, seen_live_{}, armed_{};
    Status state_label_{Status::Disabled};
    auto selected() const noexcept -> std::optional<Hand>;
    auto role_ready() const noexcept -> bool;
    auto world_matches(Tick universe) const noexcept -> bool;
    auto sound_events() noexcept -> bool;
    void note(Event,Reason=Reason::None,const Frame* = nullptr) noexcept;
    void lose(Status) noexcept;
    void report(Status) noexcept;
    void invalid(bool connected) noexcept;
    void submit(const vr::DriverPose_t&) noexcept;
    auto ready_to_sample() const noexcept -> bool;
public:
    Provider(Feed& f,Clock& c,Limits limits,Trace* trace=nullptr,TraceLifecycle* lifecycle=nullptr) noexcept :
        feed_(f),clock_(c),gate_(limits),trace_(trace),lifecycle_(lifecycle) {}
    auto Init(vr::IVRDriverContext*) noexcept -> vr::EVRInitError override;
    void Cleanup() noexcept override;
    auto GetInterfaceVersions() noexcept -> const char* const* override;
    void RunFrame() noexcept override;
    auto ShouldBlockStandbyMode() noexcept -> bool override;
    void EnterStandby() noexcept override;
    void LeaveStandby() noexcept override;

    auto Activate(vr::TrackedDeviceIndex_t) noexcept -> vr::EVRInitError override;
    void Deactivate() noexcept override;
    auto GetComponent(const char*) noexcept -> void* override;
    void DebugRequest(const char*,char*,std::uint32_t) noexcept override;
    auto GetPose() noexcept -> vr::DriverPose_t override;
};
}
