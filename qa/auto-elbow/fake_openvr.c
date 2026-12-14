
#include "fake_openvr.h"
#include <math.h>
#include <stdio.h>
#include <string.h>

typedef void (VR_CALL *Pad)(void);
typedef void (VR_CALL *PoseFn)(int32_t, float, AbiPose *, uint32_t);
typedef uint32_t (VR_CALL *HandIndexFn)(int32_t);
typedef int32_t (VR_CALL *IndexHandFn)(uint32_t);
typedef int32_t (VR_CALL *ClassFn)(uint32_t);
typedef bool (VR_CALL *ConnectedFn)(uint32_t);
typedef bool (VR_CALL *PollFn)(AbiEvent *, uint32_t);

/* The actual table is positional. Keep named fields at independently
 * audited Valve SDK v2.18.4 x64 offsets, not at Rust-declared offsets. */
typedef struct {
    Pad before_pose[12];
    PoseFn pose;
    Pad before_hand[5];
    HandIndexFn hand_index;
    IndexHandFn index_hand;
    ClassFn class_of;
    ConnectedFn connected;
    Pad before_poll[8];
    PollFn poll;
    Pad after_poll[20];
} AbiTable;

_Static_assert(sizeof(void *) == 8, "fake ABI is x64 only");
_Static_assert(sizeof(AbiTable) == 51u * 8u, "IVRSystem_026 slots");
_Static_assert(offsetof(AbiTable, pose) == 96, "pose slot 12");
_Static_assert(offsetof(AbiTable, hand_index) == 144, "hand-index slot 18");
_Static_assert(offsetof(AbiTable, index_hand) == 152, "index-hand slot 19");
_Static_assert(offsetof(AbiTable, class_of) == 160, "class slot 20");
_Static_assert(offsetof(AbiTable, connected) == 168, "connected slot 21");
_Static_assert(offsetof(AbiTable, poll) == 240, "poll slot 30");
_Static_assert(sizeof(AbiPose) == 80, "pose stride");
_Static_assert(_Alignof(AbiPose) == 4, "pose alignment");
_Static_assert(offsetof(AbiPose, matrix) == 0, "matrix offset");
_Static_assert(offsetof(AbiPose, velocity) == 48, "linear velocity offset");
_Static_assert(offsetof(AbiPose, angular_velocity) == 60, "angular velocity offset");
_Static_assert(offsetof(AbiPose, tracking_result) == 72, "tracking result offset");
_Static_assert(offsetof(AbiPose, valid) == 76, "pose valid offset");
_Static_assert(offsetof(AbiPose, connected) == 77, "pose connected offset");
_Static_assert(sizeof(AbiPose[ABI_CAPACITY]) == 5120, "pose array bytes");
_Static_assert(sizeof(AbiEvent) == 64, "event stride");
_Static_assert(offsetof(AbiEvent, payload) == 16, "event payload offset");
_Static_assert(ABI_BACKGROUND == 3, "VRApplication_Background ordinal");

#define PRE UINT64_C(0xa734082f1b6895ce)
#define POST UINT64_C(0x314d97b6eac50382)

static struct {
    uint64_t before[2];
    AbiTable table;
    uint64_t after[2];
} table;
static uint32_t scenario, called, errors, poses, polls, event_type, event_device;
static uint32_t event_remaining, deferred_type, deferred_device;

static void VR_CALL unused(void) {
    ++errors;
}

static void install_pose(AbiPose *p, const float x[3][4], float seed) {
    memcpy(p->matrix, x, sizeof(p->matrix));
    p->velocity[0] = seed;
    p->velocity[1] = -seed * 2.0f;
    p->velocity[2] = seed * 3.0f;
    p->angular_velocity[0] = seed * 4.0f;
    p->angular_velocity[1] = -seed * 5.0f;
    p->angular_velocity[2] = seed * 6.0f;
    p->tracking_result = 200; /* TrackingResult_Running_OK */
    p->valid = true;
    p->connected = true;
}

static void VR_CALL pose_fn(int32_t origin, float prediction, AbiPose *out, uint32_t count) {
    static const float head[3][4] = {
        {0.0f, 0.0f, 1.0f, 1.25f}, {0.0f, 1.0f, 0.0f, 2.5f}, {-1.0f, 0.0f, 0.0f, -4.75f}
    };
    static const float left[3][4] = {
        {0.0f, 1.0f, 0.0f, 3.25f}, {-1.0f, 0.0f, 0.0f, 4.5f}, {0.0f, 0.0f, 1.0f, -5.75f}
    };
    static const float right[3][4] = {
        {1.0f, 0.0f, 0.0f, -6.25f}, {0.0f, 0.0f, -1.0f, 7.5f}, {0.0f, 1.0f, 0.0f, 8.75f}
    };
    called |= ABI_POSE;
    ++poses;
    /* Reject wrong capacity/origin before touching the destination. */
    if (out == NULL || count != ABI_CAPACITY || origin != ABI_STANDING || prediction != 0.0f) {
        ++errors;
        return;
    }
    memset(out, 0, sizeof(AbiPose[ABI_CAPACITY]));
    install_pose(&out[0], head, 0.125f);
    install_pose(&out[ABI_LEFT_INDEX], left, 0.25f);
    install_pose(&out[ABI_RIGHT_INDEX], right, 0.5f);
    if (deferred_type != 0) {
        abi_fake_event(deferred_type, deferred_device);
        deferred_type = 0;
    }
    if (scenario == MODE_HEAD_INVALID) {
        out[0].valid = false;
    }
    if (scenario == MODE_HAND_POSE_INVALID) {
        out[ABI_LEFT_INDEX].valid = false;
    }
    if (scenario == MODE_HAND_NOT_RUNNING) {
        out[ABI_LEFT_INDEX].tracking_result = 201;
    }
    if (scenario == MODE_HAND_POSE_DISCONNECTED) {
        out[ABI_LEFT_INDEX].connected = false;
    }
    if (scenario == MODE_HAND_NONFINITE) {
        const uint32_t bits = UINT32_C(0x7fc00000);
        memcpy(&out[ABI_LEFT_INDEX].matrix[0][3], &bits, sizeof(bits));
    }
}

static uint32_t VR_CALL hand_index(int32_t hand) {
    called |= ABI_HAND_INDEX;
    if (hand == 1) {
        if (scenario == MODE_HAND_ABSENT) return UINT32_MAX;
        if (scenario == MODE_HAND_OOB) return ABI_CAPACITY;
        return ABI_LEFT_INDEX;
    }
    if (hand == 2) return ABI_RIGHT_INDEX;
    ++errors;
    return UINT32_MAX;
}

static int32_t VR_CALL index_hand(uint32_t index) {
    called |= ABI_INDEX_HAND;
    if (index == ABI_LEFT_INDEX) return scenario == MODE_HAND_WRONG_ROLE ? 2 : 1;
    if (index == ABI_RIGHT_INDEX) return 2;
    if (index >= ABI_CAPACITY) ++errors;
    return 0;
}

static int32_t VR_CALL class_of(uint32_t index) {
    called |= ABI_CLASS;
    if (index == 0) return scenario == MODE_HEAD_CLASS ? 2 : 1;
    if (index == ABI_LEFT_INDEX) return scenario == MODE_HAND_CLASS ? 3 : 2;
    if (index == ABI_RIGHT_INDEX) return 2;
    if (index >= ABI_CAPACITY) ++errors;
    return 0;
}

static bool VR_CALL connected(uint32_t index) {
    called |= ABI_CONNECTED;
    if (index >= ABI_CAPACITY) ++errors;
    return index == 0 || index == ABI_RIGHT_INDEX
        || (index == ABI_LEFT_INDEX && scenario != MODE_HAND_DISCONNECTED);
}

static bool VR_CALL poll_fn(AbiEvent *out, uint32_t size) {
    called |= ABI_POLL;
    ++polls;
    if (out == NULL || size != sizeof(AbiEvent)) {
        ++errors;
        return false;
    }
    if (event_remaining == 0) return false;
    memset(out, 0, sizeof(*out));
    out->type = event_type;
    out->index = event_device;
    out->age = 0.125f;
    out->payload[0] = PRE;
    --event_remaining;
    return true;
}

void abi_fake_reset(uint32_t mode) {
    size_t i;
    scenario = mode;
    called = errors = poses = polls = event_type = event_device = 0;
    event_remaining = deferred_type = deferred_device = 0;
    table.before[0] = table.before[1] = PRE;
    table.after[0] = table.after[1] = POST;
    for (i = 0; i < 12; ++i) table.table.before_pose[i] = unused;
    for (i = 0; i < 5; ++i) table.table.before_hand[i] = unused;
    for (i = 0; i < 8; ++i) table.table.before_poll[i] = unused;
    for (i = 0; i < 20; ++i) table.table.after_poll[i] = unused;
    table.table.pose = mode == MODE_NULL_POSE ? NULL : pose_fn;
    table.table.hand_index = hand_index;
    table.table.index_hand = index_hand;
    table.table.class_of = class_of;
    table.table.connected = connected;
    table.table.poll = mode == MODE_NULL_POLL ? NULL : poll_fn;
}
const void *abi_fake_table(void) { return &table.table; }
const char *abi_fake_version(void) { return "FnTable:IVRSystem_026"; }
uint32_t abi_fake_background(void) { return ABI_BACKGROUND; }
void abi_fake_events(uint32_t type, uint32_t device, uint32_t count) {
    event_type = type;
    event_device = device;
    event_remaining = count;
}
void abi_fake_event(uint32_t type, uint32_t device) { abi_fake_events(type, device, 1); }
void abi_fake_after_pose(uint32_t type, uint32_t device) {
    deferred_type = type;
    deferred_device = device;
}
uint32_t abi_fake_bitmap(void) { return called; }
uint32_t abi_fake_errors(void) { return errors; }
uint32_t abi_fake_pose_calls(void) { return poses; }
uint32_t abi_fake_poll_calls(void) { return polls; }
bool abi_fake_copy_guard(void) {
    return table.before[0] == PRE && table.before[1] == PRE
        && table.after[0] == POST && table.after[1] == POST;
}

int abi_fake_selftest(void) {
    struct {
        uint64_t pre;
        AbiPose rows[ABI_CAPACITY];
        uint64_t post;
    } p = {0};
    struct {
        uint64_t pre;
        AbiEvent event;
        uint64_t post;
    } e = {0};

    abi_fake_reset(MODE_OK);
    p.pre = e.pre = PRE;
    p.post = e.post = POST;
    memset(p.rows, 0xa5, sizeof(p.rows));
    table.table.pose(ABI_STANDING, 0.0f, p.rows, ABI_CAPACITY);
    if (p.pre != PRE || p.post != POST || p.rows[ABI_RIGHT_INDEX].matrix[2][3] != 8.75f) return 1;
    if (!p.rows[0].valid || !p.rows[ABI_LEFT_INDEX].connected || p.rows[1].valid) return 2;
    if (table.table.hand_index(1) != ABI_LEFT_INDEX || table.table.hand_index(2) != ABI_RIGHT_INDEX) return 3;
    if (table.table.index_hand(ABI_LEFT_INDEX) != 1 || table.table.class_of(0) != 1) return 4;
    if (!table.table.connected(ABI_RIGHT_INDEX) || table.table.connected(1)) return 5;
    abi_fake_event(101, ABI_RIGHT_INDEX);
    if (!table.table.poll(&e.event, (uint32_t)sizeof(e.event))) return 6;
    if (e.pre != PRE || e.post != POST || e.event.type != 101 || e.event.index != ABI_RIGHT_INDEX
        || e.event.payload[0] != PRE || table.table.poll(&e.event, (uint32_t)sizeof(e.event))) return 7;
    if (!abi_fake_copy_guard() || errors != 0 || called != 63) return 8;
    memset(p.rows, 0x5a, sizeof(p.rows));
    table.table.pose(ABI_STANDING, 0.0f, p.rows, ABI_CAPACITY + 1);
    table.table.pose(ABI_STANDING, 0.0f, NULL, ABI_CAPACITY);
    table.table.pose(0, 0.0f, p.rows, ABI_CAPACITY);
    table.table.poll(&e.event, (uint32_t)sizeof(e.event) - 1);
    if (errors != 4 || p.pre != PRE || p.post != POST || ((unsigned char *)p.rows)[0] != 0x5a) return 9;
    if (strcmp(abi_fake_version(), "FnTable:IVRSystem_026") != 0 || abi_fake_background() != 3) return 10;
    abi_fake_reset(MODE_NULL_POSE);
    if (table.table.pose != NULL || table.table.poll == NULL) return 11;
    abi_fake_reset(MODE_NULL_POLL);
    return table.table.poll != NULL || table.table.pose == NULL ? 12 : 0;
}
#ifdef ABI_FAKE_STANDALONE
int main(void) {
    const int status = abi_fake_selftest();
    printf("fake IVRSystem_026 native C: %s (%d)\n", status ? "FAIL" : "PASS", status);
    return status;
}
#endif
