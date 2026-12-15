#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include "../vendor/openvr-2.18.4/openvr_driver.h"

#include <algorithm>
#include <array>
#include <atomic>
#include <cmath>
#include <cstdint>
#include <cstring>

namespace nyades::forearm {

constexpr wchar_t kShmName[] = L"Local\\NyadesPulseForearmPoseV2";
constexpr uint32_t kShmMagic = 0x4E504632u; // "NPF2"
constexpr uint32_t kShmVersion = 2u;
constexpr double kStaleTimeoutSec = 0.50;

struct TrackerSlotV2 {
    std::atomic<uint32_t> seq;
    uint32_t active;
    uint64_t updated_qpc;
    double lead_s;
    double pos[3];
    double rot[4]; // x, y, z, w
    double vel[3];
};

struct SharedStateV2 {
    uint32_t magic;
    uint32_t version;
    uint64_t qpc_freq;
    std::atomic<uint64_t> driver_heartbeat_qpc;
    std::atomic<uint32_t> driver_active_mask;
    uint32_t reserved;
    TrackerSlotV2 slot[2]; // 0 = Left, 1 = Right
};

static_assert(sizeof(TrackerSlotV2) == 104, "TrackerSlotV2 ABI mismatch");
static_assert(sizeof(SharedStateV2) == 240, "SharedStateV2 ABI mismatch");

static uint64_t QpcNow() noexcept {
    LARGE_INTEGER li{};
    QueryPerformanceCounter(&li);
    return (li.QuadPart > 0) ? static_cast<uint64_t>(li.QuadPart) : 0u;
}

static uint64_t QpcFreq() noexcept {
    LARGE_INTEGER li{};
    QueryPerformanceFrequency(&li);
    return (li.QuadPart > 0) ? static_cast<uint64_t>(li.QuadPart) : 1u;
}

struct SlotSnapshot {
    bool active = false;
    uint64_t updated_qpc = 0;
    double lead_s = 0.0;
    double pos[3] = {0.0, 0.0, 0.0};
    double rot[4] = {0.0, 0.0, 0.0, 1.0};
    double vel[3] = {0.0, 0.0, 0.0};
};

static bool ReadSlot(const TrackerSlotV2& src, SlotSnapshot& out) noexcept {
    for (int attempt = 0; attempt < 4; ++attempt) {
        const uint32_t s1 = src.seq.load(std::memory_order_acquire);
        if ((s1 & 1u) != 0u) {
            continue;
        }
        SlotSnapshot tmp{};
        tmp.active = src.active != 0u;
        tmp.updated_qpc = src.updated_qpc;
        tmp.lead_s = src.lead_s;
        std::memcpy(tmp.pos, src.pos, sizeof(tmp.pos));
        std::memcpy(tmp.rot, src.rot, sizeof(tmp.rot));
        std::memcpy(tmp.vel, src.vel, sizeof(tmp.vel));
        std::atomic_thread_fence(std::memory_order_acquire);
        const uint32_t s2 = src.seq.load(std::memory_order_relaxed);
        if (s1 == s2) {
            out = tmp;
            return true;
        }
    }
    return false;
}

static vr::DriverPose_t MakeDisconnectedPose() noexcept {
    vr::DriverPose_t p{};
    p.qWorldFromDriverRotation = {1.0, 0.0, 0.0, 0.0};
    p.qDriverFromHeadRotation = {1.0, 0.0, 0.0, 0.0};
    p.qRotation = {1.0, 0.0, 0.0, 0.0};
    p.deviceIsConnected = false;
    p.poseIsValid = false;
    p.result = vr::TrackingResult_Uninitialized;
    return p;
}

static bool IsFinite3(const double v[3]) noexcept {
    return std::isfinite(v[0]) && std::isfinite(v[1]) && std::isfinite(v[2]) &&
           std::abs(v[0]) < 100.0 && std::abs(v[1]) < 100.0 && std::abs(v[2]) < 100.0;
}

static bool BuildPose(const SlotSnapshot& snap, double age_s, vr::DriverPose_t& out) noexcept {
    if (!IsFinite3(snap.pos)) {
        return false;
    }
    const double qx = snap.rot[0];
    const double qy = snap.rot[1];
    const double qz = snap.rot[2];
    const double qw = snap.rot[3];
    const double norm = std::sqrt(qx * qx + qy * qy + qz * qz + qw * qw);
    if (!std::isfinite(norm) || norm < 0.5) {
        return false;
    }

    out = MakeDisconnectedPose();
    out.deviceIsConnected = true;
    out.poseIsValid = true;
    out.result = vr::TrackingResult_Running_OK;
    const double lead = std::isfinite(snap.lead_s) ? snap.lead_s : 0.0;
    out.poseTimeOffset = std::clamp(-age_s + lead, -0.050, 0.025);
    out.vecPosition[0] = snap.pos[0];
    out.vecPosition[1] = snap.pos[1];
    out.vecPosition[2] = snap.pos[2];
    out.qRotation.w = qw / norm;
    out.qRotation.x = qx / norm;
    out.qRotation.y = qy / norm;
    out.qRotation.z = qz / norm;
    if (IsFinite3(snap.vel)) {
        out.vecVelocity[0] = snap.vel[0];
        out.vecVelocity[1] = snap.vel[1];
        out.vecVelocity[2] = snap.vel[2];
    }
    return true;
}

template <typename T>
static T* GetInterface(vr::IVRDriverContext* ctx, const char* version) noexcept {
    if (!ctx) return nullptr;
    vr::EVRInitError err = vr::VRInitError_None;
    void* ptr = ctx->GetGenericInterface(version, &err);
    return (err == vr::VRInitError_None) ? static_cast<T*>(ptr) : nullptr;
}

class ForearmTracker final : public vr::ITrackedDeviceServerDriver {
public:
    explicit ForearmTracker(bool left) noexcept : left_(left), pose_(MakeDisconnectedPose()) {}

    const char* Serial() const noexcept {
        return left_ ? "NYADES-PULSE-FOREARM-L" : "NYADES-PULSE-FOREARM-R";
    }
    const char* RolePath() const noexcept {
        return left_ ? "/devices/nyades_pulse_forearm/NYADES-PULSE-FOREARM-L"
                     : "/devices/nyades_pulse_forearm/NYADES-PULSE-FOREARM-R";
    }
    const char* RoleValue() const noexcept {
        return left_ ? "TrackerRole_LeftElbow" : "TrackerRole_RightElbow";
    }

    bool Added() const noexcept { return added_; }
    bool Active() const noexcept { return index_ != vr::k_unTrackedDeviceIndexInvalid; }

    void BindHost(vr::IVRServerDriverHost* host, vr::IVRProperties* props, vr::IVRSettings* settings) noexcept {
        host_ = host;
        props_ = props;
        settings_ = settings;
    }

    void EnsureRoleDefault() noexcept {
        if (!settings_) return;
        char current[64]{};
        vr::EVRSettingsError err = vr::VRSettingsError_None;
        settings_->GetString(vr::k_pch_Trackers_Section, RolePath(), current, sizeof(current), &err);
        if (err != vr::VRSettingsError_None || current[0] == '\0') {
            settings_->SetString(vr::k_pch_Trackers_Section, RolePath(), RoleValue());
        }
    }

    bool EnsureAdded() noexcept {
        if (added_) return true;
        if (!host_) return false;
        EnsureRoleDefault();
        added_ = host_->TrackedDeviceAdded(Serial(), vr::TrackedDeviceClass_GenericTracker, this);
        return added_;
    }

    void SubmitPose(const vr::DriverPose_t& p) noexcept {
        pose_ = p;
        live_ = p.poseIsValid && p.deviceIsConnected;
        if (host_ && index_ != vr::k_unTrackedDeviceIndexInvalid) {
            host_->TrackedDevicePoseUpdated(index_, pose_, sizeof(pose_));
        }
    }

    void DisconnectIfNeeded() noexcept {
        if (!live_ && !pose_.deviceIsConnected) return;
        SubmitPose(MakeDisconnectedPose());
    }

    vr::EVRInitError Activate(uint32_t unObjectId) override {
        index_ = unObjectId;
        if (!props_) return vr::VRInitError_Driver_Failed;

        vr::CVRPropertyHelpers helpers(props_);
        const vr::PropertyContainerHandle_t c = helpers.TrackedDeviceToPropertyContainer(index_);
        if (!c) return vr::VRInitError_Driver_Failed;

        helpers.SetStringProperty(c, vr::Prop_ManufacturerName_String, "Nyades");
        helpers.SetStringProperty(c, vr::Prop_ModelNumber_String, left_ ? "Nyades Forearm L" : "Nyades Forearm R");
        helpers.SetStringProperty(c, vr::Prop_SerialNumber_String, Serial());
        helpers.SetStringProperty(c, vr::Prop_RegisteredDeviceType_String,
                                  left_ ? "nyades_pulse_forearm/NYADES-PULSE-FOREARM-L"
                                        : "nyades_pulse_forearm/NYADES-PULSE-FOREARM-R");
        helpers.SetStringProperty(c, vr::Prop_TrackingSystemName_String, "nyades_pulse_forearm");
        helpers.SetStringProperty(c, vr::Prop_RenderModelName_String, "{htc}/rendermodels/vr_tracker_vive_3_0");
        helpers.SetStringProperty(c, vr::Prop_InputProfilePath_String, "{htc}/input/vive_tracker_profile.json");
        helpers.SetStringProperty(c, vr::Prop_ControllerType_String,
                                  left_ ? "vive_tracker_left_elbow" : "vive_tracker_right_elbow");
        helpers.SetInt32Property(c, vr::Prop_ControllerRoleHint_Int32, vr::TrackedControllerRole_OptOut);
        helpers.SetBoolProperty(c, vr::Prop_DeviceIsWireless_Bool, true);
        helpers.SetBoolProperty(c, vr::Prop_DeviceProvidesBatteryStatus_Bool, false);
        helpers.SetBoolProperty(c, vr::Prop_WillDriftInYaw_Bool, false);
        helpers.SetBoolProperty(c, vr::Prop_Identifiable_Bool, false);
        helpers.SetBoolProperty(c, vr::Prop_NeverTracked_Bool, false);

        return vr::VRInitError_None;
    }

    void Deactivate() override {
        index_ = vr::k_unTrackedDeviceIndexInvalid;
        live_ = false;
        pose_ = MakeDisconnectedPose();
    }

    void EnterStandby() override {
        DisconnectIfNeeded();
    }

    void* GetComponent(const char*) override { return nullptr; }

    void DebugRequest(const char*, char* pchResponseBuffer, uint32_t unResponseBufferSize) override {
        if (pchResponseBuffer && unResponseBufferSize > 0) {
            pchResponseBuffer[0] = '\0';
        }
    }

    vr::DriverPose_t GetPose() override {
        return pose_;
    }

private:
    bool left_;
    bool added_ = false;
    bool live_ = false;
    vr::TrackedDeviceIndex_t index_ = vr::k_unTrackedDeviceIndexInvalid;
    vr::DriverPose_t pose_;
    vr::IVRServerDriverHost* host_ = nullptr;
    vr::IVRProperties* props_ = nullptr;
    vr::IVRSettings* settings_ = nullptr;
};

class Provider final : public vr::IServerTrackedDeviceProvider {
public:
    Provider() noexcept : trackers_{ForearmTracker(true), ForearmTracker(false)} {}

    vr::EVRInitError Init(vr::IVRDriverContext* pDriverContext) override {
        host_ = GetInterface<vr::IVRServerDriverHost>(pDriverContext, vr::IVRServerDriverHost_Version);
        props_ = GetInterface<vr::IVRProperties>(pDriverContext, vr::IVRProperties_Version);
        settings_ = GetInterface<vr::IVRSettings>(pDriverContext, vr::IVRSettings_Version);
        if (!host_ || !props_ || !settings_) {
            return vr::VRInitError_Init_InterfaceNotFound;
        }
        qpc_freq_ = QpcFreq();
        heartbeat_interval_qpc_ = (qpc_freq_ * 150u) / 1000u;

        for (auto& tracker : trackers_) {
            tracker.BindHost(host_, props_, settings_);
            tracker.EnsureRoleDefault();
        }

        OpenSharedMemory();
        return vr::VRInitError_None;
    }

    void Cleanup() override {
        for (auto& tracker : trackers_) {
            tracker.DisconnectIfNeeded();
            tracker.Deactivate();
        }
        if (shm_) {
            shm_->driver_active_mask.store(0u, std::memory_order_release);
            shm_->driver_heartbeat_qpc.store(0u, std::memory_order_release);
            UnmapViewOfFile(shm_);
            shm_ = nullptr;
        }
        if (shm_handle_) {
            CloseHandle(shm_handle_);
            shm_handle_ = nullptr;
        }
        host_ = nullptr;
        props_ = nullptr;
        settings_ = nullptr;
    }

    const char* const* GetInterfaceVersions() override {
        return vr::k_InterfaceVersions;
    }

    void RunFrame() override {
        if (!host_ || host_->IsExiting()) return;

        vr::VREvent_t ev{};
        while (host_->PollNextEvent(&ev, sizeof(ev))) {
            // Drain server events without blocking
        }

        if (!shm_) {
            OpenSharedMemory();
            if (!shm_) return;
        }

        const uint64_t now_qpc = QpcNow();
        if (now_qpc - last_heartbeat_qpc_ >= heartbeat_interval_qpc_) {
            last_heartbeat_qpc_ = now_qpc;
            shm_->driver_heartbeat_qpc.store(now_qpc, std::memory_order_release);
        }

        const double inv_freq = 1.0 / static_cast<double>(qpc_freq_ > 0 ? qpc_freq_ : 1u);
        uint32_t mask = 0u;
        for (size_t i = 0; i < 2; ++i) {
            SlotSnapshot snap{};
            const bool read_ok = ReadSlot(shm_->slot[i], snap);
            double age_s = 999.0;
            if (read_ok && snap.active && snap.updated_qpc > 0) {
                const uint64_t diff = (now_qpc >= snap.updated_qpc)
                                          ? (now_qpc - snap.updated_qpc)
                                          : (snap.updated_qpc - now_qpc);
                age_s = static_cast<double>(diff) * inv_freq;
            }
            const bool fresh = read_ok && snap.active && snap.updated_qpc > 0 && age_s <= kStaleTimeoutSec;

            if (fresh) {
                const double signed_age = (now_qpc >= snap.updated_qpc) ? age_s : 0.0;
                vr::DriverPose_t pose{};
                if (BuildPose(snap, signed_age, pose)) {
                    if (trackers_[i].EnsureAdded() && trackers_[i].Active()) {
                        trackers_[i].SubmitPose(pose);
                        mask |= (1u << static_cast<uint32_t>(i));
                    }
                } else {
                    trackers_[i].DisconnectIfNeeded();
                }
            } else {
                trackers_[i].DisconnectIfNeeded();
            }
        }
        shm_->driver_active_mask.store(mask, std::memory_order_release);
    }

    bool ShouldBlockStandbyMode() override { return false; }
    void EnterStandby() override {
        for (auto& tracker : trackers_) {
            tracker.EnterStandby();
        }
    }
    void LeaveStandby() override {}

private:
    void OpenSharedMemory() noexcept {
        if (shm_) return;
        shm_handle_ = CreateFileMappingW(
            INVALID_HANDLE_VALUE,
            nullptr,
            PAGE_READWRITE,
            0,
            static_cast<DWORD>(sizeof(SharedStateV2)),
            kShmName);
        if (!shm_handle_) return;
        const bool created = (GetLastError() != ERROR_ALREADY_EXISTS);
        void* view = MapViewOfFile(shm_handle_, FILE_MAP_ALL_ACCESS, 0, 0, sizeof(SharedStateV2));
        if (!view) {
            CloseHandle(shm_handle_);
            shm_handle_ = nullptr;
            return;
        }
        shm_ = static_cast<SharedStateV2*>(view);
        if (created || shm_->magic != kShmMagic || shm_->version != kShmVersion) {
            std::memset(view, 0, sizeof(SharedStateV2));
            shm_->magic = kShmMagic;
            shm_->version = kShmVersion;
        }
        shm_->qpc_freq = qpc_freq_;
        const uint64_t now_qpc = QpcNow();
        last_heartbeat_qpc_ = now_qpc;
        shm_->driver_heartbeat_qpc.store(now_qpc, std::memory_order_release);
    }

    std::array<ForearmTracker, 2> trackers_;
    vr::IVRServerDriverHost* host_ = nullptr;
    vr::IVRProperties* props_ = nullptr;
    vr::IVRSettings* settings_ = nullptr;
    HANDLE shm_handle_ = nullptr;
    SharedStateV2* shm_ = nullptr;
    uint64_t qpc_freq_ = 1;
    uint64_t heartbeat_interval_qpc_ = 1;
    uint64_t last_heartbeat_qpc_ = 0;
};

} // namespace nyades::forearm

extern "C" __declspec(dllexport) void* HmdDriverFactory(const char* pInterfaceName, int* pReturnCode) {
    static nyades::forearm::Provider provider;
    if (pInterfaceName && std::strcmp(pInterfaceName, vr::IServerTrackedDeviceProvider_Version) == 0) {
        if (pReturnCode) *pReturnCode = vr::VRInitError_None;
        return &provider;
    }
    if (pReturnCode) *pReturnCode = vr::VRInitError_Init_InterfaceNotFound;
    return nullptr;
}
