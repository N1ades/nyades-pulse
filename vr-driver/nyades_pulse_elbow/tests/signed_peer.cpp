#include "../signed_peer.hpp"
#include <cstdio>
#include <cstdlib>
#include <string_view>
using namespace nyades::elbow::diag;
static unsigned assertions{};
#define CHECK(x) do { ++assertions; if(!(x)) {std::fprintf(stderr,"FAIL line %d: %s (%lu)\n",__LINE__,#x,GetLastError()); std::exit(2);} } while(false)

auto hex(wchar_t c) noexcept -> int {
    if(c>=L'0'&&c<=L'9') return c-L'0';
    if(c>=L'A'&&c<=L'F') return c-L'A'+10;
    if(c>=L'a'&&c<=L'f') return c-L'a'+10;
    return -1;
}
int wmain(int argc,wchar_t**argv){
    CHECK(argc==2);
    const auto sha=std::wstring_view{argv[1]};
    CHECK(sha.size()==64);
    Digest image{},not_a_signer{};
    not_a_signer[0]=1;
    for(std::size_t i=0;i<image.size();i++){
        const auto high=hex(sha[2*i]),low=hex(sha[2*i+1]);
        CHECK(high>=0 && low>=0);image[i]=static_cast<Byte>(high*16+low);
    }
    const auto pid=GetCurrentProcessId();
    std::array<wchar_t,2048> module{};
    const auto size=GetModuleFileNameW(nullptr,module.data(),static_cast<DWORD>(module.size()));
    CHECK(size>0 && size<module.size());
    const std::wstring name{module.data(),size};
    {
        SignedPeer no_enrollment{{name,image,{}}};
        CHECK(!no_enrollment.check(pid));
    }
    {
        SignedPeer same_bits_but_unsigned{{name,image,not_a_signer}};
        CHECK(!same_bits_but_unsigned.check(pid));
        CHECK(!same_bits_but_unsigned.check(pid));
    }
    {
        image[0]^=1;
        SignedPeer wrong_image{{name,image,not_a_signer}};
        CHECK(!wrong_image.check(pid));
        CHECK(!wrong_image.check(0));
    }
    CHECK(!SignedPeer::check_client(nullptr,pid));
    std::printf("PASS Authenticode release peer gate: %u assertions, unsigned fixture refused\n",assertions);
}
