#pragma once
#include "trace.hpp"
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <thread>
#include <string>

namespace nyades::elbow {
inline constexpr wchar_t current_sidecar[]=L"elbow-driver-current.jsonl";
inline constexpr wchar_t previous_sidecar[]=L"elbow-driver-previous.jsonl";
inline constexpr wchar_t temporary_sidecar[]=L"elbow-driver-pending.jsonl";
inline constexpr wchar_t lock_sidecar[]=L"elbow-driver.lock";
class Sidecar final : public TraceLifecycle {
    Trace& trace_;
    const std::wstring directory_;
    HANDLE wake_{};
    std::thread worker_;
    std::array<char,33> rotated_run_{};
    std::array<char,32768> last_{};
    void run() noexcept;
    auto save(HANDLE held_lease=nullptr) noexcept -> bool;
public:
    // The test deliberately passes an isolated directory; entry.cpp is the
    // sole production resolver and resolves a fixed LocalAppData subdirectory.
    Sidecar(Trace&,std::wstring directory) noexcept;
    ~Sidecar() noexcept;
    Sidecar(const Sidecar&)=delete;
    auto operator=(const Sidecar&) -> Sidecar& = delete;
    void start() noexcept override;
    void stop() noexcept override;
    auto startup_failure() noexcept -> bool override;
};
enum class SidecarProfile {Qa,Health};
auto approved_runtime_sidecar_directory(SidecarProfile profile=SidecarProfile::Qa) noexcept -> std::wstring;
}
