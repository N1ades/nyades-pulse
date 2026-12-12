# Product

<!-- impeccable:product-schema 1 -->

## Platform

Windows desktop, native Rust, Win32 layered surface and tiny-skia. This is not an Apple app.

## Users and purpose

Nyades Pulse links a Huawei Watch D3 to a Windows PC. A VRChat user needs to
choose which avatar touches matter, tell a quiet simulation from a real test
and map known events to a typed OSC message without writing a script.

## Evidence and boundaries

The supplied brief asks for touch vibration settings and testing, programmable
OSC output, better controls, hue shift and Apple Liquid Glass principles.
The working 0.2.0 baseline includes eight opt-in receivers, legacy telemetry
packs, watch and media workspaces, notification delivery and tray handling.
A watch acknowledgement is not proof of vibration. Hardware-dependent results
must not be inferred from local fixtures. No new cloud service or permissions.

## Working assumptions

Keep the existing English interface, local data, keyboard and mouse workflow.
Users may tune OSC while the watch is offline. Preserve legacy settings and
keep new send paths explicitly opt-in. Prefer understandable recovery to
silently replacing an invalid value.
