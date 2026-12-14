#include "../sidecar.hpp"
#include "../diagnostic_wire.hpp"
#include <cstdio>
#include <cstdlib>
#include <fstream>
#include <filesystem>
#include <iterator>
using namespace nyades::elbow;
using nyades::elbow::diag::qpc_now;
static unsigned assertions{};
#define CHECK(x) do { ++assertions; if(!(x)) {std::fprintf(stderr,"FAIL line %d: %s (%lu)\n",__LINE__,#x,GetLastError()); std::exit(2);} } while(false)

auto read(const std::filesystem::path& file) -> std::string {
    std::ifstream input(file,std::ios::binary);
    return {std::istreambuf_iterator<char>(input),std::istreambuf_iterator<char>()};
}
template<class T> auto until(T f,DWORD ms=3000) -> bool {
    const auto stop=GetTickCount64()+ms; do { if(f()) return true; Sleep(5); } while(GetTickCount64()<stop);
    return false;
}
int wmain(int argc,wchar_t**argv) {
    CHECK(argc==2 || argc==3);
    const std::filesystem::path folder=argv[1];
    CHECK(folder.is_absolute() && std::filesystem::is_directory(folder));
    const auto current=folder/current_sidecar, previous=folder/previous_sidecar;
    Trace trace{true};
    Sidecar sidecar{trace,folder.native()};
    if(argc==3){
        CHECK(std::wcscmp(argv[2],L"abrupt")==0);
        trace.record({qpc_now(),42,0,0,Event::Factory,Reason::None,{}});
        trace.record({qpc_now(),43,0,0,Event::Register,Reason::HostRejected,Hand::Left});
        sidecar.start();
        CHECK(until([&]{return read(current).find("host_rejected")!=std::string::npos;}));
        ExitProcess(42); // This fixture deliberately skips C++ destructors, like a crash.
    }
    CHECK(approved_runtime_sidecar_directory().empty()); // Never bind this test to user profile.
    trace.record({qpc_now(),11,0,0,Event::Factory,Reason::WrongInterface,{}});
    trace.record({qpc_now(),12,0,0,Event::DriverInit,Reason::InitFailed,{}});
    CHECK(sidecar.startup_failure()); // Factory/Init failed; no tracked device index exists.
    const auto old=read(current);
    CHECK(old.find("init_failed")!=old.npos && old.find("wrong_interface")!=old.npos);
    auto dest=folder/L"child profile - isolated";
    CHECK(std::filesystem::create_directory(dest));
    CHECK(std::filesystem::copy_file(current,dest/current_sidecar));
    std::array<wchar_t,32768> exe{};
    const auto n=GetModuleFileNameW(nullptr,exe.data(),static_cast<DWORD>(exe.size()));
    CHECK(n>0 && n<exe.size());
    const auto own=std::wstring(exe.data(),n);
    auto args=L"\""+own+L"\" \""+dest.native()+L"\" abrupt";
    STARTUPINFOW si{};si.cb=sizeof(si);PROCESS_INFORMATION pi{};
    CHECK(CreateProcessW(own.c_str(),args.data(),nullptr,nullptr,FALSE,CREATE_NO_WINDOW,nullptr,nullptr,&si,&pi));
    CloseHandle(pi.hThread);
    CHECK(WaitForSingleObject(pi.hProcess,5000)==WAIT_OBJECT_0);
    DWORD code{};CHECK(GetExitCodeProcess(pi.hProcess,&code) && code==42);CloseHandle(pi.hProcess);
    const auto crash=read(dest/current_sidecar);
    CHECK(crash.find("host_rejected")!=crash.npos && crash.find("\"seq\":\"43\"")!=crash.npos && crash.back()=='\n');
    CHECK(read(dest/previous_sidecar)==old);

    Trace next{true};
    Sidecar restarted{next,folder.native()};
    next.record({qpc_now(),58,0,0,Event::Factory,Reason::None,{}});
    restarted.start();
    CHECK(until([&]{
       const auto content=read(current);
       return content!=old && content.find("\"seq\":\"58\"")!=content.npos;
    }));
    CHECK(read(previous)==old);
    {Trace unrelated{true}; Sidecar competing{unrelated,folder.native()};
      unrelated.record({qpc_now(),666,0,0,Event::Factory,Reason::None,{}});
      CHECK(!competing.startup_failure());
      CHECK(read(current).find("\"seq\":\"666\"")==std::string::npos);}
    CHECK(!std::filesystem::exists(folder/temporary_sidecar));
    for(Tick i=1;i<=2000;++i) next.record({qpc_now(),i,0,0,Event::PoseRejected,Reason::InvalidSignatureOrFrame,{}});
    CHECK(until([&]{const auto s=read(current);return s.find("\"seq\":\"2000\"")!=s.npos;}));
    restarted.stop();
    const auto final=read(current);
    CHECK(final.size()<=32768 && !final.empty() && final.back()=='\n');
    CHECK(final.find("\"seq\":\"58\"")!=final.npos && final.find("\"seq\":\"2000\"")!=final.npos);
    CHECK(read(previous)==old);
    next.start(); // Same instance and same process, new provider lifetime.
    next.record({qpc_now(),59,0,0,Event::DriverInit,Reason::None,{}});
    restarted.start();
    CHECK(until([&]{return read(current).find("\"seq\":\"59\"")!=std::string::npos;}));
    restarted.stop();
    CHECK(read(previous)==final); // A later Init cannot destroy just-ended run.
    CHECK(approved_runtime_sidecar_directory(SidecarProfile::Health).empty());
    const auto health_dir=folder/L"health-only fixture";
    CHECK(std::filesystem::create_directory(health_dir));
    Trace public_health{TraceMode::Health};
    Sidecar compact{public_health,health_dir.native()};
    public_health.record({qpc_now(),113137,21,78,Event::Factory,Reason::WrongInterface,Hand::Left,91,92,93});
    public_health.record({qpc_now(),7317,17,141,Event::PoseAccepted,Reason::Valid,Hand::Left,11,45,87});
    CHECK(compact.startup_failure());
    const auto health_log=read(health_dir/current_sidecar);
    CHECK(health_log.size()<16384 && health_log.find("nyades-elbow-health/v1")!=health_log.npos);
    CHECK(health_log.find("wrong_interface")!=health_log.npos && health_log.find("created_qpc_ns")==health_log.npos);
    CHECK(health_log.find("pose_accepted")==health_log.npos && health_log.find("113137")==health_log.npos);
    std::printf("PASS bounded startup + crash-surviving sidecar: %u assertions, isolated directory only\n",assertions);
}
