#pragma once
// Client side, never include openvr_driver.h in this binary. The existing
// owned and version-checked IVRSystem/IVRDebug interfaces must outlive the call.
#include <openvr.h>
#include <array>
#include <algorithm>
#include <cstddef>
#include <cstring>
#include <span>
#include <string_view>

namespace nyades::elbow::trace_client {
inline constexpr std::size_t capacity=32768;
inline constexpr std::string_view header_prefix="{\"schema\":\"nyades-elbow-trace/v1\",";
enum class Result { Read, NoSession, NotFound, Ambiguous, Changed, Malformed };
struct Report { Result result{}; std::size_t bytes{}; };
template<class System> auto property_equals(System& system,vr::TrackedDeviceIndex_t index,vr::ETrackedDeviceProperty key,
                                            std::string_view match) noexcept -> bool {
    std::array<char,128> value{};
    vr::ETrackedPropertyError error=vr::TrackedProp_UnknownProperty;
    const auto n=system.GetStringTrackedDeviceProperty(index,key,value.data(),static_cast<std::uint32_t>(value.size()),&error);
    return error==vr::TrackedProp_Success && n==match.size()+1 && n<=value.size() &&
           value[n-1]==0 && std::string_view(value.data(),n-1)==match;
}
template<class System> auto owned(System& system,vr::TrackedDeviceIndex_t index,bool left) noexcept -> bool {
    return system.GetTrackedDeviceClass(index)==vr::TrackedDeviceClass_GenericTracker &&
           property_equals(system,index,vr::Prop_SerialNumber_String,left?"NYADES-PULSE-ELBOW-L":"NYADES-PULSE-ELBOW-R") &&
           property_equals(system,index,vr::Prop_TrackingSystemName_String,"nyades_pulse_elbow") &&
           property_equals(system,index,vr::Prop_RegisteredDeviceType_String,
                           left?"nyades_pulse_elbow/NYADES-PULSE-ELBOW-L":"nyades_pulse_elbow/NYADES-PULSE-ELBOW-R");
}
template<class System,class Debug,class Alive>
auto snapshot(System& system,Debug& debug,Alive alive,bool left,std::span<char,capacity> buffer) noexcept -> Report {
    buffer[0]=0;
    if(!alive()) return {Result::NoSession,0};
    vr::TrackedDeviceIndex_t found=vr::k_unTrackedDeviceIndexInvalid;
    for(vr::TrackedDeviceIndex_t i=1;i<vr::k_unMaxTrackedDeviceCount;++i){
        if(!alive()) return {Result::NoSession,0};
        if(!owned(system,i,left)) continue;
        if(found!=vr::k_unTrackedDeviceIndexInvalid) return {Result::Ambiguous,0};
        found=i;
    }
    if(found==vr::k_unTrackedDeviceIndexInvalid) return {Result::NotFound,0};
    if(!alive() || !owned(system,found,left) || !alive()) return {Result::Changed,0};
    // This is a read of one known virtual device, never of SteamVR settings or
    // other devices' diagnostics. No Initialize, Restart, Setup, or Shutdown.
    std::fill(buffer.begin(),buffer.end(),0);
    const auto size=debug.DriverDebugRequest(found,"nyades-elbow-trace/v1",buffer.data(),static_cast<std::uint32_t>(buffer.size()));
    const auto reject=[&](Result r) noexcept {buffer[0]=0;return Report{r,0};};
    if(!alive() || !owned(system,found,left) || !alive()) return reject(Result::Changed);
    if(size<2 || size>buffer.size() || buffer[size-1]!=0 || buffer[size-2]!='\n' || std::memchr(buffer.data(),0,size-1)) {
        return reject(Result::Malformed);
    }
    const std::string_view raw{buffer.data(),size-1};
    if(!raw.starts_with(header_prefix)) return reject(Result::Malformed);
    for(const unsigned char c:raw) if(c!='\n' && (c<32 || c>126)) return reject(Result::Malformed);
    // Collector still parses the schema, verifies that kept matches line count,
    // whitelists exact fields and caps retention before saving anything.
    return {Result::Read,size-1};
}
}
