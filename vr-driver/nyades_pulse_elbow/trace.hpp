#pragma once
#include "gate.hpp"
#include <atomic>
#include <mutex>

namespace nyades::elbow {
enum class Event {
    Factory, DriverInit, Register, Activate, Deactivate, Cleanup, StateChanged,
    OriginChange, RoleChange, Standby, Wake, PoseAccepted, PoseRejected, PoseWithdrawn, Pipe
};
enum class Reason {
    None, Disabled, WaitingRole, WaitingSource, Unqualified, AwaitingStart, WaitingPose, Valid,
    Lost, HostRejected, NoClock, Lease, Time, Orientation, Envelope, Jump, Sequence, Reference,
    ClientVerified, PeerRejected, InvalidSignatureOrFrame, AuthChallenge, SignedDiagnostic,
    ParsedStop, Disconnected, PolicyMissing, EventOverflow, Callback, OriginReset, FixedRoleChanged,
    Paused, Ambiguous, DiagnosticOnly, Stale, WrongInterface, InitFailed
};
struct TraceRow {
    Tick now{}, sequence{}, observed{}, origin{};
    Event event{};
    Reason reason{};
    std::optional<Hand> hand{};
    Tick channel_epoch{}, lease_generation{}, optical_epoch{};
    std::uint32_t repeat{1};
};
enum class TraceMode {Off,Health,Qa};
class Trace {
    static constexpr std::size_t capacity=128;
    const bool requested_;
    const TraceMode mode_;
    std::atomic_bool enabled_{};
    std::array<char,33> run_{};
    Tick created_utc_ms_{}, created_qpc_ns_{};
    std::mutex guard_;
    std::array<TraceRow,capacity> rows_{};
    std::array<TraceRow,16> boot_{};
    std::size_t boot_count_{};
    std::size_t start_{}, count_{};
    std::atomic<Tick> dropped_{};
public:
    explicit Trace(bool enabled=false) noexcept : requested_(enabled),mode_(enabled?TraceMode::Qa:TraceMode::Off) { start(); }
    explicit Trace(TraceMode mode) noexcept : requested_(mode!=TraceMode::Off),mode_(mode) { start(); }
    void start() noexcept;
    void record(TraceRow) noexcept;
    // Whole JSONL records only; startup evidence first, then newest ring records.
    void dump(char* out,std::uint32_t size) noexcept;
};
class TraceLifecycle {
public:
    virtual void start() noexcept=0;
    virtual void stop() noexcept=0;
    virtual auto startup_failure() noexcept -> bool=0;
protected:
    ~TraceLifecycle()=default;
};
inline constexpr char trace_request[]="nyades-elbow-trace/v1";
}
