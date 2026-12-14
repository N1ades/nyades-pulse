
#include "pose_wire.hpp"
#include <algorithm>
#include <bit>
#include <cmath>

namespace nyades::elbow::posev2 {
namespace {
constexpr Tick message_age=100*ms;
constexpr std::array<Byte,5> magic{'N','Y','E','2',2};
auto good_side(Hand hand) noexcept { return hand==Hand::Left || hand==Hand::Right; }
auto u64(std::span<const Byte> b,std::size_t o) noexcept {
    Tick v{};
    for(std::size_t i=0;i<8;++i)v|=static_cast<Tick>(b[o+i])<<(i*8);
    return v;
}
template<std::size_t N> void le(std::array<Byte,N>& b,std::size_t o,Tick n) noexcept {
    for(std::size_t i=0;i<8;++i)b[o+i]=static_cast<Byte>(n>>(i*8));
}
template<std::size_t N>
auto finite(std::span<const Byte> b,std::size_t o,std::array<double,N>& out) noexcept -> bool {
    for(std::size_t i=0;i<N;++i){
        out[i]=std::bit_cast<double>(u64(b,o+8*i));
        if(!std::isfinite(out[i]))return false;
    }
    return true;
}
}
Verifier::Verifier(const PublicKey& key,Profile profile) noexcept : profile_(profile) {
    if(!good_side(profile.side) || !profile.mount_profile)return;
    auto pub=key;
    if(BCryptOpenAlgorithmProvider(&alg_,BCRYPT_ECDSA_P256_ALGORITHM,nullptr,0)!=0){
        alg_=nullptr;return;
    }
    if(BCryptImportKeyPair(alg_,nullptr,BCRYPT_ECCPUBLIC_BLOB,&key_,pub.data(),
                           static_cast<ULONG>(pub.size()),0)!=0)key_=nullptr;
}
Verifier::~Verifier() noexcept {
    if(key_)BCryptDestroyKey(key_);
    if(alg_)BCryptCloseAlgorithmProvider(alg_,0);
}
auto Verifier::provisioned() const noexcept -> bool { return key_!=nullptr; }
auto Verifier::begin(Hand hand,Tick channel,Tick now) noexcept -> std::optional<Challenge> {
    retire();
    if(!key_ || hand!=profile_.side || !channel || !now)return {};
    Challenge next{'N','Y','P','2',2,static_cast<Byte>(hand),0,0};
    if(BCryptGenRandom(nullptr,next.data()+8,32,BCRYPT_USE_SYSTEM_PREFERRED_RNG)!=0 ||
       std::all_of(next.begin()+8,next.end(),[](Byte b){return b==0;}))return {};
    challenge_=next;channel_=channel;began_=now;return next;
}
auto Verifier::accept(std::span<const Byte> b,Tick now) noexcept -> std::optional<Message> {
    const auto fail=[this]() noexcept -> std::optional<Message> {retire();return {};};
    if(!key_ || !began_ || now<began_ || b.size()!=Wire{}.size() ||
       !std::equal(magic.begin(),magic.end(),b.begin()) || b[6]!=static_cast<Byte>(profile_.side) ||
       !std::equal(challenge_.begin()+8,challenge_.end(),b.begin()+8))return fail();
    const auto kind=static_cast<Kind>(b[5]);
    if(kind!=Kind::Arm && kind!=Kind::Pose && kind!=Kind::Stop)return fail();
    const auto seq=u64(b,40), emitted=u64(b,48), universe=u64(b,248);
    const Lease lease{profile_.side,channel_,u64(b,56),u64(b,64),u64(b,72),u64(b,80),u64(b,88),u64(b,96),universe};
    if(!lease.generation || !lease.watch_session || !lease.watch_stream || !lease.optical_epoch ||
       !lease.origin_epoch || lease.mount_profile!=profile_.mount_profile || !universe ||
       !seq || seq<=sequence_ || emitted<began_ || emitted<=emitted_ || emitted>now ||
       now-emitted>=message_age ||
       (kind==Kind::Arm ? (lease_.has_value() || seq!=1) : (!lease_ || lease!=*lease_ || universe!=universe_)))return fail();
    std::optional<Frame> next;
    if(kind==Kind::Pose){
        Frame frame{lease,seq,u64(b,104),u64(b,112),u64(b,120),u64(b,128),u64(b,136),emitted,Reference::UpperArmTracker};
        if(b[7]!=1 || !arm_at_ || frame.imu_lower<arm_at_ || frame.imu_lower>frame.imu_upper ||
           frame.imu_upper>frame.packet_arrival || frame.packet_arrival>frame.fused ||
           frame.fused!=frame.optical || frame.fused>emitted ||
           !finite(b,144,frame.raw_position_m) || !finite(b,168,frame.raw_rotation_xyzw) ||
           !finite(b,200,frame.raw_head_m) || !finite(b,224,frame.raw_wrist_m))return fail();
        next=frame;
    } else if(b[7] || !std::all_of(b.begin()+104,b.begin()+248,[](Byte v){return !v;}))return fail();
    std::array<Byte,32> digest{};
    if(!diag::sha256(b.first<body_size>(),digest) ||
       BCryptVerifySignature(key_,nullptr,digest.data(),static_cast<ULONG>(digest.size()),
                             const_cast<Byte*>(b.data()+body_size),signature_size,0)!=0)return fail();
    if(kind==Kind::Arm){ lease_=lease;universe_=universe; }
    sequence_=seq;emitted_=emitted;
    const Message r{kind,lease,emitted,seq,universe,next};
    if(kind==Kind::Stop)retire();
    return r;
}
auto Verifier::acknowledge(const Lease& lease,Tick accepted_at,Tick universe) noexcept -> std::optional<Ack> {
    if(!lease_ || *lease_!=lease || arm_at_ || sequence_!=1 || universe_!=universe ||
       accepted_at<emitted_ || accepted_at-emitted_>=message_age)return {};
    arm_at_=accepted_at;
    Ack b{'N','Y','A','2',2,1,static_cast<Byte>(profile_.side),0};
    std::copy(challenge_.begin()+8,challenge_.end(),b.begin()+8);
    le(b,40,lease.generation);le(b,48,accepted_at);le(b,56,universe_);
    return b;
}
void Verifier::retire() noexcept {
    challenge_.fill(0);lease_.reset();channel_=began_=sequence_=emitted_=arm_at_=universe_=0;
}
}
