#include "../gate.hpp"
#include <cstdio>
#include <cstdlib>
#include <limits>
using namespace nyades::elbow;
static unsigned assertions{};
#define CHECK(x) do { ++assertions; if(!(x)) {std::fprintf(stderr,"FAIL line %d: %s\n",__LINE__,#x); std::exit(2);} } while(false)

struct Fixture {
    // Fixture bounds, NOT measured D3 latency / deployment defaults.
    Tick now=1000*ms;
    Evidence ev{{Hand::Left,1,1,2,3,4,5,6},Claim::VerifiedHardware,true,true,true,true,true};
    Gate g{{80*ms,80*ms,120*ms,115*ms,4*ms}};
    auto make(Tick at, Tick last_imu, Tick seq=1) const -> Frame {
        return {ev.lease,seq,at,at,last_imu-2*ms,last_imu,last_imu+ms,at,
                Reference::UpperArmTracker,{-.3,1.35,-.4},{0,0,.6,.8},{0.,1.65,0.},{-.42,1.16,-.51}};
    }
    void arm() { CHECK(g.begin(ev,now)); now+=10*ms; }
    void live() { arm(); CHECK(g.offer(make(now,now-3*ms),ev,now)); CHECK(g.next(ev,now)); CHECK(g.view(now)); }
};
template<class Edit> void reject(Edit change) {
    Fixture f; f.live(); f.now+=10*ms;
    auto p=f.make(f.now,f.now-3*ms,2); change(p,f);
    CHECK(!f.g.offer(p,f.ev,f.now)); CHECK(!f.g.next(f.ev,f.now)); CHECK(!f.g.view(f.now));
}
int main() {
    // A real estimate crosses the gate; it is not shown before host submission.
    { Fixture f; f.arm(); auto a=f.make(f.now,f.now-3*ms);
      CHECK(f.g.offer(a,f.ev,f.now)); CHECK(!f.g.view(f.now)); CHECK(f.g.next(f.ev,f.now)); CHECK(f.g.view(f.now));
      CHECK(!f.g.next(f.ev,f.now+ms)); CHECK(f.g.view(f.now+ms)); }
    { Fixture f; f.ev.lease.hand=Hand::Right; f.live(); }
    { Fixture f; auto old=f.make(f.now-1,f.now-3*ms); f.arm(); CHECK(!f.g.offer(old,f.ev,f.now)); }
    { Fixture f; f.ev.claim=Claim::Demonstration; CHECK(!f.g.begin(f.ev,f.now)); }
    // Same 600 observations can describe two elbows ~13 cm apart: no guarantee, no frame.
    { Fixture f; f.ev.claim=Claim::Ambiguous; CHECK(!f.g.begin(f.ev,f.now)); }
    for (auto bad : {&Evidence::authenticated,&Evidence::on_wrist,&Evidence::mapped_time,
                     &Evidence::independent_origin,&Evidence::exclusive_role}) {
        { Fixture f; f.ev.*bad=false; CHECK(!f.g.begin(f.ev,f.now)); }
        { Fixture f; f.live(); f.ev.*bad=false; CHECK(!f.g.next(f.ev,f.now+ms)); CHECK(!f.g.view(f.now+ms)); }
    }
    // Batch cadence is independent of render ticks. Do not copy the render clock into the IMU field.
    { Fixture f; f.arm(); const Tick imu=f.now-3*ms;
      for(Tick t=0;t<=100;t+=5) {auto a=f.make(f.now+t*ms,imu,1+t);
        CHECK(f.g.offer(a,f.ev,f.now+t*ms)); CHECK(f.g.next(f.ev,f.now+t*ms)); }
      auto new_batch=f.make(f.now+105*ms,imu+102*ms,107);
      CHECK(f.g.offer(new_batch,f.ev,f.now+105*ms)); CHECK(f.g.next(f.ev,f.now+105*ms)); }
    { Fixture f; f.arm(); const Tick imu=f.now-3*ms;
      for(Tick t=0;t<=115;t+=5) {auto a=f.make(f.now+t*ms,imu,1+t);
        const auto accepted=t<113;
        CHECK(f.g.offer(a,f.ev,f.now+t*ms)==accepted);
        CHECK(f.g.next(f.ev,f.now+t*ms).has_value()==accepted); }
      auto fresh=f.make(f.now+120*ms,imu+114*ms,123);
      CHECK(!f.g.offer(fresh,f.ev,f.now+120*ms)); }
    { Fixture f; f.live(); CHECK(f.g.view(f.now+80*ms-1)); CHECK(!f.g.view(f.now+80*ms));
      CHECK(!f.g.next(f.ev,f.now+80*ms)); CHECK(!f.g.view(f.now)); }
    { Fixture f; f.live(); CHECK(!f.g.next(f.ev,f.now-1)); CHECK(!f.g.view(f.now)); }
    { Fixture f; f.live(); f.g.stop(); CHECK(!f.g.begin(f.ev,f.now+ms));
      ++f.ev.lease.generation; CHECK(f.g.begin(f.ev,f.now+ms)); auto before=f.make(f.now,f.now-3*ms);
      CHECK(!f.g.offer(before,f.ev,f.now+ms)); CHECK(!f.g.next(f.ev,f.now+ms)); }
    { Fixture f; f.live(); auto old=f.make(f.now,f.now-3*ms,99);
      ++f.ev.lease.channel; ++f.ev.lease.watch_session; f.g.next(f.ev,f.now+ms);
      CHECK(!f.g.view(f.now+ms)); CHECK(f.g.begin(f.ev,f.now+ms));
      CHECK(!f.g.offer(old,f.ev,f.now+ms)); }
    reject([](Frame& p,Fixture&){p.reference=Reference::Wrist;});
    reject([](Frame& p,Fixture&){p.reference=Reference::Joint;});
    reject([](Frame& p,Fixture&){p.lease.hand=Hand::Right;});
    reject([](Frame& p,Fixture&){++p.lease.optical_epoch;});
    reject([](Frame& p,Fixture&){++p.lease.origin_epoch;});
    reject([](Frame& p,Fixture&){++p.lease.mount_profile;});
    reject([](Frame& p,Fixture&){++p.lease.watch_stream;});
    reject([](Frame& p,Fixture&){++p.lease.watch_session;});
    reject([](Frame& p,Fixture&){p.sequence=1;});
    reject([](Frame& p,Fixture&){p.optical-=10*ms;p.fused=p.optical;});
    reject([](Frame& p,Fixture&){p.emitted-=1;});
    reject([](Frame& p,Fixture&){p.fused+=1;});
    reject([](Frame& p,Fixture&){p.imu_lower-=8*ms;});
    reject([](Frame& p,Fixture&){p.imu_upper=p.fused+1;});
    reject([](Frame& p,Fixture&){p.packet_arrival=p.fused+1;});
    reject([](Frame& p,Fixture&){p.packet_arrival-=1;p.imu_upper=p.packet_arrival+1;});
    reject([](Frame& p,Fixture&){p.raw_position_m[0]=std::numeric_limits<double>::quiet_NaN();});
    reject([](Frame& p,Fixture&){p.raw_rotation_xyzw={0.,0.,0.,0.};});
    reject([](Frame& p,Fixture&){p.raw_position_m={1e12,-1e12,1e12};});
    reject([](Frame& p,Fixture&){p.raw_position_m={1.2,1.65,-.3};});
    reject([](Frame& p,Fixture&){p.raw_head_m={1.3,1.65,0.};});
    reject([](Frame& p,Fixture&){p.raw_wrist_m=p.raw_position_m;});
    reject([](Frame& p,Fixture&){p.raw_position_m[0]-=.149;});
    reject([](Frame& p,Fixture&){p.raw_rotation_xyzw={0.,0.,-.8,.6};});
    { Fixture f; f.live(); auto a=f.make(f.now+10*ms,f.now+7*ms,2); a.raw_position_m[0]-=.03;
      a.raw_rotation_xyzw={0.,0.,-.6,-.8}; CHECK(f.g.offer(a,f.ev,f.now+10*ms)); CHECK(f.g.next(f.ev,f.now+10*ms)); }
    std::printf("PASS transport gate: %u assertions, no runtime or watch I/O\n",assertions);
}
