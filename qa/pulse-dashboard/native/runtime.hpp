#pragma once
#include "host.hpp"
#include "gate.hpp"
#include "inbox.hpp"
#include <tlhelp32.h>
#include <bcrypt.h>
#include <atomic>
#include <memory>
#include <string_view>
#include <cstring>
namespace ny {
inline constexpr wchar_t vrDir[]=LR"(C:\Program Files (x86)\Steam\steamapps\common\SteamVR)";
inline constexpr wchar_t vrHost[]=LR"(C:\Program Files (x86)\Steam\steamapps\common\SteamVR\bin\win64\vrserver.exe)";
inline constexpr wchar_t vrApi[]=LR"(C:\Program Files (x86)\Steam\steamapps\common\SteamVR\bin\win64\openvr_api.dll)";
inline constexpr char apiHash[]="31F3FE4852266A8B01911505FF088259CEA7560AFEF361B6996CECADEFBA176A";
inline constexpr char hostHash[]="509DBEA26305C9803A0D60F569A6CBD19794DC6304284623FCB3C128C59079FF";
struct CloseHandleFn{
    void operator()(HANDLE h)const{if(h && h!=INVALID_HANDLE_VALUE)CloseHandle(h);}
};
using Handle=std::unique_ptr<void,CloseHandleFn>;
inline bool sameUser(HANDLE proc){
    auto token=[](HANDLE p){
        HANDLE t=nullptr;
        if(!OpenProcessToken(p,TOKEN_QUERY,&t))return Handle{};
        return Handle(t);
    };
    auto a=token(GetCurrentProcess()),b=token(proc);
    if(!a || !b)return false;
    alignas(TOKEN_USER) BYTE self[512]{},other[512]{};
    DWORD used=0;
    return GetTokenInformation(a.get(),TokenUser,self,sizeof(self),&used) &&
           GetTokenInformation(b.get(),TokenUser,other,sizeof(other),&used) &&
           EqualSid(reinterpret_cast<TOKEN_USER*>(self)->User.Sid,reinterpret_cast<TOKEN_USER*>(other)->User.Sid);
}
// A managed worker owns neither the parent nor the inherited read handle.
// Confirm direct creator + image + SID + session before any polling or OpenVR capability.
inline Handle parentFor(DWORD pid){
    if(!pid || pid==GetCurrentProcessId())return {};
    Handle list(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS,0));
    if(!list || list.get()==INVALID_HANDLE_VALUE)return {};
    PROCESSENTRY32W e{};e.dwSize=sizeof(e);
    if(!Process32FirstW(list.get(),&e))return {};
    bool direct=false;
    do{
        if(e.th32ProcessID==GetCurrentProcessId()){direct=e.th32ParentProcessID==pid;break;}
    }while(Process32NextW(list.get(),&e));
    if(!direct)return {};
    DWORD home=0,session=0;
    if(!ProcessIdToSessionId(GetCurrentProcessId(),&home)|| !ProcessIdToSessionId(pid,&session) || home!=session)return {};
    Handle proc(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION|SYNCHRONIZE,FALSE,pid));
    if(!proc || !sameUser(proc.get()) || WaitForSingleObject(proc.get(),0)!=WAIT_TIMEOUT)return {};
    wchar_t mine[2048]{},yours[2048]{};DWORD out=2048;
    DWORD len=GetModuleFileNameW(nullptr,mine,2048);
    if(!len || len>=2048 || !QueryFullProcessImageNameW(proc.get(),0,yours,&out) || _wcsicmp(mine,yours))return {};
    return proc;
}
struct ChildLease {
    Handle parent;
    HANDLE input=nullptr;
    Inbox inbox;
    bool valid()const{return parent && input && input!=INVALID_HANDLE_VALUE;}
    bool open(DWORD pid,std::uintptr_t inherited){
        parent=parentFor(pid);input=reinterpret_cast<HANDLE>(inherited);
        return valid() && input==GetStdHandle(STD_INPUT_HANDLE) && GetFileType(input)==FILE_TYPE_PIPE;
    }
    bool pulse(){
        if(!valid() || WaitForSingleObject(parent.get(),0)!=WAIT_TIMEOUT){inbox.clear();return false;}
        std::array<std::uint8_t,480> block{};
        // Read partial tails too: on Windows Peek still sees queued bytes after writer closure.
        for(unsigned n=0;n<32;n++){
            DWORD available=0;
            if(!PeekNamedPipe(input,nullptr,0,nullptr,&available,nullptr)){inbox.clear();return false;}
            if(!available)return true;
            DWORD received=0;
            if(!ReadFile(input,block.data(),std::min<DWORD>(available,static_cast<DWORD>(block.size())),&received,nullptr) ||
               !received){inbox.clear();return false;}
            inbox.push(block.data(),received,millis());
        }
        return true;
    }
};
inline bool hashMatches(HANDLE file,const char* expected){
    LARGE_INTEGER size{};
    if(!GetFileSizeEx(file,&size) || size.QuadPart<=0 || size.QuadPart>64*1024*1024)return false;
    std::vector<BYTE> bytes(static_cast<size_t>(size.QuadPart));DWORD actual=0;
    if(!ReadFile(file,bytes.data(),static_cast<DWORD>(size.QuadPart),&actual,nullptr) || actual!=bytes.size())return false;
    BCRYPT_ALG_HANDLE alg=nullptr;
    if(BCryptOpenAlgorithmProvider(&alg,BCRYPT_SHA256_ALGORITHM,nullptr,0)<0)return false;
    BYTE digest[32]{};
    NTSTATUS status=BCryptHash(alg,nullptr,0,bytes.data(),actual,digest,sizeof(digest));
    BCryptCloseAlgorithmProvider(alg,0);
    if(status<0)return false;
    constexpr auto d="0123456789ABCDEF";
    for(unsigned i=0;i<32;i++){
        if(d[digest[i]>>4]!=expected[2*i] || d[digest[i]&15]!=expected[2*i+1])return false;
    }
    return true;
}
inline Handle pinned(const wchar_t* path,const char* expected){
    Handle h(CreateFileW(path,GENERIC_READ,FILE_SHARE_READ,nullptr,OPEN_EXISTING,FILE_ATTRIBUTE_NORMAL,nullptr));
    if(!h || h.get()==INVALID_HANDLE_VALUE)return {};
    wchar_t canon[1024]{};auto n=GetFinalPathNameByHandleW(h.get(),canon,1024,FILE_NAME_NORMALIZED);
    if(n<=4 || n>=1024 || wcsncmp(canon,L"\\\\?\\",4)!=0 || _wcsicmp(canon+4,path)!=0)return {};
    if(!hashMatches(h.get(),expected))return {};
    return h;
}
inline Handle matchingServer(){
    Handle list(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS,0));
    if(!list || list.get()==INVALID_HANDLE_VALUE)return {};
    DWORD home=0,session=0;
    if(!ProcessIdToSessionId(GetCurrentProcessId(),&home))return {};
    PROCESSENTRY32W e{};e.dwSize=sizeof(e);
    if(!Process32FirstW(list.get(),&e))return {};
    Handle found;
    do{
        if(_wcsicmp(e.szExeFile,L"vrserver.exe") ||
           !ProcessIdToSessionId(e.th32ProcessID,&session) || session!=home)continue;
        Handle proc(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION|SYNCHRONIZE,FALSE,e.th32ProcessID));
        if(!proc || !sameUser(proc.get()) || found)return {};
        wchar_t actual[1024]{};DWORD len=1024;
        if(!QueryFullProcessImageNameW(proc.get(),0,actual,&len) || _wcsicmp(actual,vrHost))return {};
        found=std::move(proc);
    }while(Process32NextW(list.get(),&e));
    return found;
}
inline bool qaOnly(){
    wchar_t tmp[8]{};
    return GetEnvironmentVariableW(L"NYADES_TEST_ABSENT",tmp,8)!=0;
}
inline const wchar_t* stopKey(bool proof=false){
    return proof||qaOnly()?L"Local\\Nyades.Pulse.Elbow.Preview.02.Proof.Stop":L"Local\\Nyades.Pulse.Elbow.Preview.02.Stop";
}
inline int requestStop(){
    Handle h(OpenEventW(EVENT_MODIFY_STATE,FALSE,stopKey()));
    if(!h)return 20;
    return SetEvent(h.get())?0:26;
}
class Runtime {
    HANDLE stop_;
    ChildLease* lease_;
    bool deny_;
    Handle server_,file_,apiFile_;
    HMODULE api_=nullptr;
    decltype(&vr::VR_ShutdownInternal) shutdown_=nullptr;
    vr::IVRSystem* system_=nullptr;
    vr::IVROverlay* overlay_=nullptr;
    bool started_=false;
    template<class T>T get(const char* exportName){
        return std::bit_cast<T>(GetProcAddress(api_,exportName));
    }
public:
    explicit Runtime(HANDLE stop,ChildLease* lease=nullptr,bool deny=false):stop_(stop),lease_(lease),deny_(deny || qaOnly()){}
    Runtime(const Runtime&)=delete;Runtime& operator=(const Runtime&)=delete;
    ~Runtime(){
        if(started_ && shutdown_)shutdown_();
        if(api_)FreeLibrary(api_);
    }
    bool lookup(){if(deny_)return false;server_=matchingServer();return bool(server_);}
    bool alive(){return server_ && WaitForSingleObject(server_.get(),0)==WAIT_TIMEOUT;}
    bool stopped(){return WaitForSingleObject(stop_,0)!=WAIT_TIMEOUT || (lease_ && !lease_->pulse());}
    void idle(unsigned ms){
        if(!lease_){WaitForSingleObject(stop_,ms);return;}
        const auto due=millis()+ms;
        HANDLE waitOn[2]{stop_,lease_->parent.get()};
        for(auto t=millis();t<due;t=millis()){
            if(WaitForMultipleObjects(2,waitOn,FALSE,static_cast<DWORD>(std::min<u64>(due-t,55)))!=WAIT_TIMEOUT ||
               !lease_->pulse())return;
        }
    }
    int connect(){
        using namespace vr;
        // The QA environment can only veto an attachment, never grant one.
        if(deny_ || !alive() || stopped())return 20;
        if(!api_){
            file_=pinned(vrHost,hostHash);apiFile_=pinned(vrApi,apiHash);
            if(!file_ || !apiFile_ || !alive() || stopped())return 22;
            api_=LoadLibraryExW(vrApi,nullptr,LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR|LOAD_LIBRARY_SEARCH_SYSTEM32);
            if(!api_)return 22;
            wchar_t loaded[1024]{};
            if(!GetModuleFileNameW(api_,loaded,1024) || _wcsicmp(loaded,vrApi))return 22;
            auto path=get<decltype(&VR_GetRuntimePath)>("VR_GetRuntimePath");
            char utf8[2048]{};u32 size=0;wchar_t wide[2048]{};
            if(!path || !path(utf8,sizeof(utf8),&size) || !size || size>=sizeof(utf8) ||
                !MultiByteToWideChar(CP_UTF8,MB_ERR_INVALID_CHARS,utf8,-1,wide,2048))return 22;
            std::wstring root=wide;
            std::replace(root.begin(),root.end(),L'/',L'\\');
            while(!root.empty() && root.back()==L'\\')root.pop_back();
            if(_wcsicmp(root.c_str(),vrDir))return 22;
        }
        auto init=get<decltype(&VR_InitInternal2)>("VR_InitInternal2");
        auto iface=get<decltype(&VR_GetGenericInterface)>("VR_GetGenericInterface");
        auto version=get<decltype(&VR_IsInterfaceVersionValid)>("VR_IsInterfaceVersionValid");
        shutdown_=get<decltype(&VR_ShutdownInternal)>("VR_ShutdownInternal");
        if(!init || !iface || !version || !shutdown_)return 22;
        if(!alive() || stopped())return 20;
        EVRInitError error=VRInitError_None;
        auto token=init(&error,VRApplication_Background,nullptr);
        if(error==VRInitError_Init_NoServerForBackgroundApp || error==VRInitError_Init_Retry ||
           error==VRInitError_Init_AnotherAppLaunching)return 21;
        if(error!=VRInitError_None)return 23;
        started_=true;
        if(!token || !alive() || stopped() || !version(IVRSystem_Version) || !version(IVROverlay_Version))return 23;
        system_=static_cast<IVRSystem*>(iface(IVRSystem_Version,&error));
        if(error!=VRInitError_None || !system_)return 23;
        overlay_=static_cast<IVROverlay*>(iface(IVROverlay_Version,&error));
        if(error!=VRInitError_None || !overlay_)return 23;
        return alive()?0:20;
    }
    int run(){
        if(stopped() || !alive())return 0;
        GdiSetup gdip;Upload gpu;
        if(!gdip.ok() || !gpu.forRuntime(*system_))return 24;
        Loop<vr::IVRSystem,vr::IVROverlay> host(*system_,*overlay_,gpu);
        if(!host.start())return 25;
        host.ui=teachingUi();
        if(lease_)host.setInbox(&lease_->inbox);
        while(!stopped() && alive()){
            auto t=millis();
            if(!host.step())break;
            auto budget=host.active()?33u:150u;
            auto spent=millis()-t;
            idle(spent<budget?budget-static_cast<unsigned>(spent):1u);
        }
        return host.failed?25:0;
    }
};
inline int runNative(bool wait,ChildLease* lease=nullptr,bool proof=false){
    Handle stop(CreateEventW(nullptr,TRUE,FALSE,stopKey(proof)));
    if(!stop)return 26;
    if(GetLastError()==ERROR_ALREADY_EXISTS)return 27;
    Runtime env(stop.get(),lease,proof);
    return oneSession(env,wait);
}
}
