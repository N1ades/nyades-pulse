// Deliberately separate offline executable: real Windows pipe and CNG, fake Valve host.
// The PowerShell proof runner verifies the exact Rust fixture bytes before calling it.
#ifndef NYADES_ELBOW_V2_OFFLINE_FIXTURE
#error This program may only be built as the isolated mock-host executable.
#endif
#include "../pose_feed.hpp"
#include <atomic>
#include <chrono>
#include <cstddef>
#include <limits>
#include <string>
#include <vector>

// Reuse the strict Valve boundary double without adding another provider implementation.
// Its test entry point has the implicit return that MSVC gives only to main.
#pragma warning(push)
#pragma warning(disable:4715)
#define main isolated_native_provider_tests
#include "host.cpp"
#undef main
#pragma warning(pop)

namespace {
using namespace nyades::elbow::posev2;
using nyades::elbow::diag::Byte;
using nyades::elbow::diag::PublicKey;

class Handle {
    HANDLE value_{};
public:
    explicit Handle(HANDLE value=nullptr) noexcept : value_(value) {}
    ~Handle() { reset(); }
    Handle(const Handle&)=delete;
    auto operator=(const Handle&)->Handle& = delete;
    auto get() const noexcept -> HANDLE { return value_; }
    explicit operator bool() const noexcept { return value_ && value_!=INVALID_HANDLE_VALUE; }
    void reset(HANDLE value=nullptr) noexcept {
        if(*this) CloseHandle(value_);
        value_=value;
    }
};

struct OneUseKey {
    BCRYPT_ALG_HANDLE alg{};
    BCRYPT_KEY_HANDLE key{};
    PublicKey public_blob{};
    OneUseKey() {
        CHECK(BCryptOpenAlgorithmProvider(&alg,BCRYPT_ECDSA_P256_ALGORITHM,nullptr,0)==0);
        CHECK(BCryptGenerateKeyPair(alg,&key,256,0)==0);
        CHECK(BCryptFinalizeKeyPair(key,0)==0);
        ULONG n{};
        CHECK(BCryptExportKey(key,nullptr,BCRYPT_ECCPUBLIC_BLOB,public_blob.data(),
                              static_cast<ULONG>(public_blob.size()),&n,0)==0 && n==public_blob.size());
    }
    ~OneUseKey() { if(key) BCryptDestroyKey(key); if(alg) BCryptCloseAlgorithmProvider(alg,0); }
    void send_then_forget(HANDLE out) const {
        std::array<Byte,104> secret{};
        ULONG n{};
        const auto written_key=BCryptExportKey(key,nullptr,BCRYPT_ECCPRIVATE_BLOB,secret.data(),
                                                static_cast<ULONG>(secret.size()),&n,0);
        DWORD bytes{};
        const bool sent=written_key==0 && n==secret.size() &&
                       WriteFile(out,secret.data(),static_cast<DWORD>(secret.size()),&bytes,nullptr) &&
                       bytes==secret.size();
        SecureZeroMemory(secret.data(),secret.size());
        CHECK(sent);
    }
};

struct ExpectedPeer {
    // Process handle is opened by CreateProcess. Pin it until the feed worker
    // has stopped; matching a recycled pid alone is not authentication.
    struct Identity { HANDLE handle{}; DWORD pid{}; };
    std::array<Identity,2> identities{};
    std::atomic<const Identity*> published{};
    std::atomic_uint accepts{},refuses{};
    static auto verify(void* context,DWORD pid) noexcept -> bool {
        auto& self=*static_cast<ExpectedPeer*>(context);
        const auto* id=self.published.load(std::memory_order_acquire);
        const auto same=id && id->pid==pid && WaitForSingleObject(id->handle,0)==WAIT_TIMEOUT;
        if(same) ++self.accepts; else ++self.refuses;
        return same;
    }
};

struct ClockQpc final : Clock {
    auto now() noexcept -> Tick override { return nyades::elbow::diag::qpc_now(); }
};

auto unique_pipe() -> std::wstring {
    std::array<Byte,16> salt{};
    CHECK(BCryptGenRandom(nullptr,salt.data(),static_cast<ULONG>(salt.size()),
                          BCRYPT_USE_SYSTEM_PREFERRED_RNG)==0);
    constexpr wchar_t hex[]=L"0123456789abcdef";
    std::wstring result=L"\\\\.\\pipe\\Nyades.Pulse.Elbow.Pose.v2.Ephemeral.";
    for(const auto b:salt){ result+=hex[b>>4];result+=hex[b&0xf]; }
    return result;
}

void wait_for_listener(const std::wstring& name,Provider& p) {
    const auto deadline=GetTickCount64()+1000;
    do {
        if(WaitNamedPipeW(name.c_str(),1)) return;
        p.RunFrame();Sleep(1);
    } while(GetTickCount64()<deadline);
    std::fputs("FAIL: actual Windows pipe listener was not advertised\n",stderr);std::exit(2);
}

void spawn_fixture(const wchar_t* exe,const std::wstring& pipe,Hand hand,
                   const wchar_t* mode,unsigned hold_ms,bool permit_peer,
                   const OneUseKey& source,Handle& child,ExpectedPeer& peer,unsigned identity_slot=0) {
    SECURITY_ATTRIBUTES inherit{sizeof(inherit),nullptr,TRUE};
    HANDLE read_raw{},write_raw{};
    CHECK(CreatePipe(&read_raw,&write_raw,&inherit,0));
    Handle read{read_raw},write{write_raw};
    CHECK(SetHandleInformation(write.get(),HANDLE_FLAG_INHERIT,0));
    Handle nul{CreateFileW(L"NUL",GENERIC_WRITE,FILE_SHARE_READ|FILE_SHARE_WRITE,
                          &inherit,OPEN_EXISTING,0,nullptr)};
    CHECK(nul);
    SIZE_T size{};
    InitializeProcThreadAttributeList(nullptr,1,0,&size);
    CHECK(size>0);
    std::vector<std::byte> bytes(size);
    STARTUPINFOEXW si{};si.StartupInfo.cb=sizeof(si);si.StartupInfo.dwFlags=STARTF_USESTDHANDLES;
    si.StartupInfo.hStdInput=read.get();si.StartupInfo.hStdOutput=nul.get();si.StartupInfo.hStdError=nul.get();
    si.lpAttributeList=reinterpret_cast<PPROC_THREAD_ATTRIBUTE_LIST>(bytes.data());
    CHECK(InitializeProcThreadAttributeList(si.lpAttributeList,1,0,&size));
    HANDLE allowed[]{read.get(),nul.get()};
    CHECK(UpdateProcThreadAttribute(si.lpAttributeList,0,PROC_THREAD_ATTRIBUTE_HANDLE_LIST,allowed,
                                    sizeof(allowed),nullptr,nullptr));
    auto args=L"\""+std::wstring{exe}+L"\" \""+pipe+L"\" "+std::to_wstring(GetCurrentProcessId())+
              (hand==Hand::Left?L" left ":L" right ")+mode+L" "+std::to_wstring(hold_ms);
    PROCESS_INFORMATION process{};
    const auto created=CreateProcessW(exe,args.data(),nullptr,nullptr,TRUE,
                         EXTENDED_STARTUPINFO_PRESENT|CREATE_SUSPENDED|CREATE_NO_WINDOW,
                         nullptr,nullptr,&si.StartupInfo,&process);
    DeleteProcThreadAttributeList(si.lpAttributeList);
    CHECK(created);
    child.reset(process.hProcess);
    Handle thread{process.hThread};
    if(permit_peer){
        auto& identity=peer.identities.at(identity_slot);
        identity={child.get(),process.dwProcessId};
        peer.published.store(&identity,std::memory_order_release);
    }
    // Deliver exactly one fixture key and EOF, before the child can connect.
    // The parent keeps no readable buffer and creates no on-disk key file.
    source.send_then_forget(write.get());
    write.reset();
    read.reset();
    nul.reset();
    CHECK(ResumeThread(thread.get())==1);
}


enum class Cut { None, Standby, Universe };
struct Case {
    const char* label;
    const wchar_t* mode;
    unsigned hold_ms{},min_moves{};
    Cut cut{};
    bool good_key{true}, permit_peer{true}, wrong_initial_universe{}, expect_stale{}, duplicate_activation{};
};
struct Moving {
    int index{-1};
    unsigned samples{};
    double first_x{},first_yaw{},latest_x{},latest_yaw{};
    bool negative_offset{};
    void accept(const vr::DriverPose_t& p,Hand hand) {
        const double s=hand==Hand::Left ? -1. : 1.;
        int expected=-1;
        // Exact position fixtures are independent of serialization/conversion.
        constexpr std::array<double,4> positions{.28,.284,.288,.292};
        for(std::size_t n=0;n<positions.size();++n)
            if(std::abs(s*p.vecPosition[0]-positions[n])<1e-10) expected=static_cast<int>(n);
        CHECK(expected>index && p.poseIsValid && p.deviceIsConnected);
        CHECK(std::abs(p.vecPosition[1]-1.38)<1e-10 && std::abs(p.vecPosition[2]+.16)<1e-10);
        constexpr std::array<double,4> sy{.0599640064794446,.0799146939691727,.0998334166468282,.1197122072889194};
        constexpr std::array<double,4> cw{.9982005399352042,.9968017063026194,.9950041652780258,.9928086358538663};
        const auto i=static_cast<std::size_t>(expected);
        CHECK(std::abs(p.qRotation.w-cw[i])<1e-10 && std::abs(p.qRotation.y-s*sy[i])<1e-10);
        CHECK(p.qRotation.x==0. && p.qRotation.z==0.);
        CHECK(p.poseTimeOffset<=0. && p.poseTimeOffset>-.05);
        for(const auto n:p.vecVelocity) CHECK(n==0.);
        for(const auto n:p.vecAngularVelocity) CHECK(n==0.);
        if(samples++==0){ first_x=p.vecPosition[0];first_yaw=p.qRotation.y; }
        latest_x=p.vecPosition[0];latest_yaw=p.qRotation.y;index=expected;
        negative_offset |= p.poseTimeOffset<0.;
    }
};
auto sample_case(const wchar_t* exe,Hand hand,const Case& c) -> unsigned {
    std::printf("CASE %s %s\n",hand==Hand::Left?"left":"right",c.label);
    std::fflush(stdout);
    const auto name=unique_pipe();
    OneUseKey enrolled;
    std::optional<OneUseKey> foreign;
    if(!c.good_key) foreign.emplace();
    // Child is declared before the verifier, so its process handle remains
    // valid until the verifier worker exits even after fault injection.
    Handle child,retry;
    ExpectedPeer peer;
    PoseFeed feed{Policy{name,enrolled.public_blob,Profile{hand,16},&peer,ExpectedPeer::verify}};
    ClockQpc clock;
    Host fake;
    fake.permission=true;
    fake.hand=hand==Hand::Left?"left":"right";
    fake.role=hand==Hand::Left?"TrackerRole_LeftElbow":"TrackerRole_RightElbow";
    fake.universe=c.wrong_initial_universe?18:17;
    Provider p{feed,clock,{50*ms,50*ms,220*ms,180*ms,2*ms}};
    CHECK(p.Init(&fake)==vr::VRInitError_None);
    p.RunFrame();
    CHECK(fake.attempts==1 && fake.valid==0 && fake.discovery>=1 && fake.tracker);
    CHECK(std::strcmp(fake.tracked_name,hand==Hand::Left?"NYADES-PULSE-ELBOW-L":"NYADES-PULSE-ELBOW-R")==0);
    wait_for_listener(name,p);
    spawn_fixture(exe,name,hand,c.mode,c.hold_ms,c.permit_peer,foreign?*foreign:enrolled,child,peer);
    const auto stop=GetTickCount64()+2200;
    Moving movement;
    DWORD last_wait=WAIT_TIMEOUT;
    bool saw_stale_alive=false;
    bool expired_while_peer_alive=false;
    bool cut=false;
    Tick effective_upper{};
    do{
        const auto old_count=fake.valid;
        const auto was_valid=fake.last.poseIsValid;
        const auto before=clock.now();
        p.RunFrame();
        const auto after_frame=clock.now();
        CHECK(before && after_frame>=before);
        if(fake.valid!=old_count){
            // A dropped/duplicate output or wrong field cannot hide behind
            // the standard connected pose; record only actual Valve updates.
            CHECK(!cut && fake.valid==old_count+1);
            movement.accept(fake.last,hand);
            // DriverPose offset is relative to the call made inside RunFrame.
            // Taking our later bracket endpoint gives an upper bound on the
            // source time; a listener must not increase age by republishing.
            const auto estimated_age=static_cast<Tick>(-fake.last.poseTimeOffset*1.e9);
            CHECK(after_frame>=estimated_age);
            effective_upper=after_frame-estimated_age;
            if(c.cut==Cut::Standby) {
                cut=true;p.EnterStandby();
                CHECK(!fake.last.poseIsValid && !fake.tracker->GetPose().poseIsValid);
            } else if(c.cut==Cut::Universe) {
                cut=true;fake.universe=18;
                CHECK(!fake.tracker->GetPose().poseIsValid);
                p.RunFrame();
                CHECK(!fake.last.poseIsValid && fake.valid==old_count+1);
            }
        } else if(was_valid && !fake.last.poseIsValid &&
                  WaitForSingleObject(child.get(),0)==WAIT_TIMEOUT) {
            saw_stale_alive=true;
        }
        if(effective_upper && fake.valid==old_count && before>=effective_upper &&
           before-effective_upper>=50*ms){
            CHECK(!fake.last.poseIsValid && !fake.tracker->GetPose().poseIsValid);
            expired_while_peer_alive |= WaitForSingleObject(child.get(),0)==WAIT_TIMEOUT;
        }
        last_wait=WaitForSingleObject(child.get(),1);
        CHECK(last_wait==WAIT_OBJECT_0 || last_wait==WAIT_TIMEOUT);
        if(last_wait==WAIT_OBJECT_0 && !fake.last.poseIsValid) break;
    } while(GetTickCount64()<stop);
    CHECK(last_wait==WAIT_OBJECT_0 && !fake.last.poseIsValid);
    DWORD code{};
    CHECK(GetExitCodeProcess(child.get(),&code));
    std::printf("  exit=%lu accepted_updates=%u permitted_checks=%u denied_checks=%u stale_while_alive=%d\n",
                code,movement.samples,peer.accepts.load(),peer.refuses.load(),saw_stale_alive?1:0);
    if(c.cut!=Cut::None) {
        CHECK(cut && (code==65 || code==67 || code==68));
    } else if(!c.permit_peer) {
        CHECK((code==65 || code==66) && peer.accepts.load()==0 && peer.refuses.load()>0);
    } else if(!c.good_key || c.wrong_initial_universe) {
        CHECK(code==66);
    } else {
        CHECK(code==0);
    }
    if(c.permit_peer) CHECK(peer.accepts.load()>0); // Last read can race a legitimate process exit.
    if(c.min_moves==0){
        CHECK(movement.samples==0 && fake.valid==0);
    }else{
        CHECK(movement.samples>=c.min_moves && movement.negative_offset);
        if(c.min_moves>1){
            CHECK(std::abs(movement.latest_x-movement.first_x)>=.0079);
            CHECK(std::abs(movement.latest_yaw-movement.first_yaw)>=.039);
        }
    }
    if(c.expect_stale) CHECK(saw_stale_alive && expired_while_peer_alive);
    if(c.cut==Cut::Standby) p.LeaveStandby();
    if(c.cut==Cut::Universe) fake.universe=17;
    const auto published=fake.valid;
    const auto after=GetTickCount64()+105;
    do {
        p.RunFrame();
        CHECK(fake.valid==published && !fake.last.poseIsValid);
        Sleep(1);
    }while(GetTickCount64()<after);
    if(c.duplicate_activation){
        // A fresh pipe, nonce, process and signature still may not revive the
        // *same* consumed activation generation (always 11 in the Rust fixture).
        wait_for_listener(name,p);
        const auto checks_before=peer.accepts.load();
        spawn_fixture(exe,name,hand,L"pose-stop",0,true,enrolled,retry,peer,1);
        const auto deadline=GetTickCount64()+900;
        DWORD state{};
        do {
            p.RunFrame();
            CHECK(fake.valid==published && !fake.last.poseIsValid);
            state=WaitForSingleObject(retry.get(),1);
            CHECK(state==WAIT_OBJECT_0 || state==WAIT_TIMEOUT);
        }while(state!=WAIT_OBJECT_0 && GetTickCount64()<deadline);
        DWORD retry_code{};
        CHECK(state==WAIT_OBJECT_0 && GetExitCodeProcess(retry.get(),&retry_code) && retry_code==66);
        // The second peer passed explicit checks for both challenge and
        // incoming Arm; a dropped connection at Connect is not this proof.
        CHECK(peer.accepts.load()>=checks_before+2);
        std::puts("  duplicate activation in new authenticated process refused");
    }
    CHECK(fake.attempts==1 && fake.settings_writes==0 && !fake.tracker->GetPose().poseIsValid);
    p.Cleanup();
    return published;
}
}

int wmain(int argc,wchar_t**argv) {
    CHECK(argc==2 && argv[1] && argv[1][0]);
    const auto fixture_attr=GetFileAttributesW(argv[1]);
    CHECK(fixture_attr!=INVALID_FILE_ATTRIBUTES &&
          !(fixture_attr&(FILE_ATTRIBUTE_DIRECTORY|FILE_ATTRIBUTE_REPARSE_POINT)));
    constexpr Case cases[]{
        {"authenticated motion and signed Stop; reconnect requires a new activation",
         L"pose-stop",0,3,Cut::None,true,true,false,false,true},
        {"authenticated motion then EOF",L"pose-drop",0,3},
        {"silence expires before peer exits",L"pose-drop",190,3,Cut::None,true,true,false,true},
        {"Arm alone cannot publish a pose",L"arm-stop"},
        {"foreign origin epoch is not promoted",L"foreign-epoch"},
        {"unqualified signing key",L"pose-stop",0,0,Cut::None,false},
        {"unapproved child process",L"pose-stop",0,0,Cut::None,true,false},
        {"unmatched universe cannot ACK",L"pose-stop",0,0,Cut::None,true,true,true},
        {"standby revokes active lease synchronously",L"pose-drop",120,1,Cut::Standby},
        {"changed universe revokes active lease",L"pose-drop",120,1,Cut::Universe}
    };
    unsigned scenarios=0,moves=0;
    for(const auto hand:{Hand::Left,Hand::Right})
        for(const auto& item:cases){
            moves+=sample_case(argv[1],hand,item);
            ++scenarios;
        }
    std::printf("PASS Rust -> Windows pipe/CNG -> real Provider -> fake Valve Host: "
                "%u scenarios, %u valid samples, %u assertions, no real runtime\n",
                scenarios,moves,assertions);
}
