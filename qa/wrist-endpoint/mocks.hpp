#pragma once
#include "wrist.hpp"
#include <cassert>
#include <cstring>
#include <numbers>
using namespace ny;
using namespace vr;
namespace {
enum class Flaw { None,Inactive,Source,WrongPose,WrongHand,Estimated,Unknown,NaN,BadQuaternion,
    WrongBone,TwoWrists,TooMany,InvalidPose,Disconnected,OldOrigin,Far,Reflected,
    NoAction,MissingName,BadRoot,Reassigned,DuplicateRole,BadUpdate,AliasAction,BadHierarchy,MidHand,MidIndex,MidOrigin,MidLevel };
constexpr auto ok=VRInputError_None;
constexpr auto fail=VRInputError_InvalidHandle;
TrackedDevicePose_t pose(float yaw,Vec p){
    TrackedDevicePose_t t{};t.bDeviceIsConnected=true;t.bPoseIsValid=true;t.eTrackingResult=TrackingResult_Running_OK;
    const auto c=std::cos(yaw),s=std::sin(yaw);
    t.mDeviceToAbsoluteTracking={{{c,0,s,p.x},{0,1,0,p.y},{-s,0,c,p.z}}};
    return t;
}
struct FakeSystem {
    Flaw fault{};
    u32 side{};
    u32 GetTrackedDeviceIndexForControllerRole(ETrackedControllerRole role)const{
        if(fault==Flaw::DuplicateRole)return 3;
        return role==(side?TrackedControllerRole_RightHand:TrackedControllerRole_LeftHand)?3:4;
    }
    ETrackedControllerRole GetControllerRoleForTrackedDeviceIndex(u32 i)const{
        if(fault==Flaw::Reassigned)return TrackedControllerRole_Invalid;
        return ((i==3)==(side==1))?TrackedControllerRole_RightHand:TrackedControllerRole_LeftHand;
    }
    bool IsTrackedDeviceConnected(u32 i)const{return i==3 && fault!=Flaw::Disconnected;}
    ETrackedDeviceClass GetTrackedDeviceClass(u32 i)const{return i==3?TrackedDeviceClass_Controller:TrackedDeviceClass_Invalid;}
};
struct FakeInput {
    Flaw fault{};
    u32 side{},updates{},poses{},bones{};
    VRInputValueHandle_t source=77;
    TrackedDevicePose_t world{};
    float sign()const{return side?1.f:-1.f;}
    EVRInputError GetActionSetHandle(const char* key,VRActionSetHandle_t* out){
        assert(!std::strcmp(key,"/actions/pulse"));*out=7;return ok;
    }
    EVRInputError GetActionHandle(const char* key,VRActionHandle_t* out){
        if(!std::strcmp(key,"/actions/pulse/in/wrist_left"))*out=8;
        else if(!std::strcmp(key,"/actions/pulse/in/wrist_right"))*out=fault==Flaw::AliasAction?8:9;
        else return fail;
        return fault==Flaw::NoAction?fail:ok;
    }
    EVRInputError GetInputSourceHandle(const char* key,VRInputValueHandle_t* out){
        if(!std::strcmp(key,"/user/hand/left"))*out=10;
        else if(!std::strcmp(key,"/user/hand/right"))*out=11;
        else return fail;
        return ok;
    }
    EVRInputError UpdateActionState(VRActiveActionSet_t* sets,u32 bytes,u32 count){
        assert(count==1 && bytes==sizeof(*sets) && sets->ulActionSet==7 && !sets->ulRestrictedToDevice);
        assert(!sets->nPriority && !sets->ulSecondaryActionSet);
        ++updates;return fault==Flaw::BadUpdate?fail:ok;
    }
    EVRInputError GetSkeletalActionData(VRActionHandle_t a,InputSkeletalActionData_t* out,u32 bytes){
        assert(a==8+side && updates && bytes==sizeof(*out));
        out->bActive=fault!=Flaw::Inactive;out->activeOrigin=fault==Flaw::Source?0:source;return ok;
    }
    EVRInputError GetPoseActionDataRelativeToNow(VRActionHandle_t a,ETrackingUniverseOrigin space,float prediction,
        InputPoseActionData_t* out,u32 bytes,VRInputValueHandle_t restrictTo){
        assert(a==8+side && bytes==sizeof(*out) && space==TrackingUniverseStanding && prediction==0.f &&
            restrictTo==k_ulInvalidInputValueHandle);
        out->bActive=true;out->activeOrigin=source+(fault==Flaw::WrongPose?1:0);
        out->pose=world;
        if(fault==Flaw::InvalidPose)out->pose.bPoseIsValid=false;
        if(fault==Flaw::Reflected)out->pose.mDeviceToAbsoluteTracking.m[1][1]=-1;
        ++poses;return ok;
    }
    EVRInputError GetOriginTrackedDeviceInfo(VRInputValueHandle_t origin,InputOriginInfo_t* out,u32 bytes){
        assert(origin==source && bytes==sizeof(*out));
        out->devicePath=10+(fault==Flaw::WrongHand?1-side:side);
        out->trackedDeviceIndex=fault==Flaw::OldOrigin?4:3;return ok;
    }
    EVRInputError GetSkeletalTrackingLevel(VRActionHandle_t a,EVRSkeletalTrackingLevel* out){
        assert(a==8+side);*out=fault==Flaw::Estimated?VRSkeletalTracking_Estimated:
            fault==Flaw::Unknown?VRSkeletalTrackingLevel_Count:side?VRSkeletalTracking_Full:VRSkeletalTracking_Partial;return ok;
    }
    EVRInputError GetBoneCount(VRActionHandle_t a,u32* n){assert(a==8+side); *n=fault==Flaw::TooMany?32:31;return ok;}
    EVRInputError GetBoneName(VRActionHandle_t a,BoneIndex_t i,char* out,u32 size){
        assert(a==8+side && i>=0 && i<31 && size==k_unMaxBoneNameLength);
        if(i==0)sprintf_s(out,size,"%s",fault==Flaw::BadRoot?"other":"Root");
        else if(i==1 || (i==4 && fault==Flaw::TwoWrists))
            sprintf_s(out,size,"wrist_%s",((side==1)!=(fault==Flaw::WrongBone))?"r":"l");
        else sprintf_s(out,size,"bone_%d",i);
        if(fault==Flaw::MissingName && i==1)std::memset(out,'a',size);
        return ok;
    }
    EVRInputError GetBoneHierarchy(VRActionHandle_t a,BoneIndex_t* index,u32 n){
        assert(a==8+side && n==31);index[0]=-1;for(int i=1;i<31;i++)index[i]=i-1;
        if(fault==Flaw::BadHierarchy)index[1]=1;
        return ok;
    }
    EVRInputError GetSkeletalBoneData(VRActionHandle_t a,EVRSkeletalTransformSpace space,EVRSkeletalMotionRange range,VRBoneTransform_t* out,u32 n){
        assert(a==8+side && space==VRSkeletalTransformSpace_Model && range==VRSkeletalMotionRange_WithController && n==31);
        ++bones;
        if(fault==Flaw::MidHand)fault=Flaw::WrongHand;
        if(fault==Flaw::MidIndex)fault=Flaw::OldOrigin;
        if(fault==Flaw::MidOrigin)++source;
        if(fault==Flaw::MidLevel)fault=Flaw::Estimated;
        for(u32 i=0;i<n;++i){out[i].orientation.w=1;out[i].position.v[3]=1;}
        // Deliberately non-identity root. Applying it again is incorrect.
        out[0].orientation={.70710678f,.70710678f,0,0};out[0].position.v[1]=.027f;
        out[1].position.v[0]=sign()*.05f;
        if(fault==Flaw::NaN)out[1].position.v[1]=std::numeric_limits<float>::quiet_NaN();
        if(fault==Flaw::Far)out[1].position.v[1]=2;
        if(fault==Flaw::BadQuaternion)out[1].orientation.w=0;
        return ok;
    }
};
}
