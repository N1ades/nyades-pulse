#pragma once
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <bcrypt.h>
#include "gate.hpp"
#include <span>
namespace nyades::elbow::diag {
using Byte=std::uint8_t;
using PublicKey=std::array<Byte,72>;   // BCRYPT_ECCPUBLIC_BLOB for ECDSA P-256
using Challenge=std::array<Byte,40>; // NYC1, version 1, three zero bytes, 32 random bytes
using Wire=std::array<Byte,144>;
inline constexpr std::size_t body_size=80,signature_size=64;
enum class Kind : Byte { Waiting=1, Ambiguous=2, DiagnosticOnly=3, Stale=4, Stop=5 };
struct Report {
    Kind kind{};
    std::optional<Hand> side;
    Tick sequence{}, observed{}, optical_epoch{};
};
auto qpc_now() noexcept -> Tick;
auto sha256(std::span<const Byte>,std::span<Byte,32>) noexcept -> bool;

class Verifier {
    BCRYPT_ALG_HANDLE alg_{};
    BCRYPT_KEY_HANDLE key_{};
    Challenge challenge_{};
    std::optional<Hand> hand_;
    Tick began_{}, last_sequence_{}, last_time_{};
public:
    explicit Verifier(const PublicKey& public_key) noexcept;
    ~Verifier() noexcept;
    Verifier(const Verifier&)=delete;
    auto operator=(const Verifier&)->Verifier& = delete;
    auto begin(Hand,Tick now) noexcept -> std::optional<Challenge>;
    auto accept(std::span<const Byte>,Tick now) noexcept -> std::optional<Report>;
    void retire() noexcept;
    auto provisioned() const noexcept -> bool { return key_!=nullptr; }
};
}
