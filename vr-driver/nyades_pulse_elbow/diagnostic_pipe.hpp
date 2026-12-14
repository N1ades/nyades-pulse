#pragma once
#include "diagnostic_wire.hpp"
#include <mutex>
#include <thread>
#include <string>

namespace nyades::elbow::diag {
enum class PipeEvent { Idle, ClientVerified, PeerRejected, FrameRejected, Connected, Fresh, Stopped, Closed, NoAccess };
struct PipeAudit {
    PipeEvent event{};
    Tick at{}, sequence{}, observed{}, optical_epoch{}, channel_epoch{};
    std::optional<Hand> side;
};
using CheckPeer=bool(*)(void*,DWORD) noexcept;
using Observe=void(*)(void*,const PipeAudit&) noexcept;
struct PipePolicy {
    std::wstring name;
    PublicKey key{};
    void* peer_context{};
    CheckPeer peer{};
    void* audit_context{};
    Observe audit{};
};
class Pipe {
    PipePolicy policy_;
    std::mutex mutex_;
    std::thread worker_;
    HANDLE wake_{};
    bool quitting_{};
    std::optional<Hand> side_;
    std::uint64_t selection_{};
    std::optional<Report> current_;
    void run() noexcept;
    void put(std::uint64_t,std::optional<Report>) noexcept;
    void audit(PipeEvent,std::uint64_t selection=0,Tick channel=0,std::optional<Hand> hand={},const Report* report=nullptr) noexcept;
public:
    explicit Pipe(PipePolicy policy) noexcept;
    ~Pipe() noexcept;
    Pipe(const Pipe&)=delete;
    auto operator=(const Pipe&) -> Pipe& = delete;
    void listen(Hand) noexcept;
    void pause() noexcept;
    auto latest() noexcept -> std::optional<Report>;
};
}
