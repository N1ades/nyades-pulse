
/* Test-only. Constructed from Valve v2.18.4 C declarations, never linked to Pulse. */
#include "openvr_capi.h"
#include <stddef.h>
#include <string.h>

_Static_assert(sizeof(void*)==8, "x64");
_Static_assert(offsetof(struct VR_IVRSystem_FnTable,GetStringTrackedDeviceProperty)==224,"serial property slot 28");
_Static_assert(offsetof(struct VR_IVRSystem_FnTable,GetUint64TrackedDeviceProperty)==200,"universe property slot 25");
_Static_assert(offsetof(struct VR_IVRSystem_FnTable,GetRawZeroPoseToStandingAbsoluteTrackingPose)==112,"matrix slot 14");
_Static_assert(offsetof(struct VR_IVRSystem_FnTable,PollNextEvent)==240,"event slot 30");
_Static_assert(sizeof(TrackedDevicePose_t)==80,"exact pose layout");

static struct VR_IVRSystem_FnTable factory;
static unsigned mode, pose_calls, bad_calls, serial_calls;
static bool late_event;
static HmdMatrix34_t OPENVR_FNTABLE_CALLTYPE origin(void) {
    const HmdMatrix34_t m={{{0,-1,0,3},{1,0,0,-2},{0,0,1,.75f}}};
    return m;
}
static uint64_t OPENVR_FNTABLE_CALLTYPE prop_u64(TrackedDeviceIndex_t i,ETrackedDeviceProperty prop,ETrackedPropertyError* error) {
    if(i!=0 || prop!=ETrackedDeviceProperty_Prop_CurrentUniverseId_Uint64 || !error){++bad_calls;return 0;}
    *error=ETrackedPropertyError_TrackedProp_Success;return 23;
}
static uint32_t OPENVR_FNTABLE_CALLTYPE prop_str(TrackedDeviceIndex_t i,ETrackedDeviceProperty prop,char* out,uint32_t cap,ETrackedPropertyError* e) {
    const char* s=NULL;
    if(i!=3 && i!=6 && i!=12){++bad_calls;return 0;}
    switch(prop){
        case ETrackedDeviceProperty_Prop_SerialNumber_String:
            ++serial_calls;
            if(pose_calls && i==3 && mode==4)late_event=true;
            s=(i==3?(pose_calls && mode==5?"LHR-REPLACED":"LHR-L"):
                i==6?"LHR-R":"NYADES-PULSE-REFERENCE-ACCEPT-R");
            break;
        case ETrackedDeviceProperty_Prop_TrackingSystemName_String:
            s=i==12?"nyades":"lighthouse";break;
        case ETrackedDeviceProperty_Prop_RegisteredDeviceType_String:
            s=i==3?"valve/index_left":i==6?"valve/index_right":"nyades_pulse_ref_acceptance/NYADES-PULSE-REFERENCE-ACCEPT-R";
            break;
        default:++bad_calls;return 0;
    }
    const size_t n=strlen(s)+1;
    if(!out||!e||n>cap){++bad_calls;return 0;}
    memcpy(out,s,n);*e=ETrackedPropertyError_TrackedProp_Success;return (uint32_t)n;
}
static bool OPENVR_FNTABLE_CALLTYPE poll(struct VREvent_t* e,uint32_t n) {
    if(n!=sizeof(*e)||!e){++bad_calls;return false;}
    if(!late_event)return false;
    late_event=false;memset(e,0,sizeof(*e));e->eventType=EVREventType_VREvent_StandingZeroPoseReset;return true;
}
static ETrackedDeviceClass OPENVR_FNTABLE_CALLTYPE class_of(TrackedDeviceIndex_t i) {
    if(!i)return ETrackedDeviceClass_TrackedDeviceClass_HMD;
    if(i==3 && mode==3)return ETrackedDeviceClass_TrackedDeviceClass_GenericTracker;
    if(i==3||i==6)return ETrackedDeviceClass_TrackedDeviceClass_Controller;
    if(i==12&&mode!=1)return ETrackedDeviceClass_TrackedDeviceClass_GenericTracker;
    return ETrackedDeviceClass_TrackedDeviceClass_Invalid;
}
static bool OPENVR_FNTABLE_CALLTYPE connected(TrackedDeviceIndex_t i) {
    return class_of(i)!=ETrackedDeviceClass_TrackedDeviceClass_Invalid;
}
static TrackedDeviceIndex_t OPENVR_FNTABLE_CALLTYPE hint(ETrackedControllerRole role) {
    if(role==ETrackedControllerRole_TrackedControllerRole_LeftHand)return 3;
    if(role==ETrackedControllerRole_TrackedControllerRole_RightHand)return 6;
    ++bad_calls;return UINT32_MAX;
}
static ETrackedControllerRole OPENVR_FNTABLE_CALLTYPE role_of(TrackedDeviceIndex_t i) {
    if(i==3)return ETrackedControllerRole_TrackedControllerRole_LeftHand;
    if(i==6)return ETrackedControllerRole_TrackedControllerRole_RightHand;
    return ETrackedControllerRole_TrackedControllerRole_Invalid;
}
static void set(TrackedDevicePose_t* p,float x,float y,float z) {
    const HmdMatrix34_t m={{{0,-1,0,x},{1,0,0,y},{0,0,1,z}}};
    p->mDeviceToAbsoluteTracking=m;
    p->eTrackingResult=ETrackingResult_TrackingResult_Running_OK;
    p->bDeviceIsConnected=p->bPoseIsValid=true;
}
static void OPENVR_FNTABLE_CALLTYPE poses(ETrackingUniverseOrigin o,float predict,TrackedDevicePose_t* v,uint32_t n) {
    if(o!=ETrackingUniverseOrigin_TrackingUniverseStanding||predict!=0||!v||n!=64){++bad_calls;return;}
    ++pose_calls;memset(v,0,n*sizeof(*v));
    set(&v[0],0,1.66f,0);set(&v[3],.24f,1.41f,-.27f);set(&v[6],.44f,1.22f,-.22f);
    if(mode!=1 && mode!=2)set(&v[12],.25f,1.41f,-.27f);
}
const void* optical_fixture(unsigned m) {
    mode=m;pose_calls=bad_calls=serial_calls=0;late_event=false;
    memset(&factory,0,sizeof(factory));
    factory.GetDeviceToAbsoluteTrackingPose=poses;
    factory.GetRawZeroPoseToStandingAbsoluteTrackingPose=origin;
    factory.GetUint64TrackedDeviceProperty=prop_u64;
    factory.GetStringTrackedDeviceProperty=prop_str;
    factory.GetTrackedDeviceIndexForControllerRole=hint;
    factory.GetControllerRoleForTrackedDeviceIndex=role_of;
    factory.GetTrackedDeviceClass=class_of;
    factory.IsTrackedDeviceConnected=connected;
    factory.PollNextEvent=poll;
    return &factory;
}
unsigned optical_fixture_bad_calls(void){return bad_calls;}
