#include "authority.hpp"
#include <cstring>
// The standard driver factory cannot include this source. An explicitly
// pinned private enrollment is required; the fixture authority cannot coexist.
#if defined(NYADES_FOREARM_OUTPUT) && defined(NYADES_FOREARM_BOOTSTRAP)
#error "Do not ship gameplay and physical bootstrap authority in the same factory"
#endif
#if defined(NYADES_FOREARM_OUTPUT)
#if !defined(NYADES_FOREARM_ENROLLED_POLICY) || defined(NYADES_REF_ENROLLED_POLICY) || defined(NYADES_REF_OFFLINE_FIXTURE)
#error "Forearm publication requires its own private enrollment"
#endif
#include "forearm-local-policy.hpp"
#else
#if !defined(NYADES_REF_ENROLLED_POLICY) || defined(NYADES_REF_OFFLINE_FIXTURE)
#error "Private geometry driver requires explicit local enrollment; offline fixture never builds a DLL."
#endif
#include "local-policy.hpp"
#endif
extern "C" __declspec(dllexport) auto HmdDriverFactory(const char* version,int* err) noexcept->void* {
    using namespace nyades::reference;
#if defined(NYADES_FOREARM_OUTPUT) && defined(NYADES_FOREARM_BOOTSTRAP)
#error "Do not ship gameplay and physical bootstrap authority in the same factory"
#endif
#if defined(NYADES_FOREARM_OUTPUT)
    static const auto policy=nyades_forearm_enrollment();
#else
    static const auto policy=nyades_reference_enrollment();
#endif
    static authority::Peer runtime{policy.runtime};
    static authority::Peer peer{policy.producer};
    if(!version || std::strcmp(version,vr::IServerTrackedDeviceProvider_Version)!=0 ||
       !runtime.check(GetCurrentProcessId())){
        if(err)*err=vr::VRInitError_Init_InterfaceNotFound;
        return nullptr;
    }
    static LocalFeed feed{LocalPolicy{policy.pipe,policy.key,policy.side,policy.reference,
        authority::Peer::verify,&peer,authority::game_closed}};
    static Provider provider{feed,policy.side,policy.reference,policy.trial_map,
        nyades::elbow::diag::qpc_now,authority::game_closed};
    if(err)*err=vr::VRInitError_None;
    return static_cast<vr::IServerTrackedDeviceProvider*>(&provider);
}
