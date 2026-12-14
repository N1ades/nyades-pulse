#include "../diagnostic_wire.hpp"
#include <algorithm>
#include <cstdio>
#include <cstdlib>
#include <limits>
using namespace nyades::elbow;
using namespace nyades::elbow::diag;
static unsigned assertions{};
#define CHECK(x) do { ++assertions; if(!(x)) {std::fprintf(stderr,"FAIL line %d: %s\n",__LINE__,#x); std::exit(2);} } while(false)

struct Signing {
    BCRYPT_ALG_HANDLE alg{};
    BCRYPT_KEY_HANDLE key{};
    PublicKey pub{};
    Signing() {
        CHECK(BCryptOpenAlgorithmProvider(&alg,BCRYPT_ECDSA_P256_ALGORITHM,nullptr,0)==0);
        CHECK(BCryptGenerateKeyPair(alg,&key,256,0)==0);
        CHECK(BCryptFinalizeKeyPair(key,0)==0);
        ULONG n{};
        CHECK(BCryptExportKey(key,nullptr,BCRYPT_ECCPUBLIC_BLOB,pub.data(),static_cast<ULONG>(pub.size()),&n,0)==0);
        CHECK(n==pub.size());
    }
    void sign(Wire& w) const {
        std::array<Byte,32> h{};
        CHECK(sha256(std::span(w).first<body_size>(),h));
        ULONG n{};
        CHECK(BCryptSignHash(key,nullptr,h.data(),static_cast<ULONG>(h.size()),w.data()+body_size,signature_size,&n,0)==0);
        CHECK(n==signature_size);
    }
    ~Signing(){ BCryptDestroyKey(key); BCryptCloseAlgorithmProvider(alg,0); }
};
void put(Wire& w,std::size_t at,Tick x) {
    for(std::size_t i=0;i<8;i++) w[at+i]=static_cast<Byte>(x>>(8*i));
}
auto packet(const Signing& key,const Challenge& challenge,Kind flag,Byte hand,Tick seq,Tick at,Tick e=7)->Wire {
    Wire w{'N','Y','E','1',1,static_cast<Byte>(flag),hand,0};
    std::copy(challenge.begin()+8,challenge.end(),w.begin()+8);
    put(w,40,seq);put(w,48,at);put(w,56,e);
    key.sign(w);
    return w;
}
int main() {
    Signing src, wrong;
    constexpr Tick now=1000*ms;
    CHECK(qpc_now()!=0);
    { Verifier v{src.pub}; CHECK(v.provisioned()); auto c=v.begin(Hand::Left,now); CHECK(c);
      auto w=packet(src,*c,Kind::DiagnosticOnly,1,1,now+1);
      const auto got=v.accept(w,now+2);CHECK(got && got->kind==Kind::DiagnosticOnly && got->side==Hand::Left && got->optical_epoch==7);
      CHECK(!v.accept(w,now+3)); auto never=v.accept(packet(src,*c,Kind::Waiting,1,2,now+3),now+3);CHECK(!never); }
    { Verifier v{src.pub}; auto c=v.begin(Hand::Right,now);CHECK(c);
      auto w=packet(src,*c,Kind::Ambiguous,2,1,now+1);
      CHECK(v.accept(w,now+2));v.retire();
      auto after=v.begin(Hand::Right,now+5);CHECK(after && *after!=*c);CHECK(!v.accept(w,now+6));
      const auto again=v.begin(Hand::Right,now+7); CHECK(again && *again!=*after);
      CHECK(v.accept(packet(src,*again,Kind::Stop,0,1,now+8,0),now+9));
      CHECK(!v.accept(packet(src,*again,Kind::Waiting,2,2,now+10),now+10)); }
    { Verifier v{PublicKey{}}; CHECK(!v.provisioned()); CHECK(!v.begin(Hand::Left,now)); }
    for(unsigned i=0;i<13;++i) {
        Verifier v{src.pub}; auto c=v.begin(Hand::Left,now);CHECK(c); auto w=packet(src,*c,Kind::Waiting,1,1,now+1);
        Tick receive=now+2;
        switch(i) {
            case 0:w[80]^=1;break;
            case 1:w=packet(wrong,*c,Kind::Waiting,1,1,now+1);break;
            case 2:w[5]=6;src.sign(w);break; // no "publish" opcode at all
            case 3:w[6]=2;src.sign(w);break;
            case 4:w[7]=1;src.sign(w);break;
            case 5:w[65]=1;src.sign(w);break;
            case 6:put(w,40,0);src.sign(w);break;
            case 7:receive=now+1+125*ms;break;
            case 8:put(w,48,now-1);src.sign(w);break;
            case 9:put(w,48,now+3);src.sign(w);break;
            case 10:w[4]=2;src.sign(w);break;
            case 11:w[8]^=1;src.sign(w);break;
            case 12:w=packet(src,*c,Kind::Stop,0,1,now+1,7);break;
        }
        CHECK(!v.accept(w,receive));
    }
    { Verifier v{src.pub}; auto c=v.begin(Hand::Left,now); CHECK(c); auto w=packet(src,*c,Kind::Waiting,1,1,now);
      CHECK(!v.accept(std::span(w).first<143>(),now+1)); }
    { Verifier v{src.pub}; auto c=v.begin(Hand::Left,now); CHECK(c); auto a=packet(src,*c,Kind::Stale,1,1,now+3);
      CHECK(v.accept(a,now+4)); auto b=packet(src,*c,Kind::DiagnosticOnly,1,2,now+2); CHECK(!v.accept(b,now+5)); }
    std::printf("PASS diagnostic P-256 challenge: %u assertions, no publisher opcode\n",assertions);
}
