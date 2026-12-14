#include "../trace.hpp"
#include <cstdio>
#include <cstdlib>
#include <string_view>
using namespace nyades::elbow;
static unsigned assertions{};
#define CHECK(x) do { ++assertions; if(!(x)) {std::fprintf(stderr,"FAIL line %d: %s\n",__LINE__,#x); std::exit(2);} } while(false)

int main() {
    Trace health{TraceMode::Health};
    health.record({100*ms,321,93*ms,3009,Event::Factory,Reason::WrongInterface,Hand::Left,40,41,3007});
    health.record({101*ms,322,93*ms,3009,Event::DriverInit,Reason::InitFailed,Hand::Left,40,41,3007});
    health.record({102*ms,323,93*ms,3009,Event::Pipe,Reason::SignedDiagnostic,Hand::Left,40,41,3007});
    health.record({103*ms,324,93*ms,3009,Event::Pipe,Reason::PeerRejected,Hand::Left,40,41,3007});
    health.record({104*ms,325,93*ms,3009,Event::PoseAccepted,Reason::Valid,Hand::Left,40,41,3007});
    health.record({105*ms,326,93*ms,3009,Event::PoseRejected,Reason::Jump,Hand::Left,40,41,3007});
    health.record({106*ms,327,93*ms,3009,Event::PoseWithdrawn,Reason::Lost,Hand::Left,40,41,3007});
    health.record({107*ms,328,93*ms,3009,Event::Standby,Reason::Paused,Hand::Left,40,41,3007});
    char output[32768]{};
    health.dump(output,sizeof(output));
    auto content=std::string_view(output);
    CHECK(content.find("\"schema\":\"nyades-elbow-health/v1\"")!=content.npos);
    CHECK(content.find("\"enabled\":true")!=content.npos && content.find("\"elapsed_ms\"")!=content.npos);
    for(const auto visible : {"wrong_interface","init_failed","peer_rejected","standby","left"})
        CHECK(content.find(visible)!=content.npos);
    for(const auto hidden : {"signed_diagnostic","pose_accepted","pose_rejected","pose_withdrawn",
                              "\"seq\"","\"qpc_ns\"","\"origin_epoch\"","\"channel_epoch\"","created_utc_ms","\"age_ms\"","3009","3007"})
        CHECK(content.find(hidden)==content.npos);
    for(Tick i=1;i<=200;++i) health.record({i*500*ms,7,5,0,Event::Pipe,Reason::Disconnected,{}});
    health.dump(output,sizeof(output)); content=output;
    CHECK(content.size()<16384 && content.back()=='\n');
    CHECK(content.find("\"kept\":66")!=content.npos && content.find("\"startup\":2")!=content.npos);
    CHECK(content.find("wrong_interface")!=content.npos && content.find("init_failed")!=content.npos);
    std::printf("PASS public health-only journal allowlist and cap: %u assertions\n",assertions);
}
