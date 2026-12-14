#include "../diagnostic_pipe.hpp"
#include <array>
#include <atomic>
#include <cstdio>
#include <cstdlib>
#include <algorithm>
using namespace nyades::elbow;
using namespace nyades::elbow::diag;
static unsigned assertions{};
#define CHECK(x) do { ++assertions; if(!(x)) {std::fprintf(stderr,"FAIL line %d: %s (%lu)\n",__LINE__,#x,GetLastError()); std::exit(2);} } while(false)

struct Signing {
    BCRYPT_ALG_HANDLE alg{};
    BCRYPT_KEY_HANDLE key{};
    PublicKey pub{};
    Signing() {
        CHECK(BCryptOpenAlgorithmProvider(&alg,BCRYPT_ECDSA_P256_ALGORITHM,nullptr,0)==0);
        CHECK(BCryptGenerateKeyPair(alg,&key,256,0)==0);
        CHECK(BCryptFinalizeKeyPair(key,0)==0);
        ULONG n{};
        CHECK(BCryptExportKey(key,nullptr,BCRYPT_ECCPUBLIC_BLOB,pub.data(),static_cast<ULONG>(pub.size()),&n,0)==0 && n==pub.size());
    }
    void sign(Wire& w) const {
        std::array<Byte,32> h{}; CHECK(sha256(std::span(w).first<body_size>(),h));
        ULONG n{};
        CHECK(BCryptSignHash(key,nullptr,h.data(),static_cast<ULONG>(h.size()),w.data()+body_size,signature_size,&n,0)==0 && n==signature_size);
    }
    ~Signing(){ BCryptDestroyKey(key); BCryptCloseAlgorithmProvider(alg,0); }
};
void put(Wire& w,std::size_t at,Tick x) {
    for(std::size_t i=0;i<8;i++) w[at+i]=static_cast<Byte>(x>>(8*i));
}
auto packet(const Signing& key,const Challenge& challenge,Kind flag,Byte hand,Tick seq)->Wire {
    Wire w{'N','Y','E','1',1,static_cast<Byte>(flag),hand,0};
    std::copy(challenge.begin()+8,challenge.end(),w.begin()+8);
    put(w,40,seq);put(w,48,qpc_now());put(w,56,flag==Kind::Stop?0:7);
    key.sign(w);
    return w;
}
struct Record { std::atomic_uint good{},bad{},disconnect{},peer_rejected{}; };
void status(void* context,const PipeAudit& e) noexcept {
    auto& r=*static_cast<Record*>(context);
    if(e.event==PipeEvent::Fresh) r.good.fetch_add(1);
    if(e.event==PipeEvent::FrameRejected) r.bad.fetch_add(1);
    if(e.event==PipeEvent::Closed) r.disconnect.fetch_add(1);
    if(e.event==PipeEvent::PeerRejected) r.peer_rejected.fetch_add(1);
}
template<class T> auto until(T f,DWORD ms=800) -> bool {
    const auto stop=GetTickCount64()+ms; do { if(f()) return true; Sleep(1); } while(GetTickCount64()<stop);
    return false;
}
auto connect(const std::wstring& name)->HANDLE {
    HANDLE p=INVALID_HANDLE_VALUE;
    CHECK(until([&]{
        p=CreateFileW(name.c_str(),FILE_READ_DATA|FILE_WRITE_DATA|FILE_READ_ATTRIBUTES|FILE_WRITE_ATTRIBUTES|SYNCHRONIZE,
                      0,nullptr,OPEN_EXISTING,SECURITY_SQOS_PRESENT|SECURITY_IDENTIFICATION,nullptr);
        return p!=INVALID_HANDLE_VALUE;
    }));
    DWORD mode=PIPE_READMODE_MESSAGE;
    CHECK(SetNamedPipeHandleState(p,&mode,nullptr,nullptr));
    return p;
}
auto challenge(HANDLE client)->Challenge {
    Challenge c{}; DWORD len{};
    CHECK(until([&]{ return PeekNamedPipe(client,nullptr,0,nullptr,&len,nullptr) && len>=c.size(); }));
    CHECK(ReadFile(client,c.data(),static_cast<DWORD>(c.size()),&len,nullptr) && len==c.size());
    return c;
}
void send(HANDLE c,const Wire& w) {
    DWORD n{}; CHECK(WriteFile(c,w.data(),static_cast<DWORD>(w.size()),&n,nullptr) && n==w.size());
}
int main() {
    Signing key,badkey;
    Record log;
    const auto name=L"\\\\.\\pipe\\Nyades.Pulse.Elbow.Diagnostic.v1.QA."+std::to_wstring(GetCurrentProcessId())+L".1";
    std::atomic<DWORD> expected=GetCurrentProcessId();
    Pipe server{PipePolicy{name,key.pub,&expected,[](void* p,DWORD pid) noexcept {
        return static_cast<std::atomic<DWORD>*>(p)->load()==pid;
    },&log,status}};
    CHECK(!server.latest());
    server.listen(Hand::Left);
    auto first=connect(name);
    auto a=challenge(first);
    send(first,packet(key,a,Kind::Ambiguous,1,1));
    CHECK(until([&]{ const auto got=server.latest(); return got && got->kind==Kind::Ambiguous && got->side==Hand::Left; }));
    const auto earlier=packet(key,a,Kind::DiagnosticOnly,1,2);
    send(first,earlier);
    CHECK(until([&]{return log.good.load()==2;}));
    CHECK(CloseHandle(first));
    CHECK(until([&]{return log.disconnect.load()==1 && !server.latest();}));

    auto next=connect(name);
    auto b=challenge(next); CHECK(a!=b);
    send(next,earlier);
    CHECK(until([&]{return log.bad.load()==1 && !server.latest();}));
    CHECK(CloseHandle(next));

    auto wrong=connect(name);
    auto c=challenge(wrong);
    send(wrong,packet(badkey,c,Kind::DiagnosticOnly,1,1));
    CHECK(until([&]{return log.bad.load()==2 && !server.latest();}));
    CHECK(CloseHandle(wrong));

    expected=0;
    auto intruder=connect(name);
    CHECK(until([&]{return log.peer_rejected.load()==1 && !server.latest();}));
    CHECK(CloseHandle(intruder));

    expected=GetCurrentProcessId();
    auto good=connect(name);
    auto d=challenge(good);
    send(good,packet(key,d,Kind::DiagnosticOnly,1,1));
    CHECK(until([&]{return log.good.load()==3 && server.latest().has_value();}));
    server.pause();
    CHECK(!server.latest());
    CHECK(CloseHandle(good));
    server.listen(Hand::Right);
    auto right=connect(name);
    auto e=challenge(right);
    CHECK(e!=d);
    send(right,packet(key,e,Kind::Stale,2,1));
    CHECK(until([&]{auto p=server.latest();return p && p->kind==Kind::Stale && p->side==Hand::Right;}));
    send(right,packet(key,e,Kind::Stop,0,2));
    CHECK(until([&]{return !server.latest();}));
    CHECK(CloseHandle(right));
    std::printf("PASS actual Windows pipe + signed local diagnostic reconnect: %u assertions, no pose output\n",assertions);
}
