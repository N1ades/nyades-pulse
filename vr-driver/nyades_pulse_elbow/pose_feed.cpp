
#include "pose_feed.hpp"
#include "win_local_channel.hpp"
#include <chrono>
#include <limits>
#include <string_view>
#include <utility>

namespace nyades::elbow::posev2 {
namespace {
using namespace win_channel;
#if !defined(NYADES_ELBOW_V2_OFFLINE_FIXTURE)
constexpr wchar_t production_prefix[]=L"\\\\.\\pipe\\Nyades.Pulse.Elbow.Pose.v2.Local.";
#endif
constexpr Tick connection_age=100*ms;
auto allowed(const std::wstring& name) -> bool {
#if defined(NYADES_ELBOW_V2_OFFLINE_FIXTURE)
    constexpr std::wstring_view lab=L"\\\\.\\pipe\\Nyades.Pulse.Elbow.Pose.v2.Ephemeral.";
    const std::wstring_view n{name};
    if(n.starts_with(lab) && n.size()>lab.size() && n.size()-lab.size()<=52){
        for(const auto w:n.substr(lab.size())){
            if(!((w>=L'a'&&w<=L'z') || (w>=L'A'&&w<=L'Z') || (w>=L'0'&&w<=L'9') || w==L'-'))return false;
        }
        return true;
    }
    // A harness build cannot open a normal player endpoint.
    return false;
#else
    DWORD owner{};
    return ProcessIdToSessionId(GetCurrentProcessId(),&owner) && owner &&
        name==std::wstring{production_prefix}+std::to_wstring(owner);
#endif
}
}
PoseFeed::PoseFeed(Policy policy) noexcept : policy_(std::move(policy)) {}
PoseFeed::~PoseFeed() noexcept {
    {
        const std::lock_guard lock{mutex_};
        quitting_=true;side_.reset();revoke_locked();
    }
    if(worker_.joinable())worker_.join();
    if(wake_)CloseHandle(wake_);
}
void PoseFeed::bump_authority_locked() noexcept {
    const auto old=authority_.load(std::memory_order_relaxed);
    if(old<std::numeric_limits<Tick>::max())authority_.store(old+1,std::memory_order_release);
}
void PoseFeed::revoke_locked() noexcept {
    current_.reset(); bump_authority_locked();
    if(selection_<std::numeric_limits<Tick>::max())++selection_;
    if(wake_)SetEvent(wake_);
    changed_.notify_one();
}
void PoseFeed::listen(Hand hand) noexcept {
    const std::lock_guard lock{mutex_};
    if(quitting_ || side_==hand || hand!=policy_.profile.side || !policy_.profile.mount_profile ||
       !policy_.peer || selection_==std::numeric_limits<Tick>::max())return;
    if(!wake_)wake_=CreateEventW(nullptr,TRUE,FALSE,nullptr);
    if(!wake_)return;
    if(!worker_.joinable()){
        try{worker_=std::thread([this]{run();});}
        catch(...){return;}
    }
    side_=hand;revoke_locked();
}
void PoseFeed::pause() noexcept {
    const std::lock_guard lock{mutex_};
    if(side_){side_.reset();revoke_locked();}
}
void PoseFeed::retire() noexcept {
    const std::lock_guard lock{mutex_};
    revoke_locked();
}
auto PoseFeed::valid(Tick now) const noexcept -> bool {
    return authority_epoch()!=std::numeric_limits<Tick>::max() && side_ && current_ &&
        now>=current_->updated &&
        now-current_->updated<connection_age && current_->lease.hand==*side_ &&
        current_->lease.universe!=0;
}
auto PoseFeed::active(const Lease& lease,Tick now) noexcept -> bool {
    const std::lock_guard lock{mutex_};
    return valid(now) && current_->lease==lease;
}
auto PoseFeed::poll() noexcept -> Packet {
    const std::lock_guard lock{mutex_};
    if(!valid(diag::qpc_now()))return {};
    auto& p=*current_;
    // Profile and executable identity were verified by the independently
    // enrolled receiver, not asserted by a diagnostic/preview frame.
    Packet r{{p.lease,Claim::VerifiedHardware,true,true,true,true,true},
             !std::exchange(p.offered_arm,true),false,std::exchange(p.next,std::nullopt),{},authority_epoch()};
    return r;
}
void PoseFeed::arm_accepted(const Lease& lease,Tick at) noexcept {
    const std::lock_guard lock{mutex_};
    if(!valid(at) || current_->lease!=lease || !current_->offered_arm || current_->accepted)return;
    current_->accepted=at;
    changed_.notify_one();
}
auto PoseFeed::receive_arm(Tick selection,const Message& r) noexcept -> bool {
    const std::lock_guard lock{mutex_};
    if(quitting_ || !side_ || selection!=selection_ || r.kind!=Kind::Arm ||
       r.lease.hand!=*side_ || r.lease.generation<=last_generation_ || current_)return false;
    last_generation_=r.lease.generation; // Consumed even if Valve refuses it.
    current_=Active{r.lease,r.emitted,0,false,{}}; bump_authority_locked();
    return true;
}
auto PoseFeed::wait_accepted(Tick selection) noexcept -> Tick {
    std::unique_lock lock{mutex_};
    const auto done=[this,selection]{return quitting_ || selection!=selection_ || !current_ || current_->accepted;};
    if(!changed_.wait_for(lock,std::chrono::milliseconds(90),done) ||
       quitting_ || selection!=selection_ || !current_)return 0;
    return current_->accepted;
}
auto PoseFeed::receive_pose(Tick selection,const Message& r) noexcept -> bool {
    const std::lock_guard lock{mutex_};
    if(quitting_ || selection!=selection_ || !current_ || !current_->accepted || !r.next ||
       current_->lease!=r.lease || r.kind!=Kind::Pose || r.emitted<=current_->updated)return false;
    current_->next=r.next;
    current_->updated=r.emitted;
    return true;
}
void PoseFeed::disconnected(Tick selection) noexcept {
    const std::lock_guard lock{mutex_};
    if(selection==selection_ && current_){current_.reset();bump_authority_locked();}
}
void PoseFeed::run() noexcept {
    try{
        if(!allowed(policy_.name))return;
        Verifier verifier{policy_.key,policy_.profile};
        Local sd{descriptor()};
        if(!verifier.provisioned() || !sd.value)return;
        SECURITY_ATTRIBUTES sa{sizeof(sa),sd.value,FALSE};
        Tick channel{};
        for(;;){
            Tick selected{};
            std::optional<Hand> side;
            {
                const std::lock_guard lock{mutex_};
                if(quitting_ || selection_==std::numeric_limits<Tick>::max())return;
                side=side_;selected=selection_;ResetEvent(wake_);
            }
            if(!side){ WaitForSingleObject(wake_,INFINITE);continue; }
            {
                Handle pipe{CreateNamedPipeW(policy_.name.c_str(),
                    PIPE_ACCESS_DUPLEX|FILE_FLAG_FIRST_PIPE_INSTANCE|FILE_FLAG_OVERLAPPED,
                    PIPE_TYPE_MESSAGE|PIPE_READMODE_MESSAGE|PIPE_WAIT|PIPE_REJECT_REMOTE_CLIENTS,
                    1,512,512,125,&sa)};
                if(!pipe){WaitForSingleObject(wake_,125);continue;}
                if(!perform(pipe.value,wake_,Operation::Connect,{},INFINITE))continue;
                if(channel==std::numeric_limits<Tick>::max())return;
                ++channel;
                const auto peer=[this,&pipe](){return peer_on_this_logon(pipe.value,policy_.peer,policy_.peer_context);};
                if(!peer()){WaitForSingleObject(wake_,8);continue;}
                auto challenge=verifier.begin(*side,channel,diag::qpc_now());
                Wire bytes{};
                if(challenge && perform(pipe.value,wake_,Operation::Write,*challenge,100) &&
                   perform(pipe.value,wake_,Operation::Read,bytes,150) && peer()){
                    const auto arm=verifier.accept(bytes,diag::qpc_now());
                    if(arm && receive_arm(selected,*arm)){
                        const auto t=wait_accepted(selected);
                        auto ack=verifier.acknowledge(arm->lease,t,arm->universe);
                        if(ack && peer() && perform(pipe.value,wake_,Operation::Write,*ack,100)){
                            while(perform(pipe.value,wake_,Operation::Read,bytes,175) && peer()){
                                const auto r=verifier.accept(bytes,diag::qpc_now());
                                if(!r || r->kind==Kind::Stop || !receive_pose(selected,*r))break;
                            }
                        }
                    }
                }
                verifier.retire();
                disconnected(selected);
            }
            // Avoid an invalid-peer or teardown loop busy-spinning the VR host.
            WaitForSingleObject(wake_,8);
        }
    } catch(...) {
        const std::lock_guard lock{mutex_};
        current_.reset();bump_authority_locked();
    }
}
}
