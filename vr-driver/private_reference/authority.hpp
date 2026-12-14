#pragma once
#include "pipe.hpp"
namespace nyades::reference::authority {
struct Pin {std::wstring path;Digest sha;};
struct Enrollment {
    Pin producer;
    Pin runtime;
    std::wstring pipe;
    wire::PublicKey key;
    Hand side;
    Digest reference;
    Rigid trial_map;
};
class Peer {
    Pin pin_;
    HANDLE process_{},file_{};
    DWORD pid_{};
    void clear() noexcept;
public:
    explicit Peer(Pin);
    ~Peer() noexcept;
    Peer(const Peer&)=delete;
    auto operator=(const Peer&)->Peer& =delete;
    auto check(DWORD) noexcept->bool;
    static auto verify(void*,DWORD) noexcept->bool;
};
auto game_closed() noexcept->bool;
}
