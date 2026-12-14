
#pragma once
#include "diagnostic_wire.hpp"

namespace nyades::elbow::posev2 {
using diag::Byte;
using diag::PublicKey;
using Challenge=std::array<Byte,40>;
using Ack=std::array<Byte,64>;
using Wire=std::array<Byte,320>;
inline constexpr auto body_size=256u,signature_size=64u;
enum class Kind : Byte { Arm=1, Pose=2, Stop=3 };
struct Profile {
    Hand side{};
    Tick mount_profile{};
};
// A signed message is not a quality certificate. Only enrolled profile +
// process identity + Provider authority can reach the registered device.
struct Message {
    Kind kind{};
    Lease lease;
    Tick emitted{}, sequence{}, universe{};
    std::optional<Frame> next;
};
class Verifier {
    BCRYPT_ALG_HANDLE alg_{};
    BCRYPT_KEY_HANDLE key_{};
    Profile profile_;
    Challenge challenge_{};
    std::optional<Lease> lease_;
    Tick channel_{}, began_{}, sequence_{}, emitted_{}, arm_at_{}, universe_{};
public:
    Verifier(const PublicKey&,Profile) noexcept;
    ~Verifier() noexcept;
    Verifier(const Verifier&)=delete;
    auto operator=(const Verifier&)->Verifier& = delete;
    auto provisioned() const noexcept -> bool;
    auto begin(Hand,Tick channel,Tick now) noexcept -> std::optional<Challenge>;
    auto accept(std::span<const Byte>,Tick now) noexcept -> std::optional<Message>;
    // Call only in the trusted receiver after Provider's explicit arm accepted.
    auto acknowledge(const Lease&,Tick accepted_at,Tick universe) noexcept -> std::optional<Ack>;
    void retire() noexcept;
};
}
