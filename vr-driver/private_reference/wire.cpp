#include "wire.hpp"
namespace nyades::reference::wire {
namespace {
constexpr auto domain(Scope k) noexcept ->Byte {return k==Scope::Forearm?'F':'Y';}
constexpr auto target(Scope k) noexcept ->Byte {return k==Scope::Forearm?2:1;}
constexpr Tick command_age=100*ms;
}
Key::Key() noexcept {if(BCryptOpenAlgorithmProvider(&alg_,BCRYPT_ECDSA_P256_ALGORITHM,nullptr,0)!=0)alg_=nullptr;}
Key::~Key() noexcept {if(key_)BCryptDestroyKey(key_);if(alg_)BCryptCloseAlgorithmProvider(alg_,0);}
auto Key::generate() noexcept ->bool {
    if(!alg_ || key_ || BCryptGenerateKeyPair(alg_,&key_,256,0)!=0)return false;
    if(BCryptFinalizeKeyPair(key_,0)==0)return true;
    BCryptDestroyKey(key_);key_=nullptr;return false;
}
auto Key::import(PublicKey b) noexcept ->bool {
    return alg_ && !key_ && BCryptImportKeyPair(alg_,nullptr,BCRYPT_ECCPUBLIC_BLOB,&key_,b.data(),static_cast<ULONG>(b.size()),0)==0;
}
auto Key::import(SecretKey& b) noexcept ->bool {
    return alg_ && !key_ && BCryptImportKeyPair(alg_,nullptr,BCRYPT_ECCPRIVATE_BLOB,&key_,b.data(),static_cast<ULONG>(b.size()),0)==0;
}
auto Key::public_blob() const noexcept ->std::optional<PublicKey> {
    PublicKey p{}; ULONG used{};
    if(!key_ || BCryptExportKey(key_,nullptr,BCRYPT_ECCPUBLIC_BLOB,p.data(),static_cast<ULONG>(p.size()),&used,0)!=0 ||
       used!=p.size())return {};
    return p;
}
auto Key::secret_blob(SecretKey& s) const noexcept ->bool {
    ULONG used{};
    return key_ && BCryptExportKey(key_,nullptr,BCRYPT_ECCPRIVATE_BLOB,s.data(),static_cast<ULONG>(s.size()),&used,0)==0 && used==s.size();
}
auto Key::sign(Bytes& b) const noexcept ->bool {
    Digest d{};ULONG n{};
    return key_ && elbow::diag::sha256(std::span<const Byte>{b}.first<body>(),d) &&
        BCryptSignHash(key_,nullptr,d.data(),static_cast<ULONG>(d.size()),b.data()+body,signature,&n,0)==0 && n==signature;
}
auto Key::verify(const Bytes& b) const noexcept ->bool {
    Digest d{};
    return key_ && elbow::diag::sha256(std::span<const Byte>{b}.first<body>(),d) &&
        BCryptVerifySignature(key_,nullptr,d.data(),static_cast<ULONG>(d.size()),const_cast<Byte*>(b.data()+body),signature,0)==0;
}
auto Key::attest(std::span<const Byte> b,std::span<Byte,64> signature_bytes) const noexcept ->bool {
    Digest d{};ULONG n{};
    return key_ && elbow::diag::sha256(b,d) &&
      BCryptSignHash(key_,nullptr,d.data(),static_cast<ULONG>(d.size()),signature_bytes.data(),64,&n,0)==0 && n==64;
}
auto Key::check_attestation(std::span<const Byte> b,std::span<const Byte,64> signature_bytes) const noexcept ->bool {
    Digest d{};
    return key_ && elbow::diag::sha256(b,d) &&
      BCryptVerifySignature(key_,nullptr,d.data(),static_cast<ULONG>(d.size()),const_cast<Byte*>(signature_bytes.data()),64,0)==0;
}
auto command(const Challenge& challenge,const Id& id,Kind kind,Tick seq,Tick emitted,
             std::optional<Captured> c) noexcept ->Bytes {
    Bytes b{};
    b[0]='N';b[1]=challenge[1];b[2]='R';b[3]='3';b[4]=3;
    b[5]=static_cast<Byte>(kind); b[6]=static_cast<Byte>(id.side); b[7]=challenge[6]; // probe only, never gameplay
    std::copy(challenge.begin()+8,challenge.end(),b.begin()+8);
    put(b,40,id.generation);put(b,48,id.universe);put(b,56,id.optical_generation);put(b,64,id.origin);
    std::copy(id.reference.begin(),id.reference.end(),b.begin()+72);
    put(b,104,seq);put(b,112,emitted);
    std::copy(id.capture_binding.begin(),id.capture_binding.end(),b.begin()+216);
    if(c && kind==Kind::PhysicalUpperArmProbe && c->id==id && c->sequence==seq && c->published==emitted){
        put(b,120,c->start);put(b,128,c->end);put(b,136,c->ref);put(b,160,c->q);put(b,192,c->head);
    }
    return b;
}
Verifier::Verifier(PublicKey key,Hand h,Digest r,Scope scope) noexcept :side_(h),scope_(scope),reference_(r) {(void)key_.import(key);}
void Verifier::retire() noexcept { id_.reset();challenge_.fill(0);first_=previous_=accepted_=sequence_=query_=0; }
auto Verifier::begin(Tick now) noexcept ->std::optional<Challenge> {
    retire();
    if(!ready() || !now)return {};
    Challenge next{'N',domain(scope_),'H','3',3,static_cast<Byte>(side_),target(scope_),0};
    if(BCryptGenRandom(nullptr,next.data()+8,32,BCRYPT_USE_SYSTEM_PREFERRED_RNG)!=0 ||
       std::all_of(next.begin()+8,next.end(),[](auto n){return n==0;}))return {};
    first_=now;challenge_=next;return next;
}
auto Verifier::accept(const Bytes& b,Tick now) noexcept ->std::optional<Message> {
    const auto fail=[this]() noexcept ->std::optional<Message>{retire();return {};};
    const std::array<Byte,5> protocol{'N',domain(scope_),'R','3',3};
    if(!first_ || !ready() || !std::equal(protocol.begin(),protocol.end(),b.begin()) ||
       b[6]!=static_cast<Byte>(side_) || b[7]!=target(scope_) ||
       !std::equal(challenge_.begin()+8,challenge_.end(),b.begin()+8) ||
       !std::equal(reference_.begin(),reference_.end(),b.begin()+72) ||
       !std::all_of(b.begin()+248,b.begin()+body,[](auto x){return x==0;}))return fail();
    const auto k=static_cast<Kind>(b[5]);
    Digest binding{};
    std::copy_n(b.begin()+216,binding.size(),binding.begin());
    const Id id{side_,num(b,40),num(b,48),num(b,56),num(b,64),reference_,binding};
    const auto seq=num(b,104),emitted=num(b,112);
    if(!id.generation || !id.universe || !id.optical_generation || !id.origin || !present(binding) ||
       emitted<first_ || emitted<=previous_ || !relative_now(now,emitted,command_age) ||
       sequence_==UINT64_MAX || seq!=sequence_+1)return fail();
    std::optional<Captured> frame;
    switch(k) {
        case Kind::Arm:
            if(id_ || seq!=1 || !std::all_of(b.begin()+120,b.begin()+216,[](auto x){return x==0;}))return fail();
            break;
        case Kind::Stop:
            if(!id_ || *id_!=id || !std::all_of(b.begin()+120,b.begin()+216,[](auto x){return x==0;}))return fail();
            break;
        case Kind::PhysicalUpperArmProbe: {
            if(!id_ || *id_!=id || !relative_now(now,accepted_,scope_==Scope::ForearmBootstrap ? 15000*ms : trial_span))return fail();
            const auto start=num(b,120),end=num(b,128);
            if(start<accepted_ || start<=query_ || end<start || end-start>max_query || end>emitted ||
               !relative_now(now,start,max_age))return fail();
            frame=Captured{id,seq,start,end,emitted,read<3>(b,136),read<4>(b,160),read<3>(b,192)};
        } break;
        default: return fail();
    }
    if(!key_.verify(b))return fail();
    if(k==Kind::Arm)id_=id;
    if(frame)query_=frame->start;
    sequence_=seq;previous_=emitted;
    if(k==Kind::Stop)retire();
    return Message{k,Arm{id,emitted},frame};
}
auto Verifier::acknowledge(const Id& id,Tick at) noexcept ->std::optional<Ack> {
    if(!id_ || *id_!=id || accepted_ || sequence_!=1 || !relative_now(at,previous_,command_age))return {};
    accepted_=at;
    Ack b{'N',domain(scope_),'K','3',3,static_cast<Byte>(side_),target(scope_),0};
    std::copy(challenge_.begin()+8,challenge_.end(),b.begin()+8);
    put(b,40,id.generation);put(b,48,at);put(b,56,id.universe);return b;
}
auto Verifier::receipt(const Submission& r) const noexcept ->std::optional<Receipt>{
    if(!id_ || *id_!=r.id || !accepted_ || sequence_<2 || r.pose.sequence!=sequence_ ||
       r.pose.captured!=query_ || !relative_now(r.at,r.pose.captured,max_age) ||
       r.at<previous_ || !unit(r.pose.q) || !(norm(r.pose.writer)<35.))return {};
    Receipt b{'N',domain(scope_),'U','3',3,static_cast<Byte>(side_),target(scope_),0};
    std::copy(challenge_.begin()+8,challenge_.end(),b.begin()+8);
    put(b,40,r.pose.sequence);put(b,48,r.pose.captured);put(b,56,r.at);put(b,64,r.id.universe);
    put(b,72,r.id.origin);put(b,80,r.pose.writer);put(b,104,r.pose.q);put(b,136,r.id.generation);
    std::copy(r.id.capture_binding.begin(),r.id.capture_binding.end(),b.begin()+144);
    return b;
}
}
