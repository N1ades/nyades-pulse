#include "diagnostic_pipe.hpp"
#include "win_local_channel.hpp"
#include <limits>
#include <utility>
namespace nyades::elbow::diag {
namespace {
constexpr wchar_t prefix[]=L"\\\\.\\pipe\\Nyades.Pulse.Elbow.Diagnostic.v1.";
using namespace win_channel;
auto local_policy(const std::wstring& name) noexcept -> bool {
    const std::wstring_view n{name}, p{prefix};
    if(!n.starts_with(p) || n.size()<=p.size() || n.size()>130) return false;
    for(const wchar_t c:n.substr(p.size())) {
        if(!((c>=L'0'&&c<=L'9') || (c>=L'A'&&c<=L'Z') || (c>=L'a'&&c<=L'z') || c==L'.' || c==L'-')) return false;
    }
    return true;
}
auto peer_on_this_logon(const PipePolicy& policy,HANDLE pipe) noexcept -> bool {
    return win_channel::peer_on_this_logon(pipe,policy.peer,policy.peer_context);
}
}
Pipe::Pipe(PipePolicy policy) noexcept : policy_(std::move(policy)) {}
Pipe::~Pipe() noexcept {
    {
        const std::lock_guard lock{mutex_};
        quitting_=true; current_.reset();
        if(wake_) SetEvent(wake_);
    }
    if(worker_.joinable()) worker_.join();
    if(wake_) CloseHandle(wake_);
}
void Pipe::listen(Hand hand) noexcept {
    const std::lock_guard lock{mutex_};
    if(quitting_ || side_==hand || (hand!=Hand::Left && hand!=Hand::Right) ||
       !policy_.peer || !local_policy(policy_.name) || selection_==std::numeric_limits<std::uint64_t>::max()) return;
    if(!wake_) wake_=CreateEventW(nullptr,TRUE,FALSE,nullptr);
    if(!wake_) return;
    if(!worker_.joinable()){
        try { worker_=std::thread([this]{run();}); }
        catch(...) {return;}
    }
    ++selection_; side_=hand; current_.reset(); SetEvent(wake_);
}
void Pipe::pause() noexcept {
    const std::lock_guard lock{mutex_};
    if(!side_) return;
    side_.reset(); current_.reset();
    if(selection_<std::numeric_limits<std::uint64_t>::max()) ++selection_;
    if(wake_) SetEvent(wake_);
}
auto Pipe::latest() noexcept -> std::optional<Report> {
    const std::lock_guard lock{mutex_};
    const auto now=qpc_now();
    if(current_ && (now<current_->observed || now-current_->observed>=125*ms)) current_.reset();
    return current_;
}
void Pipe::put(std::uint64_t selected,std::optional<Report> report) noexcept {
    const std::lock_guard lock{mutex_};
    if(!quitting_ && side_ && selected==selection_) current_=report;
}
void Pipe::audit(PipeEvent event,std::uint64_t selected,Tick channel,std::optional<Hand> hand,const Report* report) noexcept {
    if(!policy_.audit) return;
    const std::lock_guard lock{mutex_};
    if(selected && (quitting_ || !side_ || selected!=selection_)) return;
    const auto r=report?*report:Report{};
    policy_.audit(policy_.audit_context,PipeAudit{event,qpc_now(),r.sequence,r.observed,r.optical_epoch,channel,hand});
}
void Pipe::run() noexcept {
    try {
        Verifier verifier{policy_.key};
        Local sd{descriptor()};
        if(!verifier.provisioned() || !sd.value){audit(PipeEvent::NoAccess);return;}
        SECURITY_ATTRIBUTES sa{sizeof(sa),sd.value,FALSE};
        Tick channel=0;
        for(;;){
            std::optional<Hand> side;
            std::uint64_t selected;
            {
                const std::lock_guard lock{mutex_};
                if(quitting_) return;
                side=side_;selected=selection_;
                ResetEvent(wake_);
            }
            if(!side) { WaitForSingleObject(wake_,INFINITE); continue; }
            {
                Handle pipe{CreateNamedPipeW(policy_.name.c_str(),
                    PIPE_ACCESS_DUPLEX|FILE_FLAG_FIRST_PIPE_INSTANCE|FILE_FLAG_OVERLAPPED,
                    PIPE_TYPE_MESSAGE|PIPE_READMODE_MESSAGE|PIPE_WAIT|PIPE_REJECT_REMOTE_CLIENTS,
                    1,256,256,125,&sa)};
                if(!pipe){ audit(PipeEvent::NoAccess); WaitForSingleObject(wake_,125); continue; }
                if(!perform(pipe.value,wake_,Operation::Connect,{},INFINITE)) continue;
                if(channel==std::numeric_limits<Tick>::max()) return;
                ++channel;
                if(peer_on_this_logon(policy_,pipe.value)){
                    audit(PipeEvent::ClientVerified,selected,channel,side);
                    if(auto challenge=verifier.begin(*side,qpc_now());
                        challenge && perform(pipe.value,wake_,Operation::Write,*challenge,175)){
                        audit(PipeEvent::Connected,selected,channel,side);
                        Wire data{};
                        while(perform(pipe.value,wake_,Operation::Read,data,175)){
                            if(!peer_on_this_logon(policy_,pipe.value)) {audit(PipeEvent::PeerRejected,selected,channel,side);break;}
                            const auto report=verifier.accept(data,qpc_now());
                            if(!report){audit(PipeEvent::FrameRejected,selected,channel,side);break;}
                            if(report->kind==Kind::Stop) {audit(PipeEvent::Stopped,selected,channel,side,&*report);break;}
                            put(selected,*report);audit(PipeEvent::Fresh,selected,channel,side,&*report);
                        }
                    }
                    verifier.retire();
                    put(selected,std::nullopt);
                    audit(PipeEvent::Closed,selected,channel,side);
                } else audit(PipeEvent::PeerRejected,selected,channel,side);
            }
            // Prevent a connect/drop loop from spinning inside a VR host process.
            WaitForSingleObject(wake_,8);
        }
    } catch(...) {
        audit(PipeEvent::NoAccess);
        const std::lock_guard lock{mutex_};
        current_.reset();
    }
}
}
