#include "pipe.hpp"
#include <chrono>
#include <string_view>
#include <utility>
namespace nyades::reference {
namespace {
using namespace elbow::win_channel;
using elbow::diag::qpc_now;
auto allowed(const std::wstring& name_) ->bool {
    std::wstring prefix;
#if defined(NYADES_FOREARM_OUTPUT) && defined(NYADES_REF_OFFLINE_FIXTURE)
    prefix=L"\\\\.\\pipe\\Nyades.Pulse.Forearm.v3.Offline.";
#elif defined(NYADES_FOREARM_OUTPUT)
    DWORD owner{}; if(!ProcessIdToSessionId(GetCurrentProcessId(),&owner) || !owner)return false;
    prefix=L"\\\\.\\pipe\\Nyades.Pulse.Forearm.v3.Local."+std::to_wstring(owner)+L".";
#elif defined(NYADES_FOREARM_BOOTSTRAP) && defined(NYADES_REF_OFFLINE_FIXTURE)
    prefix=L"\\\\.\\pipe\\Nyades.Pulse.ForearmBootstrap.v3.Offline.";
#elif defined(NYADES_FOREARM_BOOTSTRAP)
    DWORD owner{}; if(!ProcessIdToSessionId(GetCurrentProcessId(),&owner) || !owner)return false;
    prefix=L"\\\\.\\pipe\\Nyades.Pulse.ForearmBootstrap.v3.Local."+std::to_wstring(owner)+L".";
#elif defined(NYADES_REF_OFFLINE_FIXTURE)
    prefix=L"\\\\.\\pipe\\Nyades.Pulse.Reference.Probe.Offline.";
#else
    DWORD owner{}; if(!ProcessIdToSessionId(GetCurrentProcessId(),&owner) || !owner)return false;
    prefix=L"\\\\.\\pipe\\Nyades.Pulse.Reference.Probe.Local."+std::to_wstring(owner)+L".";
#endif
    const auto suffix=std::wstring_view{name_}.substr(std::min(name_.size(),prefix.size()));
    return name_.starts_with(prefix) && suffix.size()==32 &&
        std::all_of(suffix.begin(),suffix.end(),[](auto n){return (n>=L'0' && n<=L'9') || (n>=L'a' && n<=L'f');});
}
}
LocalFeed::LocalFeed(LocalPolicy p) noexcept :policy_(std::move(p)){}
LocalFeed::~LocalFeed() noexcept {
    {
        const std::lock_guard lock{m_};
        quitting_=true;listening_=false;revoke();
    }
    if(worker_.joinable())worker_.join();
    if(wake_)CloseHandle(wake_);
}
void LocalFeed::revoke() noexcept {
    active_.reset();
    if(selection_<UINT64_MAX)++selection_;
    const auto old=version();
    if(old<UINT64_MAX)authority_.store(old+1,std::memory_order_release);
    if(wake_)SetEvent(wake_);
    changed_.notify_one();
}
void LocalFeed::listen() noexcept {
    const std::lock_guard lock{m_};
    if(quitting_ || listening_ || version()>=UINT64_MAX-1 || !policy_.peer || !policy_.game_closed)return;
    if(!wake_)wake_=CreateEventW(nullptr,TRUE,FALSE,nullptr);
    if(!wake_)return;
    if(!worker_.joinable()){
        try{worker_=std::thread([this]{work();});}
        catch(...){return;}
    }
    listening_=true;revoke();
}
void LocalFeed::suspend() noexcept {
    const std::lock_guard lock{m_};
    if(listening_){listening_=false;revoke();}
}
auto LocalFeed::alive(Tick now) const noexcept ->bool {
    return listening_ && !quitting_ && active_ && version()<UINT64_MAX &&
        relative_now(now,active_->updated,100*ms);
}
auto LocalFeed::active(const Id& id,Tick now) noexcept ->bool {
    const std::lock_guard lock{m_};return alive(now) && active_->arm.id==id;
}
auto LocalFeed::poll() noexcept ->Packet {
    const std::lock_guard lock{m_};
    if(!alive(qpc_now()))return {};
    auto& a=*active_;
    return {std::exchange(a.offered,true)?std::nullopt:std::optional{a.arm},std::exchange(a.next,std::nullopt),version()};
}
void LocalFeed::accept(const Id& id,Tick at) noexcept {
    const std::lock_guard lock{m_};
    if(alive(at) && active_->arm.id==id && active_->offered && !active_->accepted){
        active_->accepted=at;changed_.notify_one();
    }
}
void LocalFeed::submitted(const Submission& r) noexcept {
    const std::lock_guard lock{m_};
    if(alive(r.at) && active_->arm.id==r.id && active_->accepted && !active_->submission){
        active_->submission=r;changed_.notify_one();
    }
}
void LocalFeed::disconnect(std::uint64_t selected) noexcept {
    const std::lock_guard lock{m_};
    if(selected==selection_ && active_)revoke();
}
void LocalFeed::work() noexcept {
    try{
        wire::Verifier verifier{policy_.key,policy_.side,policy_.reference};
        Local sd{descriptor()};
        if(!allowed(policy_.pipe) || !sd.value || !verifier.ready())return;
        SECURITY_ATTRIBUTES sa{sizeof(sa),sd.value,FALSE};
        for(;;){
            Tick selected{};
            bool listening{};
            {
                const std::lock_guard lock{m_};
                if(quitting_ || selection_==UINT64_MAX || version()>=UINT64_MAX-1)return;
                selected=selection_;listening=listening_;ResetEvent(wake_);
            }
            if(!listening){WaitForSingleObject(wake_,INFINITE);continue;}
            {
                Handle pipe{CreateNamedPipeW(policy_.pipe.c_str(),PIPE_ACCESS_DUPLEX|FILE_FLAG_FIRST_PIPE_INSTANCE|FILE_FLAG_OVERLAPPED,
                    PIPE_TYPE_MESSAGE|PIPE_READMODE_MESSAGE|PIPE_WAIT|PIPE_REJECT_REMOTE_CLIENTS,1,512,512,125,&sa)};
                if(!pipe){WaitForSingleObject(wake_,40);continue;}
                if(!perform(pipe.value,wake_,Operation::Connect,{},INFINITE))continue;
                const auto peer=[this,&pipe](){return policy_.game_closed() && peer_on_this_logon(pipe.value,policy_.peer,policy_.context);};
                if(!peer()){WaitForSingleObject(wake_,12);continue;}
                auto challenge=verifier.begin(qpc_now());
                wire::Bytes raw{};
                if(challenge && perform(pipe.value,wake_,Operation::Write,*challenge,100) &&
                   perform(pipe.value,wake_,Operation::Read,raw,125) && peer()){
                    const auto arm=verifier.accept(raw,qpc_now());
                    std::optional<wire::Ack> ack;
                    if(arm && arm->kind==wire::Kind::Arm){
                        std::unique_lock lock{m_};
                        const auto& id=arm->arm.id;
                        if(listening_ && selected==selection_ && !active_ && id.generation>consumed_generation_ && version()<UINT64_MAX-1){
                            consumed_generation_=id.generation;
                            active_=Active{arm->arm,arm->arm.requested,0,false,{},{}};
                            authority_.store(version()+1,std::memory_order_release);
                            const auto done=[this,selected]{return quitting_ || selection_!=selected || !active_ || active_->accepted;};
                            if(changed_.wait_for(lock,std::chrono::milliseconds(80),done) &&
                               listening_ && !quitting_ && selection_==selected && active_)
                                ack=verifier.acknowledge(id,active_->accepted);
                        }
                    }
                    if(ack && peer() && perform(pipe.value,wake_,Operation::Write,*ack,100)){
                        while(perform(pipe.value,wake_,Operation::Read,raw,90) && peer()){
                            const auto m=verifier.accept(raw,qpc_now());
                            if(!m || m->kind!=wire::Kind::PhysicalUpperArmProbe || !m->next)break;
                            std::optional<wire::Receipt> receipt;
                            {
                                std::unique_lock lock{m_};
                                if(!listening_ || selection_!=selected || !active_ || !active_->accepted ||
                                   active_->arm.id!=m->arm.id || active_->updated>=m->arm.requested)break;
                                active_->next=m->next;active_->updated=m->arm.requested;
                                const auto done=[this,selected]{return quitting_ || selection_!=selected ||
                                    !active_ || active_->submission;};
                                if(changed_.wait_for(lock,std::chrono::milliseconds(48),done) && !quitting_ &&
                                   selection_==selected && active_ && active_->submission &&
                                   active_->submission->pose.sequence==m->next->sequence)
                                   receipt=verifier.receipt(*std::exchange(active_->submission,std::nullopt));
                            }
                            if(!receipt || !peer() || !perform(pipe.value,wake_,Operation::Write,*receipt,25))break;
                        }
                    }
                }
                verifier.retire();disconnect(selected);
            }
            WaitForSingleObject(wake_,12);
        }
    } catch(...) {
        const std::lock_guard lock{m_};listening_=false;revoke();
    }
}
}
