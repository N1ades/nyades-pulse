#include "signed_peer.hpp"
#include <wincrypt.h>
#include <softpub.h>
#include <wintrust.h>
#include <algorithm>
#include <cwchar>
#include <utility>
namespace nyades::elbow::diag {
namespace {
auto nonzero(const Digest& d) noexcept -> bool {
    return std::any_of(d.begin(),d.end(),[](Byte b){return b!=0;});
}
auto release_hash(HANDLE file,Digest& digest) noexcept -> bool {
    BCRYPT_ALG_HANDLE alg{};
    BCRYPT_HASH_HANDLE hash{};
    if(BCryptOpenAlgorithmProvider(&alg,BCRYPT_SHA256_ALGORITHM,nullptr,0)!=0) return false;
    bool ok=BCryptCreateHash(alg,&hash,nullptr,0,nullptr,0,0)==0;
    LARGE_INTEGER size{};
    ok = ok && GetFileSizeEx(file,&size) && size.QuadPart>0 && size.QuadPart<=128LL*1024*1024;
    std::array<Byte,16*1024> bytes{};
    auto left=size.QuadPart;
    while(ok && left>0) {
        DWORD n{};
        ok=ReadFile(file,bytes.data(),static_cast<DWORD>(bytes.size()),&n,nullptr)!=0 &&
           n!=0 && n<=left && BCryptHashData(hash,bytes.data(),n,0)==0;
        left-=n;
    }
    ok=ok && BCryptFinishHash(hash,digest.data(),static_cast<ULONG>(digest.size()),0)==0;
    if(hash) BCryptDestroyHash(hash);
    BCryptCloseAlgorithmProvider(alg,0);
    return ok;
}
auto trusted_leaf(HANDLE file,const std::wstring& path,const Digest& wanted) noexcept -> bool {
    WINTRUST_FILE_INFO image{};
    image.cbStruct=sizeof(image);image.pcwszFilePath=path.c_str();image.hFile=file;
    WINTRUST_DATA data{};
    data.cbStruct=sizeof(data);data.dwUIChoice=WTD_UI_NONE;data.fdwRevocationChecks=WTD_REVOKE_WHOLECHAIN;
    data.dwUnionChoice=WTD_CHOICE_FILE;data.pFile=&image;
    data.dwStateAction=WTD_STATEACTION_VERIFY;data.dwProvFlags=WTD_CACHE_ONLY_URL_RETRIEVAL|WTD_REVOCATION_CHECK_CHAIN_EXCLUDE_ROOT;
    GUID action=WINTRUST_ACTION_GENERIC_VERIFY_V2;
    bool ok=false;
    if(WinVerifyTrust(nullptr,&action,&data)==ERROR_SUCCESS) {
        const auto provider=WTHelperProvDataFromStateData(data.hWVTStateData);
        const auto signer=provider?WTHelperGetProvSignerFromChain(provider,0,FALSE,0):nullptr;
        const auto cert=signer?WTHelperGetProvCertFromChain(signer,0):nullptr;
        Digest actual{}; DWORD size=static_cast<DWORD>(actual.size());
        ok=cert && cert->pCert && CertGetCertificateContextProperty(cert->pCert,CERT_SHA256_HASH_PROP_ID,actual.data(),&size) &&
           size==actual.size() && actual==wanted;
    }
    data.dwStateAction=WTD_STATEACTION_CLOSE;
    WinVerifyTrust(nullptr,&action,&data);
    return ok;
}
}
SignedPeer::SignedPeer(ImagePin pin) noexcept : pin_(std::move(pin)) {}
SignedPeer::~SignedPeer() noexcept {clear();}
void SignedPeer::clear() noexcept {
    if(process_) CloseHandle(process_);
    if(image_ && image_!=INVALID_HANDLE_VALUE) CloseHandle(image_);
    process_=nullptr;image_=nullptr;pid_=0;
}
auto SignedPeer::check(DWORD pid) noexcept -> bool {
    if(process_ && pid==pid_ && WaitForSingleObject(process_,0)==WAIT_TIMEOUT) return true;
    clear();
    if(!pid || pin_.path.empty() || !nonzero(pin_.image_sha256) || !nonzero(pin_.signer_sha256)) return false;
    if(pin_.path.size()<4 || pin_.path[1]!=L':' || pin_.path[2]!=L'\\') return false;
    process_=OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION|SYNCHRONIZE,FALSE,pid);
    if(!process_) return false;
    const auto fail=[this]() noexcept {clear();return false;};
    std::array<wchar_t,32768> running{};
    DWORD count=static_cast<DWORD>(running.size());
    if(!QueryFullProcessImageNameW(process_,0,running.data(),&count) || count!=pin_.path.size() ||
       CompareStringOrdinal(running.data(),static_cast<int>(count),pin_.path.c_str(),static_cast<int>(pin_.path.size()),TRUE)!=CSTR_EQUAL) return fail();

    // Do not share writes or rename while trusting this exact image. The
    // release installer must protect the path and its ancestors against replacement.
    image_=CreateFileW(pin_.path.c_str(),GENERIC_READ,FILE_SHARE_READ,nullptr,OPEN_EXISTING,
                       FILE_FLAG_OPEN_REPARSE_POINT|FILE_FLAG_SEQUENTIAL_SCAN,nullptr);
    if(image_==INVALID_HANDLE_VALUE) return fail();
    BY_HANDLE_FILE_INFORMATION info{};
    if(!GetFileInformationByHandle(image_,&info) || (info.dwFileAttributes&(FILE_ATTRIBUTE_REPARSE_POINT|FILE_ATTRIBUTE_DIRECTORY))) return fail();
    Digest hash{};
    if(!release_hash(image_,hash) || hash!=pin_.image_sha256 || !trusted_leaf(image_,pin_.path,pin_.signer_sha256) ||
       WaitForSingleObject(process_,0)!=WAIT_TIMEOUT) return fail();
    pid_=pid;
    return true;
}
auto SignedPeer::check_client(void* ctx,DWORD pid) noexcept -> bool {
    return ctx && static_cast<SignedPeer*>(ctx)->check(pid);
}
}
