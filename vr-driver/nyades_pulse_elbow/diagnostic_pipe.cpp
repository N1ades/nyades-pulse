#include "diagnostic_pipe.hpp"
#include <sddl.h>
#include <limits>
#include <utility>
namespace nyades::elbow::diag {
namespace {
constexpr wchar_t prefix[]=L"\\\\.\\pipe\\Nyades.Pulse.Elbow.Diagnostic.v1.";
struct Handle {
    HANDLE value{};
    explicit Handle(HANDLE h=nullptr) : value(h) {}
    ~Handle() { if (*this) CloseHandle(value); }
    Handle(const Handle&)=delete;
    auto operator=(const Handle&)->Handle& = delete;
    explicit operator bool() const noexcept { return value && value!=INVALID_HANDLE_VALUE; }
};
struct Local {
    HLOCAL value{};
    ~Local(){ if(value) LocalFree(value); }
};
auto local_policy(const std::wstring& name) noexcept -> bool {
    const std::wstring_view n{name}, p{prefix};
    if(!n.starts_with(p) || n.size()<=p.size() || n.size()>130) return false;
    for(const wchar_t c:n.substr(p.size())) {
        if(!((c>=L'0'&&c<=L'9') || (c>=L'A'&&c<=L'Z') || (c>=L'a'&&c<=L'z') || c==L'.' || c==L'-')) return false;
    }
    return true;
}
auto descriptor() -> PSECURITY_DESCRIPTOR {
    HANDLE raw{};
    if(!OpenProcessToken(GetCurrentProcess(),TOKEN_QUERY,&raw)) return nullptr;
    Handle token{raw};
    alignas(TOKEN_GROUPS) std::array<Byte,512> information{};
    DWORD size{};
    if(!GetTokenInformation(token.value,TokenLogonSid,information.data(),static_cast<DWORD>(information.size()),&size)) return nullptr;
    const auto* groups=reinterpret_cast<const TOKEN_GROUPS*>(information.data());
    if(groups->GroupCount!=1 || (groups->Groups[0].Attributes&SE_GROUP_LOGON_ID)!=SE_GROUP_LOGON_ID ||
        !IsValidSid(groups->Groups[0].Sid)) return nullptr;
    LPWSTR sid_text{};
    if(!ConvertSidToStringSidW(groups->Groups[0].Sid,&sid_text)) return nullptr;
    Local sid_buffer{sid_text};
    // No EveryOne/admin group/remote access; only this logon. A caller in the
    // same logon must still pass the independent process verifier + signature.
    const std::wstring sddl=std::wstring{L"D:P(A;;GA;;;"}+sid_text+L")";
    PSECURITY_DESCRIPTOR sd{};
    if(!ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl.c_str(),SDDL_REVISION_1,&sd,nullptr)) return nullptr;
    return sd;
}
enum class Operation { Connect, Read, Write };
auto perform(HANDLE pipe,HANDLE stop,Operation op,std::span<Byte> bytes,DWORD timeout) noexcept -> bool {
    Handle event{CreateEventW(nullptr,TRUE,FALSE,nullptr)};
    if(!event) return false;
    OVERLAPPED operation{};operation.hEvent=event.value;
    DWORD size=static_cast<DWORD>(bytes.size()), moved=0;
    BOOL ok{};
    switch(op){
        case Operation::Connect: ok=ConnectNamedPipe(pipe,&operation); break;
        case Operation::Read: ok=ReadFile(pipe,bytes.data(),size,&moved,&operation); break;
        case Operation::Write: ok=WriteFile(pipe,bytes.data(),size,&moved,&operation); break;
    }
    if(!ok){
        const auto err=GetLastError();
        if(op==Operation::Connect && err==ERROR_PIPE_CONNECTED) return true;
        if(err!=ERROR_IO_PENDING) return false;
        const HANDLE waits[]{stop,event.value}; // Stop wins even if a packet also completed.
        if(WaitForMultipleObjects(2,waits,FALSE,timeout)!=WAIT_OBJECT_0+1){
            CancelIoEx(pipe,&operation);
            // Keep the stack and event alive until the operation really finishes.
            // Never runs on the provider's RunFrame thread.
            GetOverlappedResult(pipe,&operation,&moved,TRUE);
            return false;
        }
        if(!GetOverlappedResult(pipe,&operation,&moved,FALSE)) return false;
    }
    return op==Operation::Connect || moved==size;
}
auto peer_on_this_logon(const PipePolicy& policy,HANDLE pipe) noexcept -> bool {
    ULONG pid{};
    DWORD own_session{}, peer_session{};
    return policy.peer && GetNamedPipeClientProcessId(pipe,&pid) && pid!=0 &&
        ProcessIdToSessionId(GetCurrentProcessId(),&own_session) && ProcessIdToSessionId(pid,&peer_session) &&
        own_session==peer_session && policy.peer(policy.peer_context,pid);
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
