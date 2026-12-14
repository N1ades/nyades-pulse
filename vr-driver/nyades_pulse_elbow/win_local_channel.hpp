#pragma once
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <sddl.h>
#include <array>
#include <cstdint>
#include <span>
#include <string>

namespace nyades::elbow::win_channel {
using Byte=std::uint8_t;
using CheckPeer=bool(*)(void*,DWORD) noexcept;
struct Handle {
    HANDLE value{};
    explicit Handle(HANDLE h=nullptr) : value(h) {}
    ~Handle() { if (*this) CloseHandle(value); }
    Handle(const Handle&)=delete;
    auto operator=(const Handle&)->Handle& = delete;
    explicit operator bool() const noexcept { return value && value!=INVALID_HANDLE_VALUE; }
};
struct Local {
    HLOCAL value{};
    ~Local(){ if(value) LocalFree(value); }
};
inline auto descriptor() -> PSECURITY_DESCRIPTOR {
    HANDLE raw{};
    if(!OpenProcessToken(GetCurrentProcess(),TOKEN_QUERY,&raw)) return nullptr;
    Handle token{raw};
    alignas(TOKEN_GROUPS) std::array<Byte,512> information{};
    DWORD size{};
    if(!GetTokenInformation(token.value,TokenLogonSid,information.data(),static_cast<DWORD>(information.size()),&size)) return nullptr;
    const auto* groups=reinterpret_cast<const TOKEN_GROUPS*>(information.data());
    if(groups->GroupCount!=1 || (groups->Groups[0].Attributes&SE_GROUP_LOGON_ID)!=SE_GROUP_LOGON_ID ||
        !IsValidSid(groups->Groups[0].Sid)) return nullptr;
    LPWSTR sid_text{};
    if(!ConvertSidToStringSidW(groups->Groups[0].Sid,&sid_text)) return nullptr;
    Local sid_buffer{sid_text};
    // No EveryOne/admin group/remote access; only this logon. A caller in the
    // same logon must still pass the independent process verifier + signature.
    const std::wstring sddl=std::wstring{L"D:P(A;;GA;;;"}+sid_text+L")";
    PSECURITY_DESCRIPTOR sd{};
    if(!ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl.c_str(),SDDL_REVISION_1,&sd,nullptr)) return nullptr;
    return sd;
}
enum class Operation { Connect, Read, Write };
inline auto perform(HANDLE pipe,HANDLE stop,Operation op,std::span<Byte> bytes,DWORD timeout) noexcept -> bool {
    Handle event{CreateEventW(nullptr,TRUE,FALSE,nullptr)};
    if(!event) return false;
    OVERLAPPED operation{};operation.hEvent=event.value;
    DWORD size=static_cast<DWORD>(bytes.size()), moved=0;
    BOOL ok{};
    switch(op){
        case Operation::Connect: ok=ConnectNamedPipe(pipe,&operation); break;
        case Operation::Read: ok=ReadFile(pipe,bytes.data(),size,&moved,&operation); break;
        case Operation::Write: ok=WriteFile(pipe,bytes.data(),size,&moved,&operation); break;
    }
    if(!ok){
        const auto err=GetLastError();
        if(op==Operation::Connect && err==ERROR_PIPE_CONNECTED) return true;
        if(err!=ERROR_IO_PENDING) return false;
        const HANDLE waits[]{stop,event.value}; // Stop wins even if a packet also completed.
        if(WaitForMultipleObjects(2,waits,FALSE,timeout)!=WAIT_OBJECT_0+1){
            CancelIoEx(pipe,&operation);
            // Keep the stack and event alive until the operation really finishes.
            // Never runs on the provider's RunFrame thread.
            GetOverlappedResult(pipe,&operation,&moved,TRUE);
            return false;
        }
        if(!GetOverlappedResult(pipe,&operation,&moved,FALSE)) return false;
    }
    return op==Operation::Connect || moved==size;
}
inline auto peer_on_this_logon(HANDLE pipe,CheckPeer peer,void* context) noexcept -> bool {
    ULONG pid{};
    DWORD own_session{}, peer_session{};
    return peer && GetNamedPipeClientProcessId(pipe,&pid) && pid!=0 &&
        ProcessIdToSessionId(GetCurrentProcessId(),&own_session) && ProcessIdToSessionId(pid,&peer_session) &&
        own_session==peer_session && peer(context,pid);
}
}
