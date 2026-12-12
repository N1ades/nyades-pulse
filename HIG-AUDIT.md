# Nyades Pulse · 0.3.0-rc.2 · Windows x64 · 12 December 2026

This is a Windows adaptation, not an Apple framework or a claim of Apple certification.

## HIG inspection

- [Navigation and materials](https://developer.apple.com/documentation/technologyoverviews/adopting-liquid-glass): the previous eight-tab strip and four dashboard cards competed for attention. A compact Pulse / Touch / OSC / Tools group is distinct from content. The first three destinations stay one action away; secondary pages are named in Tools.
- [Toolbars](https://developer.apple.com/design/human-interface-guidelines/toolbars): the title and window actions sit outside the navigation group. Startup, data folder and quit are in Tools. Each primary destination has a text label and a consistent glyph. Escape closes Tools without activating the underlying view.
- [Materials](https://developer.apple.com/design/human-interface-guidelines/materials): no painted waveform wallpaper and no nested glass panels. Windows composes the backdrop. Editor fields and dense inspectors remain opaque. Text gets extra local tint at low opacity. Hue shift changes the accent, not warning and status colors.
- [Motion](https://developer.apple.com/design/human-interface-guidelines/motion): selected navigation eases to its destination; pointer pressure and that motion disappear with Reduce motion. A static offline view should not render continuously. Keyboard navigation is immediate.
- [Accessibility](https://developer.apple.com/design/human-interface-guidelines/accessibility): Tab / Shift+Tab traverse controls; Enter / Space activate. Dedicated test controls come before zone switches in the focus order. Check reduced transparency and motion, 100 / 125 / 150% scaling, light / dark, and low opacity over opposing backgrounds. These are visual and keyboard checks, not a Narrator or UI Automation certification.

## Task walkthrough

- Offline: read the status and use the single next action. For an authentication mismatch, Check connection exposes the diagnostic instead of repeatedly reconnecting. Pairing is never initiated just by opening the page.
- Live: view BPM, dynamic plot and available statistics. Watch details opens the control page. Disconnected views contain neither an empty plot nor previous sensor values.
- Touch: simulate locally or send one explicit test to a ready connected D3. Configuring a rule does not require the watch. OSC opens typed rules with a named link to VRChat output and chatbox.
- On the same nominal 3840 × 2160 desktop, the release fixture uses a 1470 × 1050 client at 150%. The separate reviewer verified keyboard, pointer, page routing and a 120-case light/dark × opacity × DPI × state matrix. The lowest measured contrast in the sampled captions was 4.99:1.

## Measurement boundaries

The profiler uses a pair of non-activating, cloaked Windows test surfaces with DWM enabled. In the first like-for-like release-mode run, 24 synthetic Pulse ↔ Touch switches fell from 138.39 ms p95 through submit to 8.67 ms; 24 hue changes fell from 70.13 to 4.58 ms. Unchanged offline frames submitted in about two seconds fell from 123 to 1. These are engineering measurements, not display latency, frame-rate guarantees, Bluetooth delivery or physical vibration.

[Windows redirects premultiplied alpha](https://learn.microsoft.com/en-us/windows/win32/api/dwmapi/ne-dwmapi-dwmwindowattribute) on build 26100 and later. The program also requires [Desktop Acrylic](https://learn.microsoft.com/en-us/windows/win32/api/dwmapi/ne-dwmapi-dwm_systembackdrop_type) to be accepted and read back, or uses opaque output. Acrylic can become solid when the app is inactive or the system suppresses effects. No screen pixels or unrelated windows are captured. A successful DWM request is not a screenshot of the active desktop.
