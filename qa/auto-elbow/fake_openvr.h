/* Synthetic IVRSystem_026 ABI test contract. No Valve runtime linkage. */
#ifndef NYADES_FAKE_OPENVR_H
#define NYADES_FAKE_OPENVR_H
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#if defined(_WIN32)
#define VR_CALL __stdcall
#else
#define VR_CALL
#endif
#ifdef __cplusplus
extern "C" {
#endif

enum {
    ABI_SLOTS = 51,
    ABI_CAPACITY = 64,
    ABI_LEFT_INDEX = 11,
    ABI_RIGHT_INDEX = 63,
    ABI_POSE = 1u << 0,
    ABI_HAND_INDEX = 1u << 1,
    ABI_INDEX_HAND = 1u << 2,
    ABI_CLASS = 1u << 3,
    ABI_CONNECTED = 1u << 4,
    ABI_POLL = 1u << 5,
    ABI_BACKGROUND = 3,
    ABI_STANDING = 1
};
enum {
    MODE_OK = 0,
    MODE_NULL_POSE = 1,
    MODE_NULL_POLL = 2,
    MODE_HEAD_INVALID = 3,
    MODE_HEAD_CLASS = 4,
    MODE_HAND_ABSENT = 5,
    MODE_HAND_OOB = 6,
    MODE_HAND_WRONG_ROLE = 7,
    MODE_HAND_CLASS = 8,
    MODE_HAND_DISCONNECTED = 9,
    MODE_HAND_POSE_INVALID = 10,
    MODE_HAND_NOT_RUNNING = 11,
    MODE_HAND_POSE_DISCONNECTED = 12,
    MODE_HAND_NONFINITE = 13
};

typedef struct {
    float matrix[3][4];
    float velocity[3];
    float angular_velocity[3];
    int32_t tracking_result;
    bool valid;
    bool connected;
} AbiPose;

typedef struct {
    uint32_t type;
    uint32_t index;
    float age;
    /* The event union is 48 bytes and naturally aligned on x64 Windows. */
    uint64_t payload[6];
} AbiEvent;

void abi_fake_reset(uint32_t mode);
const void *abi_fake_table(void);
const char *abi_fake_version(void);
uint32_t abi_fake_background(void);
void abi_fake_event(uint32_t type, uint32_t device);
void abi_fake_events(uint32_t type, uint32_t device, uint32_t count);
void abi_fake_after_pose(uint32_t type, uint32_t device);
uint32_t abi_fake_bitmap(void);
uint32_t abi_fake_errors(void);
uint32_t abi_fake_pose_calls(void);
uint32_t abi_fake_poll_calls(void);
bool abi_fake_copy_guard(void);
int abi_fake_selftest(void);

#ifdef __cplusplus
}
#endif
#endif
