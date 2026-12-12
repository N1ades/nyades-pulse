# Nyades Pulse: parity before polish

## Pick the safe target

Resolve paths from the project root. Compare `Cargo.toml`, `Cargo.lock`, `src/main.rs`, `FULL-UI.md`, `src/ui.rs` (`PAGES`), `src/ui/shell.rs`, `src/study*.rs` and `src/app/audit.rs`. The code at the working revision wins over older design notes. Keep the single controller (`UiState`, `AppSnapshot`, `UiAction`) and its command guards. A screenshot textured onto glass cannot replace it.

In this checkout `study` substitutes the simulation runtime, watch API, audio and OS adapters. `rust-glass-study` enables `study` **and** the optional exact rust-glass dependency. Verify both substitutions and the selected presentation branch. The profile named `study` alone **does not** enable them. The earlier `--features study` build alone does not establish rust-glass use. Both normal and study binaries recognize `--audit`, with different meanings.

For an authorized local build, check the feature graph and isolate the output from the ordinary executable:

```text
cargo build --offline --locked --profile study --features rust-glass-study --bin nyades-pulse --target-dir target/pulse-glass-study
```

Only a verified, freshly built `target/pulse-glass-study/study/nyades-pulse.exe` is a candidate for the study's `--audit`. Confirm its feature flags, mock entry point, renderer marker and output directory first. Run from the isolated project root; the auditor may reuse `target/full-audit`, so coordinate writers and check freshness. Missing dependency, stale binary, absent mock guard or ambiguous target: stop the run, report that gap, continue source review. No unqualified run, live self-test, network fallback, owner profile, install, startup change or device access. Keep Simulation and fake destinations visible. Use in-memory sinks even for loopback. Do not copy real logs or account content into fixtures.

## Full route ledger

Follow `PAGES` order, not enum declaration order. Retain the ten destinations in three collapsible groups. A folded group must open on keyboard navigation to its child. Track **route → reachable control → mock state change → failure/cancel path → evidence**. Mark missing checks untested, not passed.

| Controller → visible title | Minimum exercised flow in fixtures |
| --- | --- |
| Pulse → Pulse | Offline/connect/cancel/failure, connected waiting, live and stale; BPM, recent readings, average, range, HRV, SpO2 and battery. Hover, arrow, pin, unpin. State units and sample window honestly. |
| Contacts → Touch alerts | All 8 switches and input paths, port, trigger, threshold, hold and shared cooldown. Separate local simulation from mock D3 notification; say what would be sent and why blocked. |
| Rules → OSC rules | Up to 8 rows, 16 inputs, 4 conditions, threshold, cooldown, Bool/Int/Float and valid mappings. Test preview, example, add, apply, discard, delete confirmation, repair and stop even with a bad draft. |
| Output → VRChat output | Independent legacy packs, destination, OSCQuery, auto/all, smoothing, normalization and chatbox template. Stopping rules is not stopping these packs. |
| Device → Connection | Reconnect vs pair, confirmation only at the right stage, help/cancel, mocked Windows handoff, find/stop, refresh, time, stats and disconnect. |
| Alerts → Notifications | Alerts, weather, Windows notifications, media/Find PC, locale, units, vibrate/stop and connection actions. |
| Health → Health & alarms | Activity/HRV, sensors, goal, create/edit/remove alarms and simulated save or sync failure. |
| Media → Audio & apps | PC audio selection and confirmation, tracks, apps, file transfers. Fake Huawei ID only: masked replace, confirm Clear, separate Forget. No secret in accessibility values, snapshots or logs. |
| Studio → Screen Studio | Photo/video fixtures, presets, backgrounds, crop, clock, widgets, layers and Wear Engine; cancel without export. |
| Faces → Watch faces | Capacity, photo/video slots, sort, installed list, activate, remove, preview package, replace and failed transfer. |
| Shared | Seven palettes including Custom, independent hue/reset, opacity, reduced movement/transparency, options, progress/cancel, Ctrl+Tab, mock startup/folder, hide to tray versus Quit. |

## Worked check: reading lens

Use the constants in `src/ui/shell.rs`, not the probe's hardcoded lens coordinates. At this revision the rail is 240 DIP; the plot starts at page x=3 and spans 888 DIP. With 61 generated readings, index 30 is at client x=687 DIP. At 150% this is x=1030.5 physical pixels. Convert once: `page_x = physical_x / scale - RAIL`. Clamp and round the normalized plot position times `n-1` only **inside** the real plot and for `n >= 2`. The decorative extension under the rail cannot select samples.

Assert the tooltip shows the actual stored pair, not the interpolated curve. Arrow right chooses #31 (zero-based), Enter pins the same sample while new data arrives, Esc releases it. With zero or one sample, no invented curve. Test after resizing, changing scale, losing focus, and disabling glass. If the readout moves but the data index differs, fix coordinate ownership before changing shading.
