#pragma once
#include "model.hpp"
#include <cstring>
#include <string_view>
namespace ny {
inline Vec column(const vr::TrackedDevicePose_t& p,unsigned c){
    auto& m=p.mDeviceToAbsoluteTracking.m;
    return {m[0][c],m[1][c],m[2][c]};
}
inline bool validPose(const vr::TrackedDevicePose_t& p){
    if(!p.bPoseIsValid || !p.bDeviceIsConnected || p.eTrackingResult!=vr::TrackingResult_Running_OK)return false;
    auto x=column(p,0),y=column(p,1),z=column(p,2);
    return finite(column(p,3)) && std::abs(dot(x,x)-1)<.02f && std::abs(dot(y,y)-1)<.02f && std::abs(dot(z,z)-1)<.02f &&
        std::abs(dot(x,y))<.01f && std::abs(dot(x,z))<.01f && std::abs(dot(y,z))<.01f && dot(cross(x,y),z)>.99f;
}

struct ControllerRaw {
    u64 epoch, observedMs;
    u32 side, index;
    vr::TrackedDevicePose_t pose;
};
// Injectable only for a caller that owns its own action set. No registration,
// bindings, polling by default, global OpenVR state or hand/grip offsets.
// Action state is a sample, not the time of a physical sensor exposure.
class WristReader final {
    u64 epoch{},last{},origin{};
    u32 side=Invalid,index=Invalid;
    template<class System>
    static bool matches(System& sys,const ControllerRaw& raw){
        using namespace vr;
        auto role=raw.side?TrackedControllerRole_RightHand:TrackedControllerRole_LeftHand;
        auto other=raw.side?TrackedControllerRole_LeftHand:TrackedControllerRole_RightHand;
        return raw.index && raw.index<k_unMaxTrackedDeviceCount &&
            sys.GetTrackedDeviceIndexForControllerRole(role)==raw.index &&
            sys.GetTrackedDeviceIndexForControllerRole(other)!=raw.index &&
            sys.GetControllerRoleForTrackedDeviceIndex(raw.index)==role &&
            sys.GetTrackedDeviceClass(raw.index)==TrackedDeviceClass_Controller &&
            sys.IsTrackedDeviceConnected(raw.index);
    }
    static bool validBone(const vr::VRBoneTransform_t& b){
        const auto& q=b.orientation;
        const auto& v=b.position.v;
        return std::abs(q.w*q.w+q.x*q.x+q.y*q.y+q.z*q.z-1.f)<.02f &&
            std::isfinite(v[3]) && dot({v[0],v[1],v[2]},{v[0],v[1],v[2]})<=.25f;
    }
    template<class Input>
    static bool schema(Input& input,vr::VRActionHandle_t a,u32 hand){
        using namespace vr;
        u32 n=0;
        if(input.GetBoneCount(a,&n)!=VRInputError_None || n!=31)return false;
        BoneIndex_t parents[31]{};
        if(input.GetBoneHierarchy(a,parents,n)!=VRInputError_None || parents[0]!=-1 || parents[1]!=0)return false;
        char names[31][k_unMaxBoneNameLength]{};
        for(BoneIndex_t i=0;i<31;i++){
            if(i && (parents[i]<0 || parents[i]>=i))return false;
            auto& name=names[i];
            if(input.GetBoneName(a,i,name,k_unMaxBoneNameLength)!=VRInputError_None ||
               !name[0] || !std::memchr(name,0,sizeof(name)))return false;
            const std::string_view s(name);
            if((i==0 && s!="Root") || (i==1 && s!=(hand?"wrist_r":"wrist_l")) ||
                (i>1 && s.starts_with("wrist_")))return false;
            for(BoneIndex_t j=0;j<i;j++)if(s==names[j])return false;
        }
        return true;
    }
public:
    void reset(){*this=WristReader{};}
    template<class Input,class System,class Clock>
    std::optional<SkeletalWrist> read(Input& input,System& sys,const ControllerRaw& raw,Clock ticks){
        using namespace vr;
        const auto start=ticks();
        if(raw.side>1 || !raw.epoch || raw.epoch<epoch || !raw.observedMs ||
           start<raw.observedMs || start-raw.observedMs>80 || !validPose(raw.pose) || !matches(sys,raw))return {};
        if(epoch!=raw.epoch){
            epoch=raw.epoch;origin=0;side=raw.side;index=raw.index;
        }
        if(raw.observedMs<=last || raw.side!=side || raw.index!=index)return {};
        last=raw.observedMs;
        VRActiveActionSet_t set{};
        VRActionHandle_t actions[2]{};
        VRInputValueHandle_t hands[2]{};
        constexpr auto succeeded=VRInputError_None;
        if(input.GetActionSetHandle("/actions/pulse",&set.ulActionSet)!=succeeded || !set.ulActionSet ||
           input.GetActionHandle("/actions/pulse/in/wrist_left",&actions[0])!=succeeded ||
           input.GetActionHandle("/actions/pulse/in/wrist_right",&actions[1])!=succeeded ||
           input.GetInputSourceHandle("/user/hand/left",&hands[0])!=succeeded ||
           input.GetInputSourceHandle("/user/hand/right",&hands[1])!=succeeded ||
           !actions[0] || !actions[1] || actions[0]==actions[1] ||
           !hands[0] || !hands[1] || hands[0]==hands[1] ||
           input.UpdateActionState(&set,sizeof(set),1)!=succeeded)return {};
        const auto a=actions[side];
        InputSkeletalActionData_t sk{};
        InputPoseActionData_t world{};
        InputOriginInfo_t device{};
        auto level=VRSkeletalTracking_Estimated;
        if(input.GetSkeletalActionData(a,&sk,sizeof(sk))!=succeeded || !sk.bActive || !sk.activeOrigin ||
           input.GetPoseActionDataRelativeToNow(a,TrackingUniverseStanding,0.f,&world,sizeof(world),
                                                k_ulInvalidInputValueHandle)!=succeeded ||
           !world.bActive || world.activeOrigin!=sk.activeOrigin || !validPose(world.pose) ||
           input.GetOriginTrackedDeviceInfo(sk.activeOrigin,&device,sizeof(device))!=succeeded ||
           device.devicePath!=hands[side] || device.trackedDeviceIndex!=index ||
           input.GetSkeletalTrackingLevel(a,&level)!=succeeded ||
           (level!=VRSkeletalTracking_Partial && level!=VRSkeletalTracking_Full) ||
           !schema(input,a,side))return {};
        VRBoneTransform_t bones[31]{};
        if(input.GetSkeletalBoneData(a,VRSkeletalTransformSpace_Model,VRSkeletalMotionRange_WithController,bones,31)!=succeeded ||
           !validBone(bones[0]) || !validBone(bones[1]) || !matches(sys,raw))return {};
        // Re-read attribution after the last bone read. A role remaining
        // assigned to the controller does not prove that the skeleton did.
        InputSkeletalActionData_t confirmed{};
        InputOriginInfo_t rebound{};
        auto quality=VRSkeletalTracking_Estimated;
        if(input.GetSkeletalActionData(a,&confirmed,sizeof(confirmed))!=succeeded ||
           !confirmed.bActive || confirmed.activeOrigin!=sk.activeOrigin ||
           input.GetOriginTrackedDeviceInfo(confirmed.activeOrigin,&rebound,sizeof(rebound))!=succeeded ||
           rebound.devicePath!=hands[side] || rebound.trackedDeviceIndex!=index ||
           input.GetSkeletalTrackingLevel(a,&quality)!=succeeded || quality!=level ||
           !matches(sys,raw))return {};
        const auto now=ticks();
        if(now<start || now-last>80)return {};
        // Bone 1 in MODEL space already includes the root transform. Use the
        // skeletal action's world frame once; the controller is only a guard.
        const auto& v=bones[1].position.v;
        const Vec at=column(world.pose,3)+column(world.pose,0)*v[0]+column(world.pose,1)*v[1]+column(world.pose,2)*v[2];
        if(!finite(at) || empty(at) || distance(at,column(raw.pose,3))>.30f)return {};
        bool transition=origin && origin!=sk.activeOrigin;
        origin=sk.activeOrigin;
        if(transition)return {};
        return SkeletalWrist{at,level,origin};
    }
};
template<class Input,class System,class Clock>
std::optional<MatchedWrist> readEndpoint(WristReader& reader, Input& input, System& sys,
    const ControllerRaw& raw,Clock ticks,Optical p){
    if(raw.epoch!=p.epoch || raw.side!=p.side || distance(p.hand,column(raw.pose,3))>1.e-6f)return {};
    const auto sample=reader.read(input,sys,raw,ticks);
    if(!sample)return {};
    const auto t=ticks();
    if(t<raw.observedMs || t-raw.observedMs>80 || p.age>t-raw.observedMs)return {};
    p.age=static_cast<u32>(t-raw.observedMs);
    // read() has checked origin against the selected device twice.
    const auto value=nyades_skeletal_preview({p,raw.observedMs,t,raw.epoch,sample->origin,
        raw.index,raw.index,raw.side,static_cast<u32>(sample->level),sample->position});
    if(value.ok!=1 || !finite(value.shoulder) || !finite(value.elbow))return {};
    return MatchedWrist{*sample,value,raw.epoch,raw.observedMs,raw.side};
}
}
