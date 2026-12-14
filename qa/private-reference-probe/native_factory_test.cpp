#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <openvr_driver.h>
#include <cstdio>
using Factory=void*(*)(const char*,int*) noexcept;
int wmain(int argc,wchar_t** argv){
    if(argc!=2)return 64;
    HMODULE h=LoadLibraryExW(argv[1],nullptr,LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR|LOAD_LIBRARY_SEARCH_SYSTEM32);
    if(!h)return 2;
    auto raw=GetProcAddress(h,"HmdDriverFactory");
    if(!raw){FreeLibrary(h);return 3;}
#pragma warning(suppress:4191)
    const auto factory=reinterpret_cast<Factory>(raw);
    if(!factory){FreeLibrary(h);return 4;}
    int valid=-1,bad=-1;
    const auto forbidden=factory(vr::IServerTrackedDeviceProvider_Version,&valid);
    const auto wrong=factory("not an interface",&bad);
    FreeLibrary(h);
    if(forbidden || wrong || valid!=vr::VRInitError_Init_InterfaceNotFound || bad!=vr::VRInitError_Init_InterfaceNotFound)return 5;
    std::puts("PASS exact private DLL refuses activation outside pinned vrserver (no SteamVR loaded)");
    return 0;
}
