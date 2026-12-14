# Local elbow diagnostics transport (Windows x64, opt-in)
> This is not a virtual pose source. No game pose, wrist orientation, body measurements,
> raw controller coordinates, or health readings are ever serialized.

The default Cargo feature set and command line do not initialize this transport. With the
explicit build feature `elbow-diagnostic-transport` and startup flag
`--elbow-diagnostic-transport`, only an already-running, foreground Auto Elbow diagnostic
can make the sender read existing provisioning. Entering the example, covering or leaving the
preview, stopping, and optical withdrawal revoke the sender. The channel never starts the
preview, watch sensors, VRChat, or SteamVR. Default behavior is fail closed.

## Local provisioning contract, not an installer

Provisioning is a separate, owner-approved operation. This patch cannot create/import a
persistent key, write configuration, or register a driver. It fails closed without **both**:

1. Existing dedicated current-user, non-exportable CNG P-256 signing key
   `Nyades Pulse Elbow Diagnostic v1` in Microsoft Software Key Storage Provider.
2. Signed `%LOCALAPPDATA%/NyadesPulse/ElbowTransport/producer-v1.json`:
   `version: 1`, `server_image` (absolute drive path reported by Windows for the
   locally installed `vrserver.exe`, exact case), `server_sha256` (hex SHA-256 of exact
   image), `producer_public_sha256` (hex SHA-256 of the signer CNG ECS1 ECC public
   blob), `signature` (128 lowercase hex characters, raw P-256 `r || s`).
   Sign SHA-256 of ASCII `NYADES.PULSE.ELBOW.POLICY.V1` plus NUL followed by the
   little-endian 32-bit UTF-8 path length, UTF-8 path, 32 image-hash bytes, and 32
   public-key-hash bytes. The local verifier rejects an unknown field, remote path,
   invalid signature and oversized file.

The sender pins the named pipe to the expected executable process/session, retains its
process handle and the opened image throughout the connection, and rechecks the handle
before sending. SteamVR image updates require a new approved pin; they do not silently
inherit authorization. The pin identifies the executable file of the pipe's server
process, not individual DLLs inside it. A CNG signature verifies use of a provisioned
key; it is not proof against malicious same-user process injection. The receiver needs
its own peer and trust policy. No valid qualified hardware-pose path is implemented.

## Offline proof

From the repository root on Windows x64, create an ignored QA directory and compile:

```powershell
New-Item -ItemType Directory -Force target/elbow-diagnostic | Out-Null
rustc --edition 2024 qa/elbow-diagnostic-proof/main.rs -o target/elbow-diagnostic/pulse-diagnostic-proof.exe
rustc --edition 2024 --test qa/elbow-diagnostic-proof/main.rs -o target/elbow-diagnostic/proof-tests.exe
target/elbow-diagnostic/proof-tests.exe --test-threads=1
cargo test --locked --offline --profile study --bin nyades-pulse --features elbow-diagnostic-transport elbow_diagnostic::
```

The independent fake host may create the test pipe
`\\.\pipe\Nyades.Pulse.Elbow.Diagnostic.v1.QA.<actual-host-pid>.<name>`. It must be
in the child's session. Invoke the proof executable with its name,
`waiting|ambiguous|diagnostic|stale|stop`, `left|right`, and optional hold in
milliseconds (0..1800). Give it the exact 104-byte ephemeral CNG P-256 private blob by
inherited anonymous stdin and **close the writer**, not a file or argument. It signs
one packet bound to the receiver's challenge, starting at sequence 1.
No app, actual runtime or watch is used, no persistent key or Crypto store is touched;
the fixture key parser is not part of the production app. The child rejects non-QA pipe
names. Use the independent receiver to confirm cross-process verification and reject a
replayed or altered packet.

Win32 reference: [CNG policy, key export](https://learn.microsoft.com/en-us/windows/win32/seccng/key-storage-property-identifiers), [NCryptSignHash](https://learn.microsoft.com/en-us/windows/win32/api/ncrypt/nf-ncrypt-ncryptsignhash), [pipe server PID](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-getnamedpipeserverprocessid), and [overlapped I/O](https://learn.microsoft.com/en-us/windows/win32/ipc/synchronous-and-overlapped-input-and-output).
