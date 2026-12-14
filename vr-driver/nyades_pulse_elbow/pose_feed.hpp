
#pragma once
#include "diagnostic_pipe.hpp"
#include "pose_wire.hpp"
#include "provider.hpp"
#include <atomic>
#include <condition_variable>

namespace nyades::elbow::posev2 {
struct Policy {
    std::wstring name;
    PublicKey key{};
    // Enrollment binds the validated upper-arm mounting model and independently
    // calibrated raw writer-space output. HMD input universe equality alone does not qualify it.
    Profile profile{};
    void* peer_context{};
    diag::CheckPeer peer{};
};
class PoseFeed final : public Feed {
    struct Active {
        Lease lease;
        Tick updated{}, accepted{};
        bool offered_arm{};
        std::optional<Frame> next;
    };
    Policy policy_;
    std::mutex mutex_;
    std::condition_variable changed_;
    std::thread worker_;
    HANDLE wake_{};
    bool quitting_{};
    std::optional<Hand> side_;
    std::optional<Active> current_;
    Tick selection_{}, last_generation_{};
    std::atomic<Tick> authority_{1};
    void bump_authority_locked() noexcept;
    auto valid(Tick now) const noexcept -> bool;
    void revoke_locked() noexcept;
    void run() noexcept;
    auto receive_arm(Tick selection,const Message&) noexcept -> bool;
    auto wait_accepted(Tick selection) noexcept -> Tick;
    auto receive_pose(Tick selection,const Message&) noexcept -> bool;
    void disconnected(Tick selection) noexcept;
public:
    explicit PoseFeed(Policy) noexcept;
    ~PoseFeed() noexcept;
    PoseFeed(const PoseFeed&)=delete;
    auto operator=(const PoseFeed&)->PoseFeed& = delete;
    void listen(Hand) noexcept override;
    void pause() noexcept override;
    auto requires_universe() const noexcept -> bool override {return true;}
    auto active(const Lease&,Tick) noexcept -> bool override;
    auto authority_epoch() const noexcept -> Tick override {return authority_.load(std::memory_order_acquire);}
    void arm_accepted(const Lease&,Tick) noexcept override;
    auto poll() noexcept -> Packet override;
    void retire() noexcept override;
    void status(Status) noexcept override {}
};
}
