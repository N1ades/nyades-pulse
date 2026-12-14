#pragma once
#include <array>
#include <cstdint>
#include <optional>

namespace nyades::elbow {
using Tick = std::uint64_t; // Shared monotonic host clock, nanoseconds. Zero is invalid.
inline constexpr Tick ms = 1000000;

enum class Hand : std::uint32_t { Left=1, Right=2 };
enum class Claim { Absent, Demonstration, Ambiguous, VerifiedHardware };
enum class Reference { Unknown, Wrist, Joint, UpperArmTracker };

// These fields come from the trusted process/session, not an anonymous frame.
struct Lease {
    Hand hand{};
    Tick channel{}, generation{}, watch_session{}, watch_stream{}, optical_epoch{}, origin_epoch{}, mount_profile{}, universe{};
    auto operator==(const Lease&) const -> bool = default;
};
struct Evidence {
    Lease lease;
    Claim claim{};
    bool authenticated{}, on_wrist{}, mapped_time{}, independent_origin{}, exclusive_role{};
};
struct Limits {
    Tick fused_age{}, optical_age{}, imu_age{}, packet_age{}, mapping_error{};
};
struct Frame {
    Lease lease;
    Tick sequence{}, fused{}, optical{}, imu_lower{}, imu_upper{}, packet_arrival{}, emitted{};
    Reference reference{};
    std::array<double,3> raw_position_m{};
    std::array<double,4> raw_rotation_xyzw{};
    std::array<double,3> raw_head_m{}, raw_wrist_m{};
};

enum class Failure { None, NoClock, Lease, Time, Orientation, Envelope, Jump, Sequence, Reference };
class Gate {
    Limits limits_;
    Failure denied_{};
    std::optional<Lease> lease_;
    std::optional<Frame> pending_, committed_;
    Tick last_channel_{}, last_generation_{}, armed_at_{}, checked_at_{}, sequence_{}, optical_{},
         imu_lower_{}, imu_upper_{}, packet_arrival_{};
    auto eligible(const Evidence& e) const noexcept -> bool;
    auto time_ok(const Frame& f, Tick now) const noexcept -> bool;
    auto advance(const Evidence& e, Tick now) noexcept -> bool;
public:
    explicit Gate(Limits limits) noexcept : limits_(limits) {}
    auto begin(const Evidence& e, Tick now) noexcept -> bool;
    auto offer(const Frame& f, const Evidence& e, Tick now) noexcept -> bool;
    auto next(const Evidence& e, Tick now) noexcept -> std::optional<Frame>;
    auto view(Tick now) const noexcept -> std::optional<Frame>;
    auto failure() const noexcept -> Failure { return denied_; }
    auto armed() const noexcept -> bool { return lease_.has_value(); }
    void stop() noexcept;
};
}
