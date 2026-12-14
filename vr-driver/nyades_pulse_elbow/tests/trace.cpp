#include "../trace.hpp"
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <string_view>
#include <string>
using namespace nyades::elbow;
static unsigned assertions{};
#define CHECK(x) do { ++assertions; if(!(x)) {std::fprintf(stderr,"FAIL line %d: %s\n",__LINE__,#x); std::exit(2);} } while(false)

int main() {
    Trace q{true},off{};
    char large[32*1024]{};
    q.record({100*ms,23,93*ms,7,Event::PoseRejected,Reason::Jump,Hand::Left});
    q.dump(large,sizeof(large));
    std::string_view x{large};
    CHECK(x.find("\"schema\":\"nyades-elbow-trace/v1\"")!=x.npos);
    CHECK(x.find("\"seq\":\"23\"")!=x.npos && x.find("\"age_ms\":7")!=x.npos);
    CHECK(x.find("\"event\":\"pose_rejected\"")!=x.npos && x.find("\"reason\":\"jump\"")!=x.npos);
    CHECK(x.find("\"qpc_ns\":\"100000000\"")!=x.npos && x.find("\"origin_epoch\":\"7\"")!=x.npos);
    off.record({100*ms,23,93*ms,7,Event::PoseRejected,Reason::Jump,Hand::Left});
    off.dump(large,sizeof(large)); x=large;
    CHECK(x.find("\"enabled\":false")!=x.npos && x.find("pose_rejected")==x.npos);
    for(Tick i=1;i<=360;++i)q.record({1000*ms+251*ms*i,i,0,0,Event::Pipe,Reason::InvalidSignatureOrFrame,{}});
    q.dump(large,sizeof(large));x=large;
    CHECK(x.find("\"seq\":\"360\"")!=x.npos && x.find("\"seq\":\"233\"")!=x.npos);
    CHECK(x.find("\"seq\":\"232\"")==x.npos && x.find("\"dropped\":\"233\"")!=x.npos);
    CHECK(x.find("invalid_signature_or_frame")!=x.npos);
    CHECK(x.find("nonce")==x.npos && x.find("coordinates")==x.npos && x.find("public_key")==x.npos);
    CHECK(x.find("\"age_ms\":null")!=x.npos && x.back()=='\n');
    char tiny[2]={'x','x'};q.dump(tiny,1);CHECK(tiny[0]==0 && tiny[1]=='x');q.dump(nullptr,0);
    for(std::uint32_t n=1;n<500;++n){
        q.dump(large,n);
        const std::string_view b{large};
        CHECK(b.size()<n && (b.empty()||b.back()=='\n'));
    }
    const auto run_of=[](Trace& t) {
        char b[384]{};t.dump(b,sizeof(b));
        const auto str=std::string_view(b);
        constexpr auto p=std::string_view("\"provider_run\":\"");
        const auto at=str.find(p);
        CHECK(at!=str.npos && str.size()>=at+p.size()+32);
        return std::string(str.substr(at+p.size(),32));
    };
    const auto prior=run_of(q);q.start();CHECK(run_of(q)!=prior);
    q.dump(large,sizeof(large)); x=large;
    CHECK(x.find("\"created_utc_ms\":0") == x.npos && x.find("\"created_qpc_ns\":\"0\"")==x.npos);
    for(Tick i=1;i<=100;++i)q.record({i,0,0,0,Event::Factory,Reason::WrongInterface,{}});
    q.record({2,0,0,0,Event::DriverInit,Reason::InitFailed,{}});
    for(Tick i=1;i<=360;++i)q.record({1000*ms+251*ms*i,i,0,0,Event::Pipe,Reason::InvalidSignatureOrFrame,{}});
    for(Tick n=1;n<=5;++n)q.record({100000*ms+n,n,0,0,Event::Pipe,Reason::ClientVerified,{}});
    q.dump(large,sizeof(large));x=large;
    CHECK(x.find("\"startup\":2")!=x.npos && x.find("\"repeat\":5")!=x.npos && x.find("\"repeat\":100")!=x.npos && x.find("wrong_interface")!=x.npos && x.find("init_failed")!=x.npos);
    auto lines=std::size_t{};
    for(const auto ch:x) if(ch=='\n') ++lines;
    const auto head=x.find("\"kept\":");CHECK(head!=x.npos);
    CHECK(static_cast<std::size_t>(std::strtoul(x.data()+head+7,nullptr,10))==lines-1);
    std::printf("PASS bounded redacted trace JSONL: %u assertions\n",assertions);
}
