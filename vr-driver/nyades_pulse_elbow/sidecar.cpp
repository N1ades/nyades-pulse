#include "sidecar.hpp"
#include <shlobj.h>
#include <cwchar>
#include <cstring>
#include <string_view>
#include <utility>
namespace nyades::elbow {
namespace {
struct Handle {
    HANDLE value{};
    explicit Handle(HANDLE h=nullptr) : value(h) {}
    ~Handle(){if(*this)CloseHandle(value);}
    Handle(const Handle&)=delete;
    auto operator=(const Handle&)->Handle& = delete;
    explicit operator bool() const noexcept {return value && value!=INVALID_HANDLE_VALUE;}
    void close() noexcept {if(*this)CloseHandle(value);value=nullptr;}
};
auto valid_directory(HANDLE h,const std::wstring& expected) noexcept -> bool {
    if(!h || h==INVALID_HANDLE_VALUE || expected.size()<4 || expected[1]!=L':' || expected[2]!=L'\\') return false;
    const wchar_t drive[]{expected[0], L':', L'\\', 0};
    if(GetDriveTypeW(drive)!=DRIVE_FIXED) return false;
    BY_HANDLE_FILE_INFORMATION info{};
    if(!GetFileInformationByHandle(h,&info) || !(info.dwFileAttributes&FILE_ATTRIBUTE_DIRECTORY) ||
       (info.dwFileAttributes&FILE_ATTRIBUTE_REPARSE_POINT)) return false;
    wchar_t canon[1024]{};
    const auto len=GetFinalPathNameByHandleW(h,canon,static_cast<DWORD>(std::size(canon)),FILE_NAME_NORMALIZED);
    return len>4 && len<std::size(canon) && std::wcsncmp(canon,L"\\\\?\\",4)==0 &&
           CompareStringOrdinal(canon+4,static_cast<int>(len-4),expected.c_str(),static_cast<int>(expected.size()),TRUE)==CSTR_EQUAL;
}
auto directory_ok(const std::wstring& name,bool create) noexcept -> bool {
    if(create && !CreateDirectoryW(name.c_str(),nullptr) && GetLastError()!=ERROR_ALREADY_EXISTS) return false;
    Handle h{CreateFileW(name.c_str(),FILE_READ_ATTRIBUTES,FILE_SHARE_READ|FILE_SHARE_WRITE,
                        nullptr,OPEN_EXISTING,FILE_FLAG_OPEN_REPARSE_POINT|FILE_FLAG_BACKUP_SEMANTICS,nullptr)};
    return h && valid_directory(h.value,name);
}
auto path_allowed(const std::wstring& name,bool& exists) noexcept -> bool {
    const auto attr=GetFileAttributesW(name.c_str());
    exists=attr!=INVALID_FILE_ATTRIBUTES;
    return exists?!(attr&(FILE_ATTRIBUTE_DIRECTORY|FILE_ATTRIBUTE_REPARSE_POINT)):GetLastError()==ERROR_FILE_NOT_FOUND;
}
auto path_allowed(const std::wstring& name) noexcept -> bool {bool exists=false;return path_allowed(name,exists);}
}
Sidecar::Sidecar(Trace& t,std::wstring d) noexcept : trace_(t),directory_(std::move(d)) {}
Sidecar::~Sidecar() noexcept {stop();}
void Sidecar::start() noexcept {
    if(directory_.empty() || worker_.joinable()) return;
    wake_=CreateEventW(nullptr,TRUE,FALSE,nullptr);
    if(!wake_) return;
    try{worker_=std::thread([this]{run();});}
    catch(...){CloseHandle(wake_);wake_=nullptr;}
}
void Sidecar::stop() noexcept {
    if(!worker_.joinable()) return;
    SetEvent(wake_);
    worker_.join();
    CloseHandle(wake_); wake_=nullptr;
}
auto Sidecar::startup_failure() noexcept -> bool {
    if(directory_.empty()) return false;
    if(worker_.joinable()) return true; // Already covered by the periodic background writer.
    return save();
}
void Sidecar::run() noexcept {
    // All filesystem I/O is outside SteamVR's frame processing. Hold the
    // sidecar lease for this driver lifetime; a second Windows session using
    // the same account cannot rotate this session's diagnostic snapshots.
    try {
        if(!directory_ok(directory_,false)) return;
        const auto lock=directory_+L"\\"+lock_sidecar;
        if(!path_allowed(lock)) return;
        Handle lease{CreateFileW(lock.c_str(),GENERIC_READ|GENERIC_WRITE|DELETE,0,nullptr,OPEN_ALWAYS,
                                  FILE_ATTRIBUTE_NORMAL|FILE_FLAG_OPEN_REPARSE_POINT|FILE_FLAG_DELETE_ON_CLOSE,nullptr)};
        if(!lease) return;
        for(;;){
            save(lease.value);
            if(WaitForSingleObject(wake_,1000)!=WAIT_TIMEOUT) {save(lease.value);return;}
        }
    } catch(...) {}
}
auto Sidecar::save(HANDLE held_lease) noexcept -> bool {
    try {
        std::array<char,32768> snapshot{};
        trace_.dump(snapshot.data(),static_cast<std::uint32_t>(snapshot.size()));
        const auto count=std::strlen(snapshot.data());
        if(!count || !std::strstr(snapshot.data(),"\"enabled\":true")) return false;
        constexpr auto key=std::string_view{"\"provider_run\":\""};
        const auto text=std::string_view(snapshot.data(),count);
        const auto begin=text.find(key);
        if(begin==text.npos || begin+key.size()+32>=text.size() || text[begin+key.size()+32]!='"') return false;
        std::array<char,33> run{};
        for(std::size_t i=0;i<32;++i) {
            const auto c=text[begin+key.size()+i];
            if(!((c>='0'&&c<='9')||(c>='a'&&c<='f'))) return false;
            run[i]=c;
        }
        if(std::strcmp(snapshot.data(),last_.data())==0) return true;
        Handle dir{CreateFileW(directory_.c_str(),FILE_READ_ATTRIBUTES,FILE_SHARE_READ|FILE_SHARE_WRITE,
                               nullptr,OPEN_EXISTING,FILE_FLAG_OPEN_REPARSE_POINT|FILE_FLAG_BACKUP_SEMANTICS,nullptr)};
        if(!dir || !valid_directory(dir.value,directory_)) return false;
        const auto root=directory_+L"\\";
        const auto current=root+current_sidecar, prev=root+previous_sidecar, pending=root+temporary_sidecar, lock=root+lock_sidecar;
        bool old=false;
        if(!path_allowed(current,old) || !path_allowed(prev) || !path_allowed(pending) || (!held_lease && !path_allowed(lock))) return false;
        Handle lease{held_lease?nullptr:CreateFileW(lock.c_str(),GENERIC_READ|GENERIC_WRITE|DELETE,0,nullptr,OPEN_ALWAYS,
                                  FILE_ATTRIBUTE_NORMAL|FILE_FLAG_OPEN_REPARSE_POINT|FILE_FLAG_DELETE_ON_CLOSE,nullptr)};
        if(!held_lease && !lease) return false;
        if(rotated_run_!=run) {
            if(old && !MoveFileExW(current.c_str(),prev.c_str(),MOVEFILE_REPLACE_EXISTING|MOVEFILE_WRITE_THROUGH)) return false;
            rotated_run_=run;
        }
        Handle file{CreateFileW(pending.c_str(),GENERIC_WRITE,FILE_SHARE_READ,nullptr,OPEN_ALWAYS,
                                FILE_ATTRIBUTE_NORMAL|FILE_FLAG_OPEN_REPARSE_POINT|FILE_FLAG_WRITE_THROUGH,nullptr)};
        if(!file) return false;
        BY_HANDLE_FILE_INFORMATION info{};
        if(!GetFileInformationByHandle(file.value,&info) ||
           (info.dwFileAttributes&(FILE_ATTRIBUTE_REPARSE_POINT|FILE_ATTRIBUTE_DIRECTORY)) || info.nNumberOfLinks!=1) return false;
        // Never truncate an existing path before verifying the open handle.
        LARGE_INTEGER zero{};
        if(!SetFilePointerEx(file.value,zero,nullptr,FILE_BEGIN) || !SetEndOfFile(file.value)) return false;
        DWORD done{};
        if(!WriteFile(file.value,snapshot.data(),static_cast<DWORD>(count),&done,nullptr)
           || done!=count || !FlushFileBuffers(file.value)) return false;
        file.close();
        if(!MoveFileExW(pending.c_str(),current.c_str(),MOVEFILE_REPLACE_EXISTING|MOVEFILE_WRITE_THROUGH)) return false;
        last_=snapshot;
        return true;
    } catch(...) {return false;}
}
auto approved_runtime_sidecar_directory(SidecarProfile profile) noexcept -> std::wstring {
    try {
        std::array<wchar_t,2048> exe{};
        const auto n=GetModuleFileNameW(nullptr,exe.data(),static_cast<DWORD>(exe.size()));
        if(!n || n>=exe.size()) return {};
        const auto path=std::wstring_view{exe.data(),n};
        const auto tail=std::wstring_view{L"\\SteamVR\\bin\\win64\\vrserver.exe"};
        if(path.size()<=tail.size() || CompareStringOrdinal(path.data()+path.size()-tail.size(),static_cast<int>(tail.size()),
                                                            tail.data(),static_cast<int>(tail.size()),TRUE)!=CSTR_EQUAL) return {};
        PWSTR raw{};
        if(FAILED(SHGetKnownFolderPath(FOLDERID_LocalAppData,KF_FLAG_DONT_VERIFY,nullptr,&raw)) || !raw) return {};
        struct FreeFolder {PWSTR p;~FreeFolder(){CoTaskMemFree(p);}} free{raw};
        const std::wstring local=raw;
        if(!directory_ok(local,false)) return {};
        const auto app=local+L"\\NyadesPulse";
        if(!directory_ok(app,true)) return {};
        const auto target=app+(profile==SidecarProfile::Health ? L"\\DriverHealth" : L"\\DriverQA");
        return directory_ok(target,true)?target:std::wstring{};
    } catch(...) {return {};}
}
}
