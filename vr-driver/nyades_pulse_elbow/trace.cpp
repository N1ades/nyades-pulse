#include "trace.hpp"
#include <algorithm>
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <bcrypt.h>
#include <cstdio>
#include <cstring>
#include <limits>

namespace nyades::elbow {
namespace {
auto event_name(Event e) noexcept -> const char* {
    switch(e) {
        case Event::Factory: return "factory";
        case Event::DriverInit: return "driver_init";
        case Event::Register: return "register";
        case Event::Activate: return "activate";
        case Event::Deactivate: return "deactivate";
        case Event::Cleanup: return "cleanup";
        case Event::StateChanged: return "state_changed";
        case Event::OriginChange: return "origin_change";
        case Event::RoleChange: return "role_change";
        case Event::Standby: return "standby";
        case Event::Wake: return "wake";
        case Event::PoseAccepted: return "pose_accepted";
        case Event::PoseRejected: return "pose_rejected";
        case Event::PoseWithdrawn: return "pose_withdrawn";
        case Event::Pipe: return "pipe";
    }
    return "unknown";
}
auto reason_name(Reason e) noexcept -> const char* {
    switch(e) {
        case Reason::None: return "none";
        case Reason::Disabled: return "disabled";
        case Reason::WaitingRole: return "waiting_role";
        case Reason::WaitingSource: return "waiting_source";
        case Reason::Unqualified: return "unqualified";
        case Reason::AwaitingStart: return "awaiting_start";
        case Reason::WaitingPose: return "waiting_pose";
        case Reason::Valid: return "valid";
        case Reason::Lost: return "lost";
        case Reason::HostRejected: return "host_rejected";
        case Reason::NoClock: return "no_clock";
        case Reason::Lease: return "lease";
        case Reason::Time: return "time";
        case Reason::Orientation: return "orientation";
        case Reason::Envelope: return "envelope";
        case Reason::Jump: return "jump";
        case Reason::Sequence: return "sequence";
        case Reason::Reference: return "reference";
        case Reason::ClientVerified: return "client_verified";
        case Reason::PeerRejected: return "peer_rejected";
        case Reason::InvalidSignatureOrFrame: return "invalid_signature_or_frame";
        case Reason::AuthChallenge: return "auth_challenge";
        case Reason::SignedDiagnostic: return "signed_diagnostic";
        case Reason::ParsedStop: return "parsed_stop";
        case Reason::Disconnected: return "disconnected";
        case Reason::PolicyMissing: return "policy_missing";
        case Reason::EventOverflow: return "event_overflow";
        case Reason::Callback: return "callback";
        case Reason::OriginReset: return "origin_reset";
        case Reason::FixedRoleChanged: return "fixed_role_changed";
        case Reason::Paused: return "paused";
        case Reason::Ambiguous: return "ambiguous";
        case Reason::DiagnosticOnly: return "diagnostic_only";
        case Reason::Stale: return "stale";
        case Reason::WrongInterface: return "wrong_interface";
        case Reason::InitFailed: return "init_failed";
    }
    return "unknown";
}
auto hand_name(std::optional<Hand> side) noexcept -> const char* {
    if(side==Hand::Left) return "left";
    if(side==Hand::Right) return "right";
    return "none";
}
auto sample_clocks(Tick& qpc,Tick& utc) noexcept -> void {
    LARGE_INTEGER before{},after{},frequency{};
    FILETIME utc_time{};
    if(!QueryPerformanceFrequency(&frequency) || frequency.QuadPart<=0 || frequency.QuadPart>1000000000 ||
       !QueryPerformanceCounter(&before) || before.QuadPart<=0) return;
    GetSystemTimePreciseAsFileTime(&utc_time);
    if(!QueryPerformanceCounter(&after) || after.QuadPart<before.QuadPart) return;
    const auto ticks=static_cast<Tick>(before.QuadPart)+(static_cast<Tick>(after.QuadPart)-static_cast<Tick>(before.QuadPart))/2;
    const auto freq=static_cast<Tick>(frequency.QuadPart);
    constexpr Tick s=1000000000, utc_1970=116444736000000000;
    const auto fraction=(ticks%freq)*s/freq;
    const auto clock=(static_cast<Tick>(utc_time.dwHighDateTime)<<32)|utc_time.dwLowDateTime;
    if(ticks/freq>(std::numeric_limits<Tick>::max()-fraction)/s || clock<utc_1970) return;
    qpc=(ticks/freq)*s+fraction;
    utc=(clock-utc_1970)/10000;
}
auto ull(Tick n) noexcept -> unsigned long long {return static_cast<unsigned long long>(n);}
}
void Trace::start() noexcept {
    const std::lock_guard lock{guard_};
    enabled_.store(false,std::memory_order_relaxed);
    start_=count_=boot_count_=0; dropped_.store(0,std::memory_order_relaxed); run_.fill(0); created_qpc_ns_=created_utc_ms_=0;
    if(!requested_) return;
    sample_clocks(created_qpc_ns_,created_utc_ms_);
    std::array<BYTE,16> salt{};
    if(BCryptGenRandom(nullptr,salt.data(),static_cast<ULONG>(salt.size()),BCRYPT_USE_SYSTEM_PREFERRED_RNG)!=0) return;
    constexpr char hex[]="0123456789abcdef";
    for(std::size_t i=0;i<salt.size();++i) {
        run_[2*i]=hex[salt[i]>>4];run_[2*i+1]=hex[salt[i]&15u];
    }
    enabled_.store(true,std::memory_order_release);
}
namespace {
auto boot_event(Event e) noexcept -> bool {
    return e==Event::Factory || e==Event::DriverInit || e==Event::Register || e==Event::Activate;
}
auto similar(const TraceRow& old,const TraceRow& newer) noexcept -> bool {
    return old.event==newer.event && old.reason==newer.reason && old.hand==newer.hand &&
           old.channel_epoch==newer.channel_epoch && old.lease_generation==newer.lease_generation &&
           old.origin==newer.origin && old.optical_epoch==newer.optical_epoch &&
           newer.now>=old.now && newer.now-old.now<250*ms;
}
auto allow_health(const TraceRow& r) noexcept -> bool {
    switch(r.event){
        case Event::Factory: case Event::DriverInit: case Event::Register:
        case Event::Activate: case Event::Deactivate: case Event::Cleanup: case Event::StateChanged:
        case Event::OriginChange: case Event::RoleChange: case Event::Standby: case Event::Wake:
           return true;
        case Event::Pipe: return r.reason!=Reason::SignedDiagnostic;
        case Event::PoseAccepted: case Event::PoseRejected: case Event::PoseWithdrawn: return false;
    }
    return false;
}
constexpr std::size_t line_cap=384, header_room=330;
auto render(char (&line)[line_cap],const TraceRow& row,bool startup,bool health,Tick begin) noexcept -> int {
    if(health){
        const auto elapsed= row.now>=begin ? (row.now-begin)/ms : 0;
        return std::snprintf(line,sizeof(line),
            "{\"elapsed_ms\":%llu,\"event\":\"%s\",\"reason\":\"%s\",\"side\":\"%s\","
            "\"repeat\":%u,\"startup\":%s}\n",ull(elapsed),event_name(row.event),
            reason_name(row.reason),hand_name(row.hand),row.repeat,startup?"true":"false");
    }
    char age[32]="null";
    if(row.observed && row.now>=row.observed) std::snprintf(age,sizeof(age),"%llu",ull((row.now-row.observed)/ms));
    return std::snprintf(line,sizeof(line),
        "{\"qpc_ns\":\"%llu\",\"event\":\"%s\",\"reason\":\"%s\",\"side\":\"%s\","
        "\"seq\":\"%llu\",\"age_ms\":%s,\"origin_epoch\":\"%llu\",\"channel_epoch\":\"%llu\","
        "\"lease_generation\":\"%llu\",\"optical_epoch\":\"%llu\",\"repeat\":%u,\"startup\":%s}\n",
        ull(row.now),event_name(row.event),reason_name(row.reason),hand_name(row.hand),ull(row.sequence),age,
        ull(row.origin),ull(row.channel_epoch),ull(row.lease_generation),ull(row.optical_epoch),row.repeat,startup?"true":"false");
}
}
void Trace::record(TraceRow row) noexcept {
    if(!enabled_.load(std::memory_order_acquire)) return;
    const auto cap=mode_==TraceMode::Health?std::size_t{64}:capacity;
    if(mode_==TraceMode::Health){
        if(!allow_health(row)) return;
        row.sequence=row.observed=row.origin=row.channel_epoch=row.lease_generation=row.optical_epoch=0;
    }
    if(const std::unique_lock lock{guard_,std::try_to_lock};lock.owns_lock()){
        if(!enabled_.load(std::memory_order_acquire)) return;
        if(boot_event(row.event)){
            for(std::size_t i=0;i<boot_count_;++i){
                auto& prior=boot_[i];
                if(prior.event==row.event && prior.reason==row.reason && prior.hand==row.hand){
                    if(prior.repeat<0xffffffffu) ++prior.repeat;
                    return;
                }
            }
            if(boot_count_<boot_.size()){boot_[boot_count_++]=row;return;}
        }
        // Keep individual pose rejections if their source sequences differ;
        // state/IPC spam aggregates across a short interval.
        if(count_ && row.event!=Event::PoseRejected){
            auto& prev=rows_[(start_+count_-1)%cap];
            if(similar(prev,row)){
                row.repeat=prev.repeat==0xffffffffu?prev.repeat:prev.repeat+1;
                prev=row;
                return;
            }
        }
        rows_[(start_+count_)%cap]=row;
        if(count_<cap) ++count_;
        else {start_=(start_+1)%cap; dropped_.fetch_add(1,std::memory_order_relaxed);}
    } else dropped_.fetch_add(1,std::memory_order_relaxed);
}
void Trace::dump(char* out,std::uint32_t size) noexcept {
    if(!out || !size) return;
    const auto health=mode_==TraceMode::Health;
    const auto cap=health?std::size_t{64}:capacity;
    const auto limit=static_cast<std::size_t>(std::min(size,health?16384u:32768u));
    *out=0;
    const std::lock_guard lock{guard_};
    const bool enabled=enabled_.load(std::memory_order_acquire);
    std::size_t used=0, pinned=0, normal=0, bytes_left=limit>header_room?limit-header_room:0;
    char line[line_cap]{};
    const auto plan=[&](const TraceRow& row,bool startup) noexcept {
        const auto n=render(line,row,startup,health,created_qpc_ns_);
        if(n<=0 || n>=static_cast<int>(line_cap) || static_cast<std::size_t>(n)>bytes_left) return false;
        bytes_left-=static_cast<std::size_t>(n);return true;
    };
    if(enabled){
        while(pinned<boot_count_ && plan(boot_[pinned],true)) ++pinned;
        while(pinned==boot_count_ && normal<count_ && plan(rows_[(start_+count_-1-normal)%cap],false)) ++normal;
    }
    const auto append=[&](int n) noexcept {
        if(n<=0||n>=static_cast<int>(line_cap)||static_cast<std::size_t>(n)>=limit-used) return false;
        std::memcpy(out+used,line,static_cast<std::size_t>(n));used+=static_cast<std::size_t>(n);out[used]=0;return true;
    };
    const auto header=health?std::snprintf(line,sizeof(line),
        "{\"schema\":\"nyades-elbow-health/v1\",\"driver\":\"0.1.0-health\",\"openvr_sdk\":\"2.18.4\","
        "\"protocol\":1,\"provider_run\":\"%s\",\"enabled\":%s,\"kept\":%zu,"
        "\"startup\":%zu,\"omitted\":%zu,\"dropped\":\"%llu\"}\n",
        run_.data(),enabled?"true":"false",pinned+normal,pinned,(boot_count_-pinned)+(count_-normal),ull(dropped_.load(std::memory_order_relaxed)))
        :std::snprintf(line,sizeof(line),
        "{\"schema\":\"nyades-elbow-trace/v1\",\"driver\":\"0.1.0-qa\",\"openvr_sdk\":\"2.18.4\","
        "\"protocol\":1,\"clock\":\"qpc_ns\",\"provider_run\":\"%s\",\"created_utc_ms\":%llu,"
        "\"created_qpc_ns\":\"%llu\",\"enabled\":%s,\"kept\":%zu,"
        "\"startup\":%zu,\"omitted\":%zu,\"dropped\":\"%llu\"}\n",
        run_.data(),ull(created_utc_ms_),ull(created_qpc_ns_),enabled?"true":"false",pinned+normal,pinned,(boot_count_-pinned)+(count_-normal),ull(dropped_.load(std::memory_order_relaxed)));
    if(!append(header) || !enabled) return;
    for(std::size_t i=0;i<pinned;i++) if(!append(render(line,boot_[i],true,health,created_qpc_ns_))) return;
    for(std::size_t i=0;i<normal;i++) if(!append(render(line,rows_[(start_+count_-1-i)%cap],false,health,created_qpc_ns_))) return;
}
}
