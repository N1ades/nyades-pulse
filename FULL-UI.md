# Full UI 04 · Design review

This is a **Simulation**, not an update to the installed app. Build the explicitly isolated target with `cargo build --offline --locked --profile study --features study`. The unqualified build is not a simulation and is not an audit tool. Version 04 has its own mutex, class, title and tray. No Bluetooth, startup registration, notification, UDP or owner settings. Light is the starting scenario for the simulation only.

### What changes from 03

- A floating sidebar groups all ten workspaces as Activity, Watch and Personalize, in the same order as keyboard traversal. Groups collapse. The simulation's watch state lives at the foot of the sidebar. A single toolbar material groups related utilities; Windows minimize/close stay separate. The title and contextual watch/output action sit directly over the document.
- **Pulse:** one main number and one plot. The colored history is extended under the leading panel, not drawn as a second thumbnail. The mirrored extension is decorative; only the real plot has selectable measurements. Use the pointer or focus the graph and use the arrow keys, Enter and Escape. The average is measured in readings, not wall-clock seconds.
- **Touch:** zone switches and all-zone behavior stay together. The inspector follows the selected zone, with its input path, threshold meter and separate local/D3 tests. The D3 button is a simulation in this target, including cooldown.
- **OSC:** the output master, port and saved rules stay in the list. The inspector separates condition and typed output. The preview does not apply the draft or send UDP. Add/Apply remains explicit. Stop does not require fixing an invalid draft.
- Controls retain stable hit targets and focus. Dense inspectors use an opaque reading surface. The exposed perimeter and functional controls are separate layers. Reduce Transparency suppresses optical sampling and desktop transparency; Reduce Motion suppresses interactive movement. Seven palettes and hue shift remain available.
- **State honesty:** virtual watch and VRChat status, sample-free connection and cancellation, current watch face, reconnect, alarm synchronization and transfers during a missing heart sample have distinct handling. Nothing in this target proves physical vibration, pairing, OS authorization, external OSC delivery or an installed update.

### Sources and limits

[Designing for macOS](https://developer.apple.com/design/human-interface-guidelines/designing-for-macos), [Sidebars](https://developer.apple.com/design/human-interface-guidelines/sidebars), [Toolbars](https://developer.apple.com/design/human-interface-guidelines/toolbars), [Split views](https://developer.apple.com/design/human-interface-guidelines/split-views), [Materials](https://developer.apple.com/design/human-interface-guidelines/materials), [Accessibility](https://developer.apple.com/design/human-interface-guidelines/accessibility), [Meet Liquid Glass](https://developer.apple.com/videos/play/wwdc2025/219/). macOS point sizes and platform conventions inform this Windows UI, not a claim of Apple compliance or an Apple framework.

Use `--audit` only with the verified study executable. The pulse/touch/rules pairs in dark (theme0) and light (theme1) share synthetic data and scale; their 1830×1050 BGRA files are premultiplied and precede Windows composition. The shader traces two interfaces on **app-owned** texture data as described below. The profile never exceeds the small selection/loupe radius. It uses directional shoulder lighting, no independent copy of the plotted curve, and continuous filtering around the sidebar text. UI glyphs are composited last. The Windows host uses blurred material and requests affine regions, not per-pixel access to the desktop. Acceptance of the four regions by the compositor is not an optical measurement; simulated background images do not validate actual host displacement.

---

# Full UI 03 · release boundary

**Dry-run build:** cargo build --profile study --features study --offline --locked.
Never run a normal binary as an audit of this build. Normal installation and real-device validation are separate changes.
The study binary accepts only a normal launch or --audit. Its tray, mutex, HWND class and caption are distinct. Its “Simulation” control switches the underlying fake watch state. Settings and edits stay in process memory, not in the owner profile. Closing to tray and Quit are different actions.

## RC3 feature parity map

The root is c23410e plus the reviewed Huawei ID guard 71d3124. These are the original page controllers, not a second simplified model of their widgets. The 39 variants in watch/api.rs are shared with watch.rs. study.rs routes commands to a synthetic watch. Production transports, audio routing and WinRT device APIs are not used in the study.

| RC3 route → direct sidebar | Preserved actions; real effects substituted in this build |
| --- | --- |
| Pulse → Pulse | Live / waiting / offline / cancelled / failures, BPM, recent history and average, range, HRV, SpO2 and battery. Select exact readings by pointer or Tab, ←/→, Enter, Esc. |
| Device → Connection | Connect vs pair, confirm only at the confirmation stage, help/cancel, Windows settings handoff (mock), stop/find, refresh, time, stats and disconnect. |
| Contacts → Touch alerts | 8 addresses/switches; input port; shared watch trigger, threshold, hold and cooldown; local simulation vs simulated D3 test. No physical notification. |
| Rules → OSC rules | Up to 8, 16 inputs, 4 conditions, thresholds, cooldown, Bool/Int/Float and supported mappings; Apply/Discard, Add/Delete, example, dry preview, repair. No UDP. |
| Output → VRChat output | Legacy packs, smoothing, OSCQuery, host/port, auto vs all, chatbox and template. No networking or discovery. |
| Alerts → Notifications | Alerts, weather, Windows notifications, media/Find PC, locale, units, vibrate/stop and connection actions. No OS settings changes. |
| Health → Health & alarms | Activity, HRV, sensors, goal, alarm creation/edit/deletion and in-memory save. |
| Media → Audio & apps | PC audio selection and confirmation, tracks, apps, file/transfer flows and Huawei ID: masked replacement, distinct Clear with confirmation, separate Forget. No real account data. |
| Studio → Screen Studio | Photo/video, presets, backgrounds and crop, clock, widgets, layers, Wear Engine. Picker results are fixtures; no real export or upload. |
| Faces → Watch faces | Gallery capacity, photo/video slots, sort, installed faces, activate, remove, preview package, replace. Fixture media only. |
| Common | Appearance, seven themes incl. Custom, independent hue/reset, opacity, Reduce Motion and Transparency. Options, transfer progress/cancel, Ctrl+Tab, tray, mock startup/folder, quit. |

All ten page transitions were exercised through press/release and Ctrl+Tab at 100%, 125%, 150%. State model and account safety tests ran separately. This does **not** certify every possible device operation, album file, or end-to-end network route.

## Visual system and validation

Windows interpretation, not an Apple framework or a claim about a proprietary Apple shader. One lifted navigation layer, a graphic reading marker over app content, stable opaque controls. References: [Meet Liquid Glass](https://developer.apple.com/videos/play/wwdc2025/219/), [Materials](https://developer.apple.com/design/human-interface-guidelines/materials), [Sidebars](https://developer.apple.com/design/human-interface-guidelines/sidebars), [Accessibility](https://developer.apple.com/design/human-interface-guidelines/accessibility).

The GPU consumes the app's own scene before drawing controls, computes signed distance and height, refracts once through a rounded interface and once through a planar exit with a gap, and samples each channel in linear RGB. Fresnel reflection is exact for each path in a single transit. Stylized indices 1.49 / 1.50 / 1.51. The ocular axes are DIP x right, y down, +z viewer. No multi-bounce tracing. Unit IOR is a null control. Glyphs and hit regions never go through the optical lookup.

Separately, Windows.UI.Composition uses a HostBackdropBrush and four clipped Transform2D(GaussianBlur(host)) regions, fixed shifts ±3.5 pixels along the straight parts of the perimeter. This is a piecewise affine approximation, not a texture lookup on desktop pixels. On refusal the bands disappear, and on device loss the same controls render opaque through GDI. No desktop capture. Activation of the four compositor branches is not proof of the visible signal behind an arbitrary window.

**--audit** uses a hidden, non-activating window; reads only the application's pre-DWM buffers into target/full-audit. The overview/flat and reader/reader-flat files differ only by UV gain. Debug BGRA: R=.5+Δx/16, G=.5+Δy/16, B=1-(1-F1)(1-F2). Headerless BGRA buffers are 1830×1050. Metrics include UI raster, upload, draw submission and Present, not monitor latency. Empty idle ticks are counted against a fixed offline snapshot. No camera, microphone, system audio, screen or other window captured.
