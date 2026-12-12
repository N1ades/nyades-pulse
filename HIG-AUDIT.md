# Nyades Pulse 0.3.0-rc.3 | Windows x64 | 12 December 2026

**Windows adaptation of Apple's design guidance.** This is not an Apple framework, a pixel-exact recreation of Apple optics, or an Apple certification.

## What changed after RC2

- **[Materials and hierarchy](https://developer.apple.com/design/human-interface-guidelines/materials).** The system backdrop that looked solid on the user's actual desktop was replaced with a premultiplied GPU surface. The floating navigation has one moving optical selection with a clipped, stronger system backdrop and a directional rim. The UI does not take a desktop screenshot, sample other apps, or draw an imitation of the desktop. Dense controls and rule inspectors stay solid. A low-opacity setting no longer puts a rectangular dark patch behind the watch instructions.
- **[Adopting Liquid Glass](https://developer.apple.com/documentation/technologyoverviews/adopting-liquid-glass).** A small Pulse / Touch / OSC / Tools group remains separate from the work area. Pulse offers the next step, not a grid of settings or an empty chart. Tools keeps the full connection diagnostics, device controls, additional outputs and Studio.
- **[Feedback](https://developer.apple.com/design/human-interface-guidelines/feedback).** Checking Windows, Windows pairing and a sent D3 confirmation are different states. Pulse only asks for the watch checkmark after the confirmation packet has been sent. A missing D3 links to Windows Bluetooth settings. No prompt? opens help in place. Cancel / Escape is available during attempts on Pulse, Watch connection and Alerts. A failed link no longer claims the watch is waiting for input.
- **[Motion](https://developer.apple.com/design/human-interface-guidelines/motion) and [accessibility](https://developer.apple.com/design/human-interface-guidelines/accessibility).** Keyboard focus moves with Tab / Shift+Tab. Enter / Space activate controls. Escape dismisses an overlay or edit first. A press on Cancel cannot turn into Retry as a timeout arrives. Reduce motion removes the slide. Reduce transparency makes the client opaque. Hue Shift only alters the accent. These tests are not a screen reader certification.

## What the controls do

**Watch.** Normal Connect uses an existing session. Only an explicit Pair watch may start a fresh handshake. Neither retry nor cancel removes a Windows Bluetooth bond. A confirmation timeout ends the attempt without deleting an existing pairing. Availability, pairing and the actual D3 response are separate observations.

**Touch.** Simulate touch stays local. Send D3 test requests one real watch notification only on deliberate activation with a ready device. Vibration follows the watch's settings. A software reply does not verify motor movement. The eight VRChat receiver zones remain opt-in. The cooldown is shared by touch notifications and manual tests.

**OSC.** Custom typed rules can operate without a watch when their source is a contact. Preview doesn't send. Apply commits a draft. The local rule output is separate from the legacy VRChat output and chatbox. It does not evaluate arbitrary code.

## How to read the evidence

At 150% scaling on the same 3840 x 2160 desktop, a 1470 x 1050 cloaked test client switched Pulse / Touch 24 times. The 95th percentile from beginning UI work through GPU submit was 8.44 ms, maximum 8.88 ms. In an unchanged 2.06-second offline interval it submitted one frame. This measures application work, not visible screen latency, guaranteed FPS or Bluetooth timing.

[Windows HostBackdropBrush](https://learn.microsoft.com/en-us/uwp/api/windows.ui.composition.compositor.createhostbackdropbrush) and [DXGI composition](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_2/nf-dxgi1_2-idxgifactory2-createswapchainforcomposition) do the compositing. A real Windows host is different from Apple's refraction model. The clipped brush increases the filtered contribution under the moving selection; it doesn't sample or geometrically distort the user's desktop. If native composition or the device fails, Pulse uses a solid GDI fallback.

Hidden native acceptance, a mock watch, black / white alpha checks and an independently captured test-only HWND each answer a different question. A passing API call or an offscreen render alone is not proof of what appeared on the user's display. No production settings, watch data or desktop imagery are part of the test fixtures.
