#pragma once
#include "diagnostic_wire.hpp"
#include <string>
namespace nyades::elbow::diag {
using Digest=std::array<Byte,32>;
struct ImagePin {
    // Exact signed release file from trusted installation metadata, not an
    // environment variable, user-supplied executable, or client packet.
    std::wstring path;
    Digest image_sha256, signer_sha256;
};
class SignedPeer {
    ImagePin pin_;
    HANDLE process_{}, image_{};
    DWORD pid_{};
    void clear() noexcept;
public:
    explicit SignedPeer(ImagePin pin) noexcept;
    ~SignedPeer() noexcept;
    SignedPeer(const SignedPeer&)=delete;
    auto operator=(const SignedPeer&)->SignedPeer& = delete;
    // Serialized on the pipe worker. Fail closed without provisioned anchors.
    auto check(DWORD) noexcept -> bool;
    static auto check_client(void*,DWORD) noexcept -> bool;
};
}
