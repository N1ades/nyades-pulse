#include "authority.hpp"
#include <tlhelp32.h>
#include <cwchar>
#include <utility>
namespace nyades::reference::authority {
namespace {
auto exact(HANDLE file,Digest& out) noexcept->bool{
    BCRYPT_ALG_HANDLE alg{}; BCRYPT_HASH_HANDLE hash{};
    if(BCryptOpenAlgorithmProvider(&alg,BCRYPT_SHA256_ALGORITHM,nullptr,0)!=0)return false;
    bool ok=BCryptCreateHash(alg,&hash,nullptr,0,nullptr,0,0)==0;
    LARGE_INTEGER size{};
    ok=ok && GetFileSizeEx(file,&size) && size.QuadPart>0 && size.QuadPart<=128LL*1024*1024;
    std::array<std::uint8_t,16*1024> bytes{};
    auto left=size.QuadPart;
    while(ok && left>0){
        DWORD n{};ok=ReadFile(file,bytes.data(),static_cast<DWORD>(bytes.size()),&n,nullptr)!=0 &&
            n && n<=left && BCryptHashData(hash,bytes.data(),n,0)==0;
        left-=n;
    }
    ok=ok && BCryptFinishHash(hash,out.data(),static_cast<ULONG>(out.size()),0)==0;
    if(hash)BCryptDestroyHash(hash);BCryptCloseAlgorithmProvider(alg,0);
    return ok;
}
auto equal(const wchar_t* a,std::size_t n,const wchar_t* b,std::size_t m) noexcept {
    return n==m && n<=32768 && CompareStringOrdinal(a,static_cast<int>(n),b,static_cast<int>(m),TRUE)==CSTR_EQUAL;
}
}
Peer::Peer(Pin p):pin_(std::move(p)){}
Peer::~Peer() noexcept{clear();}
void Peer::clear() noexcept{
    if(process_)CloseHandle(process_);
    if(file_ && file_!=INVALID_HANDLE_VALUE)CloseHandle(file_);
    process_=nullptr;file_=nullptr;pid_=0;
}
auto Peer::check(DWORD pid) noexcept->bool {
    if(process_ && pid==pid_ && WaitForSingleObject(process_,0)==WAIT_TIMEOUT)return true;
    clear();
    DWORD own{},other{};
    if(!pid || !ProcessIdToSessionId(GetCurrentProcessId(),&own) || !own ||
       !ProcessIdToSessionId(pid,&other) || other!=own || !present(pin_.sha) ||
       pin_.path.size()<4 || pin_.path[1]!=L':' || pin_.path[2]!=L'\\')return false;
    process_=OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION|SYNCHRONIZE,FALSE,pid);
    const auto fail=[this]()noexcept{clear();return false;};
    if(!process_)return fail();
    std::array<wchar_t,32768> buf{};DWORD len=static_cast<DWORD>(buf.size());
    if(!QueryFullProcessImageNameW(process_,0,buf.data(),&len) || !equal(buf.data(),len,pin_.path.c_str(),pin_.path.size()))return fail();
    file_=CreateFileW(pin_.path.c_str(),GENERIC_READ,FILE_SHARE_READ,nullptr,OPEN_EXISTING,
                      FILE_FLAG_OPEN_REPARSE_POINT|FILE_FLAG_SEQUENTIAL_SCAN,nullptr);
    if(file_==INVALID_HANDLE_VALUE)return fail();
    BY_HANDLE_FILE_INFORMATION info{};
    if(!GetFileInformationByHandle(file_,&info) || (info.dwFileAttributes&(FILE_ATTRIBUTE_REPARSE_POINT|FILE_ATTRIBUTE_DIRECTORY)))return fail();
    const auto final=GetFinalPathNameByHandleW(file_,buf.data(),static_cast<DWORD>(buf.size()),FILE_NAME_NORMALIZED|VOLUME_NAME_DOS);
    if(final<=4 || final>=buf.size() || std::wmemcmp(buf.data(),L"\\\\?\\",4)!=0 ||
       !equal(buf.data()+4,final-4,pin_.path.c_str(),pin_.path.size()))return fail();
    Digest hash{};
    if(!exact(file_,hash) || hash!=pin_.sha || WaitForSingleObject(process_,0)!=WAIT_TIMEOUT)return fail();
    pid_=pid; return true;
}
auto Peer::verify(void* p,DWORD pid) noexcept->bool {return p && static_cast<Peer*>(p)->check(pid);}
auto game_closed() noexcept->bool {
    // All sessions, not uncertain same-session fallback. Never terminates anything.
    elbow::win_channel::Handle h{CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS,0)};
    if(!h)return false;
    PROCESSENTRY32W e{};e.dwSize=sizeof(e);
    if(!Process32FirstW(h.value,&e))return false;
    do{
        if(_wcsicmp(e.szExeFile,L"VRChat.exe")==0)return false;
        e.dwSize=sizeof(e);
    }while(Process32NextW(h.value,&e));
    return GetLastError()==ERROR_NO_MORE_FILES;
}
}
