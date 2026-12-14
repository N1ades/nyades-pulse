#pragma once
#include <cstdint>
/// Managed child actions: 1=live wait, 2=runtime-disabled wait proof, 3=offline render proof.
/// Manual CLI actions: 4=wait preview, 5=stop 0.2 preview; require both remaining arguments zero.
/// Managed child passes its direct parent's PID and the actual standard-input read handle.
/// No status asserts VRChat support or measured tracker data. This entry does not publish pose.
extern "C" int PulseDashboardMain(unsigned action,unsigned parent_pid,std::uintptr_t inherited_input) noexcept;

// Caller provides exactly 1700 x 446 x 4 writable BGRA bytes; 1=success, 0=unavailable.
extern "C" int PulseArmatureExample(std::uint8_t* pixels,std::uint32_t count,
    std::uint32_t side,std::uint32_t view,std::uint32_t tick) noexcept;
