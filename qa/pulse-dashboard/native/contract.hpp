#pragma once
#include <algorithm>
#include <array>
#include <bit>
#include <cmath>
#include <cstdint>
#include <cstddef>
#include <cstdio>
#include <deque>
#include <limits>
#include <optional>
#include <string>
#include <vector>
#include <openvr.h>
namespace ny {
using u32=std::uint32_t;
using u64=std::uint64_t;
struct Vec {float x,y,z;};
struct Estimate {
    u32 state,n;
    Vec shoulder,point,choices[8];
    float spread_m;
    u32 oldest_age_ms;
};
struct Snapshot {
    u64 epoch,source_ms;
    u32 side,observed;
    Vec head,hand,waist;
    u32 optical_age_ms,d3_age_ms,waist_age_ms;
    Estimate views[3];
};
static_assert(sizeof(Estimate)==136 && offsetof(Estimate,oldest_age_ms)==132);
static_assert(sizeof(Snapshot)==480 && offsetof(Snapshot,views)==72);
static_assert(std::endian::native==std::endian::little && sizeof(void*)==8 && sizeof(float)==4);
static_assert(sizeof(vr::VREvent_t)==64 && sizeof(vr::TrackedDevicePose_t)==80);
enum State:u32 {Missing,NeedWaist,NeedWatch,Many,Bound,Stale,Inferred};
constexpr u32 Hmd=1,Hand=2,Waist=4,Watch=8,Invalid=UINT32_MAX;
struct Optical {u64 epoch;u32 side,age;Vec head,hand,right,up,forward;};
struct Result {u32 ok; Vec shoulder,elbow;};
static_assert(sizeof(Optical)==80 && offsetof(Optical,head)==16 && sizeof(Result)==28);
extern "C" Result nyades_baseline(Optical optical);
// A stack argument in the current process only. Never accepted on the IPC
// channel: V1 remains 480 bytes with raw controller endpoints exclusively.
struct SkeletalPreview {
    Optical optical;
    u64 observed_ms,accepted_ms,epoch,origin;
    u32 selected,index,side,level;
    Vec position;
};
static_assert(sizeof(SkeletalPreview)==144 && offsetof(SkeletalPreview,selected)==112 &&
    offsetof(SkeletalPreview,position)==128);
extern "C" Result nyades_skeletal_preview(SkeletalPreview value);
struct SkeletalWrist {
    Vec position;
    vr::EVRSkeletalTrackingLevel level;
    vr::VRInputValueHandle_t origin;
};
struct MatchedWrist {
    SkeletalWrist wrist;
    Result result;
    u64 epoch,time;
    u32 side;
};
constexpr float W=1600, H=1000;
struct Pt {float x,y;};
enum Control {None, Live, Demo, Replay, Base, Torso, Hybrid, Compare, Left, Right, TurnHome, Front, Top, TurnLeft, TurnRight, Trace, Locus, Pause, Scrub, Total, RecoverBase, RecoverDemo};
struct Rect {float x,y,w,h;};
struct Ui {
    bool demo=false,clip=false,standalone=false,top=false,paused=false,trace=false,locus=false;
    u32 side=0,mode=0,liveSide=0,liveMode=0;
    int orbit=0;
    bool oblique=true;
    float heading=0;
    Control hot=None,pressed=None;
    u32 owner=Invalid,cursor=Invalid,at=0;
    std::deque<std::pair<u64,Vec>> trail;
    u64 epoch=0;
    std::optional<Snapshot> snap;
    // Not wire data; attached to exactly one raw optical observation.
    std::optional<MatchedWrist> wrist;
    std::optional<Snapshot> drawing()const;
    Control recovery()const;
    bool supportsTrace()const;
    void cancel();
    void drop();
    void sample(std::optional<Snapshot> s,u64 now,std::optional<MatchedWrist> value={});
    void event(const vr::VREvent_t& event);
    void tick(u32 ms);
};
Rect rect(Control c);
Control hit(Pt p,bool demo);
Pt project(Vec pos,Vec head,bool top);
Snapshot fixture(u32 side,u32 ms);
std::optional<Snapshot> validated(Snapshot s,u32 side,u64 now);
float distance(Vec a,Vec b);
constexpr u32 PERIOD=9000;
}
