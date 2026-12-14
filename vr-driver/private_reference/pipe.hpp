#pragma once
#include "provider.hpp"
#include "wire.hpp"
#include "../nyades_pulse_elbow/win_local_channel.hpp"
#include <atomic>
#include <condition_variable>
#include <thread>
namespace nyades::reference {
struct LocalPolicy {
    std::wstring pipe;
    wire::PublicKey key{};
    Hand side{};
    Digest reference{};
    elbow::win_channel::CheckPeer peer{};
    void* context{};
    Closed game_closed{};
    wire::Scope scope{wire::default_scope};
};
class LocalFeed final:public Feed {
    struct Active {
        Arm arm;Tick updated{},accepted{};bool offered{};std::optional<Captured> next;std::optional<Submission> submission;
    };
    LocalPolicy policy_;
    std::mutex m_;
    std::condition_variable changed_;
    std::thread worker_;
    HANDLE wake_{};
    bool quitting_{},listening_{};
    std::uint64_t selection_{};
    Tick consumed_generation_{};
    std::atomic<std::uint64_t> authority_{1};
    std::optional<Active> active_;
    auto alive(Tick) const noexcept ->bool;
    void revoke() noexcept; // m_ held
    void disconnect(std::uint64_t) noexcept;
    void work() noexcept;
public:
    explicit LocalFeed(LocalPolicy) noexcept;
    ~LocalFeed() noexcept;
    void listen() noexcept override;
    void suspend() noexcept override;
    auto poll() noexcept ->Packet override;
    void accept(const Id&,Tick) noexcept override;
    void submitted(const Submission&) noexcept override;
    auto active(const Id&,Tick) noexcept ->bool override;
    auto version() const noexcept ->std::uint64_t override{return authority_.load(std::memory_order_acquire);}
};
}
