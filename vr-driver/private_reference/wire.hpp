#pragma once
#include "optical.hpp"
#include "../nyades_pulse_elbow/diagnostic_wire.hpp"
#include <bit>
namespace nyades::reference::wire {
using elbow::diag::Byte;
using elbow::diag::PublicKey;
using SecretKey=std::array<Byte,104>;
using Challenge=std::array<Byte,40>;
using Ack=std::array<Byte,64>;
using Receipt=std::array<Byte,176>;
using Bytes=std::array<Byte,320>;
inline constexpr std::size_t body=256, signature=64;
enum class Scope:Byte { Optical=1, Forearm=2, ForearmBootstrap=3 };
#if defined(NYADES_FOREARM_OUTPUT)
inline constexpr auto default_scope=Scope::Forearm;
#elif defined(NYADES_FOREARM_BOOTSTRAP)
inline constexpr auto default_scope=Scope::ForearmBootstrap;
#else
inline constexpr auto default_scope=Scope::Optical;
#endif
enum class Kind:Byte {Arm=1, PhysicalUpperArmProbe=2, Stop=3};
struct Message { Kind kind; Arm arm; std::optional<Captured> next; };
inline auto num(std::span<const Byte> b,std::size_t o) noexcept -> Tick {
    Tick v{};for(std::size_t i=0;i<8;++i)v|=static_cast<Tick>(b[o+i])<<(i*8);
    return v;
}
inline void put(std::span<Byte> b,std::size_t o,Tick n) noexcept {
    for(std::size_t i=0;i<8;++i)b[o+i]=static_cast<Byte>(n>>(i*8));
}
template<std::size_t N> auto read(std::span<const Byte> b,std::size_t o) noexcept -> std::array<double,N> {
    std::array<double,N> out{};
    for(std::size_t i=0;i<N;++i)out[i]=std::bit_cast<double>(num(b,o+8*i));return out;
}
template<std::size_t N> void put(std::span<Byte> b,std::size_t o,const std::array<double,N>& x) noexcept {
    for(std::size_t i=0;i<N;++i)put(b,o+8*i,std::bit_cast<Tick>(x[i]));
}
class Key {
    BCRYPT_ALG_HANDLE alg_{};
    BCRYPT_KEY_HANDLE key_{};
public:
    Key() noexcept;
    ~Key() noexcept;
    Key(const Key&)=delete;
    auto operator=(const Key&)->Key& =delete;
    auto generate() noexcept -> bool;
    auto import(PublicKey) noexcept -> bool;
    auto import(SecretKey&) noexcept -> bool;
    auto public_blob() const noexcept -> std::optional<PublicKey>;
    auto secret_blob(SecretKey&) const noexcept -> bool;
    auto sign(Bytes&) const noexcept -> bool;
    auto verify(const Bytes&) const noexcept -> bool;
    auto attest(std::span<const Byte>,std::span<Byte,64>) const noexcept ->bool;
    auto check_attestation(std::span<const Byte>,std::span<const Byte,64>) const noexcept ->bool;
    explicit operator bool() const noexcept {return key_!=nullptr;}
};
auto command(const Challenge&,const Id&,Kind,Tick seq,Tick emitted,
             std::optional<Captured> value=std::nullopt) noexcept -> Bytes;
class Verifier {
    Key key_;
    Hand side_;
    Scope scope_;
    Digest reference_;
    Challenge challenge_{};
    std::optional<Id> id_;
    Tick first_{}, previous_{}, accepted_{},sequence_{},query_{};
public:
    Verifier(PublicKey,Hand,Digest,Scope=default_scope) noexcept;
    auto ready() const noexcept ->bool{return key_ && valid_side(side_) && present(reference_);}
    auto begin(Tick now) noexcept ->std::optional<Challenge>;
    auto accept(const Bytes&,Tick now) noexcept ->std::optional<Message>;
    auto acknowledge(const Id&,Tick at) noexcept ->std::optional<Ack>;
    auto receipt(const Submission&) const noexcept ->std::optional<Receipt>;
    void retire() noexcept;
};
}
