# Pulse VR diagnostics

The designated QA build starts local capture when Pulse starts, with no user action.
The default build continues to log only structured subsystem outcomes; it does not persist movement.
1. Add a typed replay stream alongside the existing app log. Persist bounded D3 register batches and domain times before pairing decisions; persist pairing decisions and counters. No transport payloads, device addresses, credentials or message contents.
2. Record live pose input and model output only in the QA build; carry session and monotonic time through the same bounded queue. No new sensor, application launch, or network activity is caused by capture.
3. Link driver-side capture through UTC/monotonic relative time, stream generation and sequence. Keep external VRChat observations separate from what Pulse actually saw.
4. Test overflow, disk errors, recording disabled by default, operational thresholds, and abrupt/normal stop. Verify replay from a synthetic session before any test invitation.
