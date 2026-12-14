/* This fixture is linked to rustc --test only, never to Pulse or a driver. */
#include "openvr_capi.h"
#include <stddef.h>
#include <string.h>

_Static_assert(sizeof(void *)==8, "MSVC x64");
_Static_assert(sizeof(HmdMatrix34_t)==48, "by-value aggregate");
_Static_assert(sizeof(TrackedDevicePose_t)==80, "pose ABI");
_Static_assert(sizeof(struct VREvent_t)==64, "event ABI");
_Static_assert(offsetof(struct VR_IVRSystem_FnTable,GetDeviceToAbsoluteTrackingPose)==96, "pose slot 12");
_Static_assert(offsetof(struct VR_IVRSystem_FnTable,GetRawZeroPoseToStandingAbsoluteTrackingPose)==112, "origin slot 14");
_Static_assert(offsetof(struct VR_IVRSystem_FnTable,GetUint64TrackedDeviceProperty)==200, "property slot 25");

static struct VR_IVRSystem_FnTable fake;
static unsigned mode, raw_calls, standing_calls, property_calls, matrix_calls, errors;
static bool raw_returned, recenter;
static HmdMatrix34_t nominal(void) {
    const HmdMatrix34_t t={{{0,-1,0,3},{1,0,0,-2},{0,0,1,.75f}}};
    return t;
}
static HmdMatrix34_t OPENVR_FNTABLE_CALLTYPE origin(void) {
    HmdMatrix34_t t=nominal();
    ++matrix_calls;
    if (mode==2 && raw_returned) t.m[1][3]+=.25f;
    return t;
}
static uint64_t OPENVR_FNTABLE_CALLTYPE property(TrackedDeviceIndex_t i,ETrackedDeviceProperty id,ETrackedPropertyError* error) {
    ++property_calls;
    if (i!=0 || id!=ETrackedDeviceProperty_Prop_CurrentUniverseId_Uint64 || !error) {
        ++errors;
        return 0;
    }
    *error=mode==3 ? ETrackedPropertyError_TrackedProp_UnknownProperty : ETrackedPropertyError_TrackedProp_Success;
    return (mode==1 && raw_returned) ? 92 : 91;
}
static void write_pose(TrackedDevicePose_t* p,bool raw,float x,float y,float z) {
    const HmdMatrix34_t r={{{1,0,0,x},{0,1,0,y},{0,0,1,z}}};
    const HmdMatrix34_t s={{{0,-1,0,3-y},{1,0,0,-2+x},{0,0,1,.75f+z}}};
    p->mDeviceToAbsoluteTracking=raw ? r : s;
    p->eTrackingResult=ETrackingResult_TrackingResult_Running_OK;
    p->bPoseIsValid=true;
    p->bDeviceIsConnected=true;
}
static void OPENVR_FNTABLE_CALLTYPE poses(ETrackingUniverseOrigin o,float predict,TrackedDevicePose_t* out,uint32_t count) {
    if (!out || count!=64 || predict!=0 ||
        (o!=ETrackingUniverseOrigin_TrackingUniverseStanding && o!=ETrackingUniverseOrigin_TrackingUniverseRawAndUncalibrated)) {
        ++errors;
        return;
    }
    const bool raw=o==ETrackingUniverseOrigin_TrackingUniverseRawAndUncalibrated;
    if (raw) {++raw_calls;raw_returned=true;} else ++standing_calls;
    if (mode==4 && raw) recenter=true;
    memset(out,0,sizeof(*out)*count);
    write_pose(&out[0],raw,.2f,1.65f,.05f);
    write_pose(&out[3],raw,-.5f,1.1f,-.2f);
    write_pose(&out[6],raw,.35f,1.21f,-.55f);
    if (mode==5 && raw) out[3].mDeviceToAbsoluteTracking.m[0][3]+=.2f;
}
static TrackedDeviceIndex_t OPENVR_FNTABLE_CALLTYPE hint(ETrackedControllerRole role) {
    if(role==ETrackedControllerRole_TrackedControllerRole_LeftHand) return 3;
    if(role==ETrackedControllerRole_TrackedControllerRole_RightHand) return 6;
    ++errors; return UINT32_MAX;
}
static ETrackedControllerRole OPENVR_FNTABLE_CALLTYPE device_role(TrackedDeviceIndex_t i) {
    if(i==3) return ETrackedControllerRole_TrackedControllerRole_LeftHand;
    if(i==6) return ETrackedControllerRole_TrackedControllerRole_RightHand;
    return ETrackedControllerRole_TrackedControllerRole_Invalid;
}
static ETrackedDeviceClass OPENVR_FNTABLE_CALLTYPE device_class(TrackedDeviceIndex_t i) {
    if(i==0) return ETrackedDeviceClass_TrackedDeviceClass_HMD;
    if(i==3 || i==6) return ETrackedDeviceClass_TrackedDeviceClass_Controller;
    return ETrackedDeviceClass_TrackedDeviceClass_Invalid;
}
static bool OPENVR_FNTABLE_CALLTYPE connected(TrackedDeviceIndex_t i) {
    return i==0 || i==3 || i==6;
}
static bool OPENVR_FNTABLE_CALLTYPE poll(struct VREvent_t* e,uint32_t size) {
    if (!e || size!=sizeof(*e)) { ++errors;return false; }
    if (!recenter) return false;
    recenter=false;
    memset(e,0,sizeof(*e));
    e->eventType=EVREventType_VREvent_StandingZeroPoseReset;
    return true;
}
void raw_space_reset(unsigned flags) {
    mode=flags;
    raw_calls=standing_calls=property_calls=matrix_calls=errors=0;
    raw_returned=recenter=false;
    memset(&fake,0,sizeof(fake));
    fake.GetDeviceToAbsoluteTrackingPose=poses;
    fake.GetRawZeroPoseToStandingAbsoluteTrackingPose=origin;
    fake.GetUint64TrackedDeviceProperty=property;
    fake.GetTrackedDeviceIndexForControllerRole=hint;
    fake.GetControllerRoleForTrackedDeviceIndex=device_role;
    fake.GetTrackedDeviceClass=device_class;
    fake.IsTrackedDeviceConnected=connected;
    fake.PollNextEvent=poll;
}
const void* raw_space_table(void) { return &fake; }
unsigned raw_space_call_count(unsigned i) {
    switch(i) {
        case 0:return raw_calls;
        case 1:return standing_calls;
        case 2:return property_calls;
        case 3:return matrix_calls;
        default:return errors;
    }
}

