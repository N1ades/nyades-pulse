# Pulse rc.30 · wrist endpoint and offline 3D

Local-only worktree based on rc.29 1cba0245. Preserve raw V1 diagnostic transport and role assignments.
No SteamVR/VRChat, app startup, connection to D3, registration or installation in QA.

1. Reproduce the missing-input dead end via native input events and preview controls. Add context-sensitive recovery, show the selected source's availability and explain comparison arms in the same card. Render offline PNGs, including absent, stale and ambiguous observations. In Pulse add a local synthetic 3D view that does not arm a device.
2. Start from the 48/58 cm device-origin fixture for a fixed 53 cm wrist. Add distinct controller and skeletal-wrist types, a fake-backed IVRInput_012 adapter for a single action snapshot and a separate Rust ABI for the estimated wrist. Validate roles, origins, levels, transforms and read budget. Keep real action ownership unavailable, no manifest registration.
3. Guard degenerate head and joint headings, separate shoulder estimation from the endpoint's reach gate. Compare against new held-out optical markers without fitting on the scored reference. No tracking output. Quantify unavailable and wrongly implied results.
4. Rebuild reviewed native bytes in this worktree only, run offline feature/default tests, WARP and the same executable's restricted proof. Hand off verifiable artifacts for independent audit.
