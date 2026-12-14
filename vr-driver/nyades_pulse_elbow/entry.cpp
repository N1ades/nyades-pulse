#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include "provider.hpp"
#if defined(NYADES_FOREARM_DISCOVERY) && (defined(NYADES_ELBOW_POSE_POLICY_HEADER) || defined(NYADES_ELBOW_DIAGNOSTIC_POLICY_HEADER))
#error "No elbow publication policy in wrist discovery"
#endif
#include <cstring>
#include <limits>
#if defined(NYADES_ELBOW_QA_TRACE) || defined(NYADES_ELBOW_STABLE_HEALTH)
#include "sidecar.hpp"
#endif
#if defined(NYADES_ELBOW_POSE_POLICY_HEADER)
#if defined(NYADES_ELBOW_DIAGNOSTIC_POLICY_HEADER) || defined(NYADES_ELBOW_V2_OFFLINE_FIXTURE)
#error "No diagnostic or fixture authority in the enrolled upper-arm writer"
#endif
#include "pose_feed.hpp"
#include NYADES_ELBOW_POSE_POLICY_HEADER
#elif defined(NYADES_ELBOW_DIAGNOSTIC_POLICY_HEADER)
#include "diagnostic_feed.hpp"
#include NYADES_ELBOW_DIAGNOSTIC_POLICY_HEADER
#endif

namespace {
using namespace nyades::elbow;
class WinClock final : public Clock {
public:
    auto now() noexcept -> Tick override {
        LARGE_INTEGER tick{}, freq{};
        if(!QueryPerformanceFrequency(&freq) || freq.QuadPart<=0 || freq.QuadPart>1000000000 ||
           !QueryPerformanceCounter(&tick) || tick.QuadPart<=0) return 0;
        const auto n=static_cast<Tick>(tick.QuadPart);
        const auto f=static_cast<Tick>(freq.QuadPart);
        constexpr Tick second=1000000000;
        const auto whole=n/f;
        const auto fraction=(n%f)*second/f;
        if(whole>(std::numeric_limits<Tick>::max()-fraction)/second) return 0;
        return whole*second+fraction;
    }
};
// Deliberately fail closed: do not infer trusted producer identity, a mounted,
// validated profile or optically verified origin from the existence of SteamVR.
// Only discovery/registration is linked in this candidate. No IPC and no I/O.
class NoQualifiedProducer final : public Feed {
    auto poll() noexcept -> Packet override { return {}; }
    void retire() noexcept override {}
    void status(Status) noexcept override {}
};
}
extern "C" __declspec(dllexport) auto HmdDriverFactory(const char* version,int* err) noexcept -> void* {
#if defined(NYADES_ELBOW_QA_TRACE) || defined(NYADES_ELBOW_STABLE_HEALTH)
#if defined(NYADES_ELBOW_STABLE_HEALTH)
    constexpr auto profile=SidecarProfile::Health;
    static Trace trace{TraceMode::Health};
#else
    constexpr auto profile=SidecarProfile::Qa;
    static Trace trace{TraceMode::Qa};
#endif
    static Sidecar sidecar{trace,approved_runtime_sidecar_directory(profile)};
    auto* lifecycle=static_cast<TraceLifecycle*>(&sidecar);
#else
    static Trace trace{false};
    TraceLifecycle* lifecycle=nullptr;
#endif
    static WinClock clock;
    if (!version || std::strcmp(version,vr::IServerTrackedDeviceProvider_Version)!=0) {
        trace.record({clock.now(),0,0,0,Event::Factory,Reason::WrongInterface,{}});
        if(lifecycle) (void)lifecycle->startup_failure();
        if(err) *err=vr::VRInitError_Init_InterfaceNotFound;
        return nullptr;
    }
    trace.record({clock.now(),0,0,0,Event::Factory,Reason::None,{}});
#if defined(NYADES_ELBOW_POSE_POLICY_HEADER)
    // Not defined by the build scripts. A future release must enroll an approved
    // signed image, public key and qualified mount/output-space profile.
    static posev2::PoseFeed source{nyades_elbow_upper_arm_policy()};
    constexpr Limits limits{50*ms,50*ms,220*ms,180*ms,2*ms};
#elif defined(NYADES_ELBOW_DIAGNOSTIC_POLICY_HEADER)
    // Only a reviewed release policy may create the endpoint. It must bind the
    // producer binary identity as well as the enrolled public ECDSA key.
    static diag::DiagnosticFeed source{nyades_elbow_diagnostic_policy(),&trace};
#else
    static NoQualifiedProducer source;
#endif
#if defined(NYADES_ELBOW_POSE_POLICY_HEADER)
    static Provider provider{source,clock,limits,&trace,lifecycle};
#else
    static Provider provider{source,clock,Limits{},&trace,lifecycle};
#endif
    if(err) *err=vr::VRInitError_None;
    return static_cast<vr::IServerTrackedDeviceProvider*>(&provider);
}
