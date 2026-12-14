// Diagnostic packets, not sensor access. No OpenVR DLL is linked.
#include "inbox.hpp"
#include <cassert>
namespace ny {
extern "C" FrameBytes nyades_replay(u32, u32) { return {}; }
void push(Inbox& b, Snapshot s,u64 now) {
    auto packet=std::bit_cast<FrameBytes>(s);
    b.push(packet.bytes.data(),113,now);
    b.push(packet.bytes.data()+113,367,now);
}
}
int main(){
    using namespace ny;
    int bad=0;
    auto check=[&](bool ok,const char* why){if(!ok){bad++;std::printf("FAIL: %s\n",why);}};
    for(u32 side=0;side<2;side++){
        Inbox b;
        auto raw=fixture(side,4500);
        auto local=raw;local.epoch=42;local.observed=Hmd|Hand;
        raw.epoch=99;raw.source_ms=1005;raw.optical_age_ms=40;
        push(b,raw,1006);check(!b.match(local,1007,1000),"optical pre-rebind data");
        raw.source_ms=1010;raw.optical_age_ms=0;raw.d3_age_ms=50;
        push(b,raw,1011);check(!b.match(local,1012,1000),"watch pre-rebind data");
        raw.source_ms=1014;raw.d3_age_ms=0;raw.views[2].oldest_age_ms=31;
        push(b,raw,1016);check(!b.match(local,1017,1000),"oldest pre-rebind evidence");
        raw.source_ms=1040;raw.views[2].oldest_age_ms=0;
        push(b,raw,1041);check(bool(b.match(local,1041,1000)),"fresh recovery");
        raw.source_ms=1030;push(b,raw,1042);check(!b.match(local,1042,1000),"out-of-order #1");
        raw.source_ms=1031;push(b,raw,1043);check(!b.match(local,1043,1000),"out-of-order #2");
        raw.source_ms=1050;raw.optical_age_ms=20;push(b,raw,1050);
        check(!b.match(local,1050,1000),"newly packed old observation");
        raw.source_ms=1060;raw.optical_age_ms=0;push(b,raw,1060);
        check(bool(b.match(local,1060,1000)),"actual next sample");
        raw.views[0].point.x+=.10f;push(b,raw,1061);
        check(!b.match(local,1061,1000),"conflicting duplicate");
        raw.source_ms=1070;push(b,raw,1070);Ui ui;ui.side=side;ui.trace=true;
        ui.sample(b.match(local,1070,1000),1070);
        raw.epoch=100;raw.source_ms=1080;push(b,raw,1080);
        ui.sample(b.match(local,1080,1000),1080);
        check(ui.snap && ui.trail.size()==1,"remote epoch line across origins");
        raw.epoch=99;raw.source_ms=1090;push(b,raw,1090);
        check(!b.match(local,1090,1000),"old epoch resurrection");
        raw.epoch=101;raw.source_ms=1096;push(b,raw,1096);
        check(bool(b.match(local,1096,1000)),"new epoch recovery");
        FrameBytes zero{};b.push(zero.bytes.data(),zero.bytes.size(),1100);
        push(b,raw,1101);check(!b.match(local,1101,1000),"pre-withdrawal replay");
        raw.epoch=102;raw.source_ms=1125;push(b,raw,1125);
        check(bool(b.match(local,1125,1000)),"post-withdrawal recovery");
        for(u32 at : {4500U,7500U}){
            auto coupled=fixture(side,at);
            coupled.source_ms=1080;
            coupled.waist_age_ms=coupled.views[2].oldest_age_ms=79;
            auto atLimit=validated(coupled,side,1081);
            auto beyond=validated(coupled,side,1082);
            check(atLimit && beyond && !sameCoverage(*atLimit,*beyond),"redraw after expiry");
            check(atLimit && hasModel(atLimit->views[2].state),"waist at inclusive boundary");
            check(beyond && !hasModel(beyond->views[1].state) && beyond->views[2].state==Stale &&
                !beyond->views[2].n && empty(beyond->views[2].point) && hasPoint(beyond->views[0].state),
                "expired waist must withdraw derived pose and choices");
            coupled.observed&=~Waist;
            coupled.waist_age_ms=Invalid;
            auto without=validated(coupled,side,1082);
            check(without && hasModel(without->views[2].state),"originally waist-free D3 may remain");
        }
    }
    if(!bad)std::puts("PASS: 44 TTL and split-packet ordering, generation, rebind, trail and withdrawal checks");
    return bad;
}
