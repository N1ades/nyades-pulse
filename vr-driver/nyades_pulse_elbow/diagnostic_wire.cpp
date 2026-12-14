#include "diagnostic_wire.hpp"
#include <algorithm>
#include <limits>
namespace nyades::elbow::diag {
namespace {
constexpr Tick max_age=125*ms; // Diagnostic status only, never a tracking pose TTL.
constexpr std::array<Byte,5> magic{'N','Y','E','1',1};
auto u64(std::span<const Byte> bytes,std::size_t offset) noexcept -> Tick {
    Tick v=0;
    for(std::size_t i=0;i<8;++i) v|=static_cast<Tick>(bytes[offset+i])<<(i*8);
    return v;
}
auto allowed(Kind kind) noexcept -> bool {
    switch(kind) {
        case Kind::Waiting: case Kind::Ambiguous: case Kind::DiagnosticOnly: case Kind::Stale: case Kind::Stop: return true;
    }
    return false;
}
}
auto qpc_now() noexcept -> Tick {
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
auto sha256(std::span<const Byte> bytes,std::span<Byte,32> out) noexcept -> bool {
    if(bytes.size()>std::numeric_limits<ULONG>::max()) return false;
    return BCryptHash(BCRYPT_SHA256_ALG_HANDLE,nullptr,0,const_cast<Byte*>(bytes.data()),
                      static_cast<ULONG>(bytes.size()),out.data(),static_cast<ULONG>(out.size()))==0;
}
Verifier::Verifier(const PublicKey& pub) noexcept {
    auto copied=pub;
    if(BCryptOpenAlgorithmProvider(&alg_,BCRYPT_ECDSA_P256_ALGORITHM,nullptr,0)!=0) {
        alg_=nullptr; return;
    }
    if(BCryptImportKeyPair(alg_,nullptr,BCRYPT_ECCPUBLIC_BLOB,&key_,copied.data(),
                           static_cast<ULONG>(copied.size()),0)!=0) key_=nullptr;
}
Verifier::~Verifier() noexcept {
    if(key_) BCryptDestroyKey(key_);
    if(alg_) BCryptCloseAlgorithmProvider(alg_,0);
}
auto Verifier::begin(Hand hand,Tick now) noexcept -> std::optional<Challenge> {
    retire();
    if(!key_ || !now || (hand!=Hand::Left && hand!=Hand::Right)) return {};
    Challenge next{'N','Y','C','1',1,0,0,0};
    if(BCryptGenRandom(nullptr,next.data()+8,32,BCRYPT_USE_SYSTEM_PREFERRED_RNG)!=0) return {};
    if(std::all_of(next.begin()+8,next.end(),[](Byte b){return b==0;})) return {};
    challenge_=next; hand_=hand; began_=now;
    return challenge_;
}
auto Verifier::accept(std::span<const Byte> bytes,Tick now) noexcept -> std::optional<Report> {
    const auto fail=[this]() noexcept -> std::optional<Report> {retire(); return {};};
    if(!key_ || !hand_ || bytes.size()!=Wire{}.size() || !now || now<began_
       || !std::equal(magic.begin(),magic.end(),bytes.begin()) || bytes[7]!=0
       || !std::equal(challenge_.begin()+8,challenge_.end(),bytes.begin()+8)
       || !std::all_of(bytes.begin()+64,bytes.begin()+80,[](Byte b){return b==0;})) return fail();
    const auto kind=static_cast<Kind>(bytes[5]);
    const auto sequence=u64(bytes,40), at=u64(bytes,48), epoch=u64(bytes,56);
    if(!allowed(kind) || sequence<=last_sequence_ || at<began_ || at<last_time_ || at>now || now-at>=max_age ||
       (kind==Kind::Stop && (bytes[6]!=0 || epoch!=0)) ||
       (kind!=Kind::Stop && bytes[6]!=static_cast<Byte>(*hand_)) ||
       (kind!=Kind::Stop && kind!=Kind::Waiting && !epoch)) return fail();
    std::array<Byte,32> digest{};
    if(!sha256(bytes.first<body_size>(),digest) ||
       BCryptVerifySignature(key_,nullptr,digest.data(),static_cast<ULONG>(digest.size()),const_cast<Byte*>(bytes.data()+body_size),
                             static_cast<ULONG>(signature_size),0)!=0) return fail();
    const Report result{kind,kind==Kind::Stop ? std::optional<Hand>{} : hand_,sequence,at,epoch};
    last_sequence_=sequence;
    last_time_=at;
    if(kind==Kind::Stop) retire();
    return result;
}
void Verifier::retire() noexcept {
    challenge_.fill(0); hand_.reset(); began_=last_sequence_=last_time_=0;
}
}
