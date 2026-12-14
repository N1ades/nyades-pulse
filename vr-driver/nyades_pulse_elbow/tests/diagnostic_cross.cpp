#include "../diagnostic_feed.hpp"
#include <atomic>
#include <cstdio>
#include <cstdlib>
#include <vector>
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
    void send_private_for_offline_fixture_only(HANDLE input) const {
        std::array<Byte,104> private_blob{};
        ULONG n{};
        CHECK(BCryptExportKey(key,nullptr,BCRYPT_ECCPRIVATE_BLOB,private_blob.data(),static_cast<ULONG>(private_blob.size()),&n,0)==0 && n==private_blob.size());
        DWORD written{};
        const BOOL okay=WriteFile(input,private_blob.data(),static_cast<DWORD>(private_blob.size()),&written,nullptr);
        SecureZeroMemory(private_blob.data(),private_blob.size());
        CHECK(okay && written==private_blob.size());
    }
    ~Signing(){ BCryptDestroyKey(key); BCryptCloseAlgorithmProvider(alg,0); }
};
struct Record { std::atomic_uint good{},stopped{},denied{},closed{}; std::atomic<DWORD> expected{}; };
void status(void* context,const PipeAudit& e) noexcept {
    auto& r=*static_cast<Record*>(context);
    if(e.event==PipeEvent::Fresh) r.good.fetch_add(1);
    if(e.event==PipeEvent::Stopped) r.stopped.fetch_add(1);
    if(e.event==PipeEvent::FrameRejected) r.denied.fetch_add(1);
    if(e.event==PipeEvent::Closed) r.closed.fetch_add(1);
}
template<class T> auto until(T f,DWORD ms=1500) -> bool {
    const auto stop=GetTickCount64()+ms; do { if(f()) return true; Sleep(1); } while(GetTickCount64()<stop);
    return false;
}
auto detached_fixture(const wchar_t* exe,const std::wstring& name,const wchar_t* status_name,
                      Hand side,Signing& signer,Record& log)->HANDLE {
    SECURITY_ATTRIBUTES inherit{sizeof(inherit),nullptr,TRUE};
    HANDLE read{},write{};
    CHECK(CreatePipe(&read,&write,&inherit,0));
    CHECK(SetHandleInformation(write,HANDLE_FLAG_INHERIT,0));
    const auto nul=CreateFileW(L"NUL",GENERIC_WRITE,FILE_SHARE_READ|FILE_SHARE_WRITE,&inherit,OPEN_EXISTING,0,nullptr);
    CHECK(nul!=INVALID_HANDLE_VALUE);
    SIZE_T size{};
    InitializeProcThreadAttributeList(nullptr,1,0,&size);
    CHECK(size>0);
    std::vector<std::byte> attrs(size);
    STARTUPINFOEXW si{};si.StartupInfo.cb=sizeof(si);si.StartupInfo.dwFlags=STARTF_USESTDHANDLES;
    si.StartupInfo.hStdInput=read;si.StartupInfo.hStdOutput=nul;si.StartupInfo.hStdError=nul;
    si.lpAttributeList=reinterpret_cast<PPROC_THREAD_ATTRIBUTE_LIST>(attrs.data());
    CHECK(InitializeProcThreadAttributeList(si.lpAttributeList,1,0,&size));
    HANDLE allowed[]{read,nul};
    CHECK(UpdateProcThreadAttribute(si.lpAttributeList,0,PROC_THREAD_ATTRIBUTE_HANDLE_LIST,allowed,sizeof(allowed),nullptr,nullptr));
    auto args=L"\""+std::wstring{exe}+L"\" \""+name+L"\" "+status_name+
              (side==Hand::Left?L" left 100":L" right 100");
    PROCESS_INFORMATION process{};
    CHECK(CreateProcessW(exe,args.data(),nullptr,nullptr,TRUE,EXTENDED_STARTUPINFO_PRESENT|CREATE_NO_WINDOW,nullptr,nullptr,&si.StartupInfo,&process));
    DeleteProcThreadAttributeList(si.lpAttributeList);
    CloseHandle(read);CloseHandle(nul);CloseHandle(process.hThread);
    log.expected.store(process.dwProcessId);
    signer.send_private_for_offline_fixture_only(write);
    CHECK(CloseHandle(write));
    return process.hProcess;
}
void finish(HANDLE child) {
    CHECK(WaitForSingleObject(child,3000)==WAIT_OBJECT_0);
    DWORD code{};CHECK(GetExitCodeProcess(child,&code));
    if(code!=0)std::fprintf(stderr,"Rust fixture exit %lu\n",code);
    CHECK(code==0);CHECK(CloseHandle(child));
}
int wmain(int argc,wchar_t**argv){
    CHECK(argc==2);
    Signing signer,impostor;
    unsigned scenarios=0;
    for(Hand hand:{Hand::Left,Hand::Right}) {
        Record log;
        const auto name=L"\\\\.\\pipe\\Nyades.Pulse.Elbow.Diagnostic.v1.QA."+std::to_wstring(GetCurrentProcessId())+
                        (hand==Hand::Left?L".cross-L":L".cross-R");
        DiagnosticFeed pipe{PipePolicy{name,signer.pub,&log,[](void* p,DWORD actual) noexcept {
            return static_cast<Record*>(p)->expected.load()==actual;
        },&log,status}};
        pipe.listen(hand);
        struct Case{const wchar_t* arg;Kind kind;};
        constexpr Case cases[]{{L"waiting",Kind::Waiting},{L"ambiguous",Kind::Ambiguous},
                               {L"diagnostic",Kind::DiagnosticOnly},{L"stale",Kind::Stale}};
        for(const auto& item:cases){
            auto proc=detached_fixture(argv[1],name,item.arg,hand,signer,log);
            CHECK(until([&]{const auto got=pipe.report();return got && got->side==hand && got->kind==item.kind;}));
            const auto sealed=pipe.poll();
            CHECK(sealed.notice && !sealed.evidence.authenticated && !sealed.explicit_start && !sealed.next);
            finish(proc);CHECK(until([&]{return !pipe.report();}));++scenarios;
        }
        auto proc=detached_fixture(argv[1],name,L"diagnostic",hand,impostor,log);
        CHECK(until([&]{return log.denied.load()==1 && !pipe.report();}));finish(proc);++scenarios;
        proc=detached_fixture(argv[1],name,L"stop",hand,signer,log);
        CHECK(until([&]{return log.stopped.load()==1 && !pipe.report();}));finish(proc);++scenarios;
        CHECK(log.good.load()==4);
        pipe.pause();
        CHECK(!pipe.report());
    }
    std::printf("PASS Rust signer -> independent CNG verifier using two real Windows processes: %u scenarios, %u assertions\n",scenarios,assertions);
}
