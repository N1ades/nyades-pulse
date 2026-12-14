#include "read_trace.hpp"
#include <algorithm>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <string>
using namespace nyades::elbow::trace_client;
static unsigned assertions{};
#define CHECK(x) do { ++assertions; if(!(x)) {std::fprintf(stderr,"FAIL line %d: %s\n",__LINE__,#x); std::exit(2);} } while(false)

struct Runtime {
    std::string serial="NYADES-PULSE-ELBOW-L",system="nyades_pulse_elbow",type="nyades_pulse_elbow/NYADES-PULSE-ELBOW-L";
    bool alive=true, duplicate=false, redirected=false;
    enum Mode { Normal, TruncatedLine, TruncatedReturn, Oversize, NullInside, BadSchema, Lost, Swapped, Full } mode{};
    unsigned read_count{};
    auto GetTrackedDeviceClass(vr::TrackedDeviceIndex_t i) noexcept -> vr::ETrackedDeviceClass {
        return i==8 || (i==10 && duplicate) ?vr::TrackedDeviceClass_GenericTracker:vr::TrackedDeviceClass_Invalid;
    }
    auto GetStringTrackedDeviceProperty(vr::TrackedDeviceIndex_t i,vr::ETrackedDeviceProperty key,char* out,
                                        std::uint32_t cap,vr::ETrackedPropertyError* error) noexcept -> std::uint32_t {
        CHECK(GetTrackedDeviceClass(i)==vr::TrackedDeviceClass_GenericTracker);
        const auto& val=key==vr::Prop_SerialNumber_String?serial:key==vr::Prop_TrackingSystemName_String?system:type;
        *error=vr::TrackedProp_Success;
        CHECK(val.size()+1<=cap);std::memcpy(out,val.c_str(),val.size()+1);
        return static_cast<std::uint32_t>(val.size()+1);
    }
    auto DriverDebugRequest(vr::TrackedDeviceIndex_t id,const char* request,char* buffer,std::uint32_t cap) noexcept -> std::uint32_t {
        CHECK(id==8 && std::strcmp(request,"nyades-elbow-trace/v1")==0 && cap==capacity);
        ++read_count;
        std::string s="{\"schema\":\"nyades-elbow-trace/v1\",\"driver\":\"0.1.0-qa\",\"kept\":0}\n";
        if(mode==BadSchema) s[5]='X';
        if(mode==TruncatedLine) s.pop_back();
        if(mode==NullInside) s[9]=0;
        if(mode==Lost) alive=false;
        if(mode==Swapped) serial="OTHER-TRACKER";
        if(mode==Full) {s.resize(capacity-2,' ');s.push_back('\n');}
        if(mode==Oversize) return cap+1;
        CHECK(s.size()+1<=cap);
        std::memcpy(buffer,s.data(),s.size());
        if(mode==TruncatedReturn) {buffer[s.size()]='x';}
        return static_cast<std::uint32_t>(s.size()+1);
    }
};
auto collect(Runtime& x,std::span<char,capacity> b) {
    return snapshot(x,x,[&]{return x.alive;},true,b);
}
int main() {
    std::array<char,capacity> buf{};
    {Runtime x; const auto s=collect(x,buf);CHECK(s.result==Result::Read && s.bytes>=header_prefix.size() && x.read_count==1);}
    {Runtime x;x.alive=false;CHECK(collect(x,buf).result==Result::NoSession && x.read_count==0);}
    {Runtime x;x.duplicate=true;CHECK(collect(x,buf).result==Result::Ambiguous && x.read_count==0);}
    {Runtime x;x.type="fake";CHECK(collect(x,buf).result==Result::NotFound && x.read_count==0);}
    {Runtime x;x.system="fake";CHECK(collect(x,buf).result==Result::NotFound && x.read_count==0);}
    for(auto mode:{Runtime::TruncatedLine,Runtime::TruncatedReturn,Runtime::Oversize,Runtime::NullInside,Runtime::BadSchema}) {
        Runtime x;x.mode=mode;const auto s=collect(x,buf);CHECK(s.result==Result::Malformed && s.bytes==0 && buf[0]==0);
    }
    for(auto mode:{Runtime::Lost,Runtime::Swapped}) {
        Runtime x;x.mode=mode;const auto s=collect(x,buf);CHECK(s.result==Result::Changed && s.bytes==0 && buf[0]==0);
    }
    {Runtime x;x.mode=Runtime::Full;const auto s=collect(x,buf);CHECK(s.result==Result::Read && s.bytes==capacity-1);}
    std::printf("PASS passive owned-driver trace reader: %u assertions, no runtime init\n",assertions);
}
