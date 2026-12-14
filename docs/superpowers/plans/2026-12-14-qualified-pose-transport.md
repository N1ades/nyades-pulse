# Qualified upper-arm transport implementation plan

**Goal**: prove moving, correctly typed 6DoF frames reach a Valve fake host and disappear immediately on failed authority or freshness.

**Architecture:** Rust producer with separately typed validated Raw reference; Windows pipe with CNG P-256 challenge; C++ Provider/Gate with separate enrolled profile and mock-owned role. An unqualified model has no output.

**Tech**: Rust + MSVC C++20, Win32/CNG, Valve SDK 2.18.4, no live use.

**Spec**: docs/qualified-pose-path.md.

- [ ] Write native Pose-v2 verifier tests RED (challenge), then implement fixed decoder, replay prevention, ACK, identity/profile/time limits and domain separation; GREEN. Tests reject stale/future, all-zero, wrong nonce/kind/side/profile, altered signature, diagonal NaN, duplicate seq, Pose-before-Arm, pre-ACK samples.
- [ ] Extend fake Valve Provider test RED for wrong HMD universe at Arm & after new sample, then require HMD universe match and expose accepted arm to feed; GREEN. Legacy diagnostics/factory still no pose. Confirm C++ stores pose rotation WXYZ and strictly negative age, not future/frame render timestamps.
- [ ] Add same-logon constrained local message pipe, non-blocking feed mailbox, durable latch, no spoof/default endpoint. Verify exact Rust signer to native real CNG + actual local pipe to Provider fake host with 4 poses each hand; explicit Stop, abrupt loss, standby, universe mismatch, RTT or latest TTL overrun invalidate. Old connection never re-arms, never split release roles.
- [ ] Independent SDK math and source read association, Rust typed no fake candidates in app, independent production reviewer reproduces safety cases. Signed identity does not qualify a wrist solver; no release provisioning or hardware experiment, GO only offline plumbing.
