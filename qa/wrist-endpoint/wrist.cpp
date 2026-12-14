#include "mocks.hpp"
// Instantiate against the exact IVRInput_012 vtable as a type check. No real
// IVRInput object, loader, manifest installation, headset or action set exists.
std::optional<SkeletalWrist> signature(WristReader& r, IVRInput& input, IVRSystem& sys,
    const ControllerRaw& raw, u64 (*ticks)()) {return r.read(input,sys,raw,ticks);}
namespace ny {
extern "C" Result nyades_skeletal_preview(SkeletalPreview value){
    assert(value.selected==3 && value.index==3 && value.observed_ms+1==value.accepted_ms);
    assert(value.epoch==value.optical.epoch && value.side==value.optical.side && value.optical.age==1);
    assert(value.origin && value.level && distance(value.position,value.optical.hand)<=.30f);
    return {1,{},value.position};
}
}
int main(){
    int n=0;
    for(u32 side=0;side<2;side++){
        FakeInput input;input.side=side;
        FakeSystem sys;sys.side=side;
        WristReader reader;
        ControllerRaw raw{31,100,side,3,{}};
        auto clock=[&](){return raw.observedMs+1;};
        auto sign=input.sign();
        auto wrist=Vec{sign*.71f,1.39f,.07f};
        for(int deg=-180;deg<=180;deg++){
            const auto theta=float(deg)*std::numbers::pi_v<float>/180.f;
            const auto local=sign*.05f;
            raw.pose=pose(theta,{wrist.x-std::cos(theta)*local,wrist.y,wrist.z+std::sin(theta)*local});
            input.world=raw.pose;
            auto got=reader.read(input,sys,raw,clock);
            assert(got && got->origin==input.source && distance(got->position,wrist)<1.e-6f);
            assert(got->level==(side?VRSkeletalTracking_Full:VRSkeletalTracking_Partial));
            ++n;raw.observedMs+=10;
        }
        assert(input.updates==361 && input.poses==361 && input.bones==361);
        {
            WristReader own;
            Optical p{raw.epoch,side,0,{0,1.62f,0},column(raw.pose,3),{1,0,0},{0,1,0},{0,0,-1}};
            auto eye=readEndpoint(own,input,sys,raw,clock,p);
            assert(eye && distance(eye->result.elbow,wrist)<1.e-6f && distance(eye->wrist.position,wrist)<1.e-6f);++n;
            auto bad=p; bad.epoch++;own.reset();
            assert(!readEndpoint(own,input,sys,raw,clock,bad));++n;
            bad=p;bad.side=1-side;own.reset();
            assert(!readEndpoint(own,input,sys,raw,clock,bad));++n;
            bad=p;bad.hand.z+=.02f;own.reset();
            assert(!readEndpoint(own,input,sys,raw,clock,bad));++n;
        }
        // Pose and controller need not coincide. Composition starts at the same
        // skeletal action, never at the raw controller pose.
        input.world.mDeviceToAbsoluteTracking.m[1][3]+=.02f;
        auto moved=reader.read(input,sys,raw,clock);
        assert(moved && std::abs(moved->position.y-wrist.y-.02f)<1.e-5f);++n;
        assert(!reader.read(input,sys,raw,clock));++n;
        raw.observedMs+=10; ++input.source; // new reader fence on a source transition
        assert(!reader.read(input,sys,raw,clock));++n;
        raw.observedMs+=10;assert(reader.read(input,sys,raw,clock));++n;
        raw.observedMs+=10;assert(!reader.read(input,sys,raw,[&](){return raw.observedMs+81;}));++n;
        raw.observedMs+=10;assert(!reader.read(input,sys,raw,[&](){return raw.observedMs-1;}));++n;
        for(int i=1;i<=int(Flaw::MidLevel);i++){
            reader.reset();input.fault=sys.fault=static_cast<Flaw>(i); raw.observedMs+=10;
            if(reader.read(input,sys,raw,clock)){std::printf("accepted fault %d\n",i);return 20+i;}
            ++n;
        }
    }
    std::printf("PASS: %d wrist checks; yaw -180..180 on each side, mismatches and stale input\n",n);
}
