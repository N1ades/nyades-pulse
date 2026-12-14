#pragma once
#include "diagnostic_pipe.hpp"
#include "provider.hpp"
#include <utility>
namespace nyades::elbow::diag {
inline auto trace_reason(PipeEvent e) noexcept -> Reason {
    switch(e) {
        case PipeEvent::Idle: return Reason::None;
        case PipeEvent::ClientVerified: return Reason::ClientVerified;
        case PipeEvent::PeerRejected: return Reason::PeerRejected;
        case PipeEvent::FrameRejected: return Reason::InvalidSignatureOrFrame;
        case PipeEvent::Connected: return Reason::AuthChallenge;
        case PipeEvent::Fresh: return Reason::SignedDiagnostic;
        case PipeEvent::Stopped: return Reason::ParsedStop;
        case PipeEvent::Closed: return Reason::Disconnected;
        case PipeEvent::NoAccess: return Reason::PolicyMissing;
    }
    return Reason::None;
}
inline auto trace_policy(PipePolicy policy,Trace* trace) noexcept -> PipePolicy {
    if(trace){
        policy.audit_context=trace;
        policy.audit=[](void* context,const PipeAudit& e) noexcept {
            static_cast<Trace*>(context)->record({e.at,e.sequence,e.observed,0,Event::Pipe,
                trace_reason(e.event),e.side,e.channel_epoch,0,e.optical_epoch});
        };
    }
    return policy;
}
// A distinct adapter, not an Authenticated/VerifiedHardware claim.
// No network or Calibration controls are reachable from these messages.
class DiagnosticFeed final : public Feed {
    Pipe pipe_;
public:
    explicit DiagnosticFeed(PipePolicy policy,Trace* trace=nullptr) noexcept : pipe_(trace_policy(std::move(policy),trace)) {}
    void listen(Hand hand) noexcept override { pipe_.listen(hand); }
    void pause() noexcept override { pipe_.pause(); }
    void retire() noexcept override {}
    void status(Status) noexcept override {}
    auto report() noexcept -> std::optional<Report> { return pipe_.latest(); }
    auto poll() noexcept -> Packet override {
        Packet result{};
        if(const auto report=pipe_.latest()) {
            switch(report->kind) {
                case Kind::Waiting: result.notice=Notice::Waiting; break;
                case Kind::Ambiguous: result.notice=Notice::Ambiguous; break;
                case Kind::DiagnosticOnly: result.notice=Notice::DiagnosticOnly; break;
                case Kind::Stale: result.notice=Notice::Stale; break;
                case Kind::Stop: break;
            }
        }
        // Invariant: explicit_start is false, evidence is empty, next is nullopt.
        return result;
    }
};
}
