
#include "../pose_wire.hpp"
#include <algorithm>
#include <bit>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <limits>
using namespace nyades::elbow;
using namespace nyades::elbow::posev2;
namespace {
int count{};
void check(bool v,const char* why) { ++count; if(!v){std::fprintf(stderr,"FAIL %d %s\n",count,why);std::exit(2);} }
struct Key {
    BCRYPT_ALG_HANDLE alg{};
    BCRYPT_KEY_HANDLE key{};
    PublicKey pub{};
    Key() {
        ULONG n{};
        check(BCryptOpenAlgorithmProvider(&alg,BCRYPT_ECDSA_P256_ALGORITHM,nullptr,0)==0 &&
              BCryptGenerateKeyPair(alg,&key,256,0)==0 && BCryptFinalizeKeyPair(key,0)==0 &&
              BCryptExportKey(key,nullptr,BCRYPT_ECCPUBLIC_BLOB,pub.data(),
                              static_cast<ULONG>(pub.size()),&n,0)==0 && n==pub.size(),"fixture key CNG");
    }
    ~Key(){if(key)BCryptDestroyKey(key);if(alg)BCryptCloseAlgorithmProvider(alg,0);}
    void sign(Wire& w) const {
        std::array<Byte,32> hash{};ULONG n{};
        check(diag::sha256(std::span<const Byte>{w}.first<body_size>(),hash) &&
              BCryptSignHash(key,nullptr,hash.data(),static_cast<ULONG>(hash.size()),w.data()+body_size,
                             signature_size,&n,0)==0 && n==signature_size,"fixture sign");
    }
};
template<class B> void le(B& b,std::size_t o,Tick n) {
    for(std::size_t i=0;i<8;++i)b[o+i]=static_cast<Byte>(n>>(i*8));
}
template<class B> auto read(const B& b,std::size_t o) {
    Tick n{};for(std::size_t i=0;i<8;++i)n|=static_cast<Tick>(b[o+i])<<(i*8);return n;
}
constexpr Tick t=1000*ms;
Wire body(const Challenge& c,Hand h,Kind k,Tick seq,Tick emit) {
    Wire w{'N','Y','E','2',2,static_cast<Byte>(k),static_cast<Byte>(h),static_cast<Byte>(k==Kind::Pose)};
    std::copy(c.begin()+8,c.end(),w.begin()+8);
    le(w,40,seq);le(w,48,emit);le(w,56,11);le(w,64,12);le(w,72,13);le(w,80,14);
    le(w,88,15);le(w,96,16);le(w,248,17);
    if(k==Kind::Pose) {
        le(w,104,emit-2*ms);le(w,112,emit-2*ms);
        le(w,120,emit-8*ms);le(w,128,emit-7*ms);le(w,136,emit-3*ms);
        const auto sign=h==Hand::Left ? -1. : 1.;
        const std::array<double,13> x{sign*.28,1.38,-.16,0.,std::sin(.1),0.,std::cos(.1),0.,1.64,0.,sign*.40,1.30,-.25};
        for(std::size_t i=0;i<x.size();++i)le(w,144+8*i,std::bit_cast<Tick>(x[i]));
    }
    return w;
}
struct Session {
    Verifier ver;
    Challenge c{};
    Hand hand{};
    Lease lease;
    Session(const Key& key,Hand h,bool arm=true) : ver(key.pub,{h,16}),hand(h) {
        const auto proof=ver.begin(h,7,t);
        check(proof.has_value(),"v2 receiver issues a versioned pinned challenge");
        c=*proof;
        check(c[0]=='N' && c[1]=='Y' && c[2]=='P' && c[3]=='2' && c[4]==2 &&
              c[5]==static_cast<Byte>(h) && !c[6] && !c[7],"v2 version and side");
        if(arm){
            auto a=body(c,h,Kind::Arm,1,t+ms);key.sign(a);
            const auto v=ver.accept(a,t+2*ms);
            check(v && v->kind==Kind::Arm && !v->next && v->universe==17,"signed Arm without pose");
            lease=v->lease;
        }
    }
    void ack() {
        const auto a=ver.acknowledge(lease,t+3*ms,17);
        check(a && a->at(0)=='N' && a->at(3)=='2' && a->at(4)==2 && a->at(5)==1 &&
              a->at(6)==static_cast<Byte>(hand) && !a->at(7) &&
              std::equal(c.begin()+8,c.end(),a->begin()+8) &&
              read(*a,40)==11 && read(*a,48)==t+3*ms && read(*a,56)==17,"authenticated native ACK");
    }
};
}
int main() {
    Key key,wrong;
    for(const auto side:{Hand::Left,Hand::Right}) {
        for(int variant=0;variant<24;++variant) {
            Session s{key,side};
            if(variant!=1) s.ack();
            auto w=body(s.c,side,Kind::Pose,2,t+20*ms);
            Tick receive=t+21*ms;
            switch(variant){
                case 0: break;
                case 1: break; // No ACK, even with a valid signature.
                case 2: w[0]='X';break;
                case 3: w[4]=1;break;
                case 4: w[5]=77;break;
                case 5: w[6]=static_cast<Byte>(side==Hand::Left?Hand::Right:Hand::Left);break;
                case 6: w[7]=0;break;
                case 7: w[8]^=0x40;break;
                case 8: le(w,40,1);break;
                case 9: le(w,48,receive+1);break;
                case 10: receive=t+120*ms;break;
                case 11: le(w,56,13);break;
                case 12: le(w,64,14);break;
                case 13: le(w,72,11);break;
                case 14: le(w,80,88);break;
                case 15: le(w,88,99);break;
                case 16: le(w,96,0);break;
                case 17: le(w,104,t+22*ms);break;
                case 18: le(w,120,t);break;
                case 19: le(w,144,std::bit_cast<Tick>(std::numeric_limits<double>::quiet_NaN()));break;
                case 20: le(w,248,18);break;
                case 21: case 22: case 23: break;
                default:break;
            }
            (variant==21?wrong:key).sign(w);
            if(variant==22)w.back()^=4;
            const auto v=s.ver.accept(std::span<const Byte>{w}.first(variant==23?319:320),receive);
            if(!variant) {
                check(v && v->next && v->kind==Kind::Pose && v->sequence==2 &&
                      v->next->raw_position_m[2]==-.16 && v->next->reference==Reference::UpperArmTracker,"fresh signed 6DoF");
                check(!s.ver.accept(w,receive+1),"reject duplicate and retire");
            } else {
                check(!v,"reject wrong domain, identity, time, capture or content");
                auto again=body(s.c,side,Kind::Pose,9,t+22*ms);key.sign(again);
                check(!s.ver.accept(again,t+23*ms),"bad message retires challenge");
            }
        }
        Session s{key,side};s.ack();
        auto stop=body(s.c,side,Kind::Stop,2,t+20*ms);key.sign(stop);
        const auto v=s.ver.accept(stop,t+21*ms);
        check(v && v->kind==Kind::Stop && !v->next,"signed Stop contains no pose");
        auto again=body(s.c,side,Kind::Pose,3,t+22*ms);key.sign(again);
        check(!s.ver.accept(again,t+23*ms),"no output after Stop");
        Session off{key,side,false};
        auto fake=body(off.c,side,Kind::Pose,2,t+20*ms);key.sign(fake);
        check(!off.ver.accept(fake,t+21*ms),"pose cannot arm tracker");
        const auto next=s.ver.begin(side,8,t+50*ms);
        check(next && *next!=s.c,"old challenge not reusable across reconnect");
    }
    std::printf("PASS Pose v2 signed challenge, ACK and strict schema: %d assertions\n",count);
}
