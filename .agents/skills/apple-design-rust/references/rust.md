# Rust desktop integration

Version scope: rust-glass 0.4.0, Pulse's lockfile wgpu 30.0.2, winit 0.30.13, AccessKit 0.25.2 and accesskit_winit 0.34.3. Recheck if the lock changes. These are engineering constraints, not Apple prescriptions.

## Choose one host

| Path | Owns | Does not establish |
| --- | --- | --- |
| [`rust_glass::run`](https://github.com/MasterKPG/rust-glass/blob/92ca11a5902f4804cac4dda4d287b0f44c18914d/crates/rust-glass/src/app.rs) | winit event loop, window, GPU surface, AccessKit adapter, IME integration | Pulse controller wiring or native tray parity |
| [`Headless`](https://github.com/MasterKPG/rust-glass/blob/92ca11a5902f4804cac4dda4d287b0f44c18914d/crates/rust-glass/src/headless.rs) | Scripted events, clock and GPU texture at a specified pixel size and pixels per point | OS presentation, accessibility bridge, keyboard/IME routing or Windows backdrop |
| Existing Win32 + Headless | Win32 owns HWND, focus, input, accessibility and presentation. Reuse its controller. Scope Headless to drawing the app-owned scene. | Zero-copy, a native winit window, or platform accessibility merely because crates are linked |

Do not create two event loops for one window or pass one input through two controllers. `run_ui` can call `App::update` once plus **three** relayout passes with empty event slices. Derive a stable view from a snapshot. Consume each action once on an input transition, not on render or a held key. Drain commands outside repeated layout. A release must match its original enabled target and recipient; cancel capture on blur, drag-out, modal change or device replacement. Repeat-key navigation is different from repeated activation.

## Shared geometry and access

- Use semantic IDs (route, persistent entity ID, action), not list indices or translated text. Use one clipped rectangle and z-order for drawing, hit testing, focus and accessibility. Modal foreground owns input. Distinguish selected, hovered and keyboard focused. Leave focus visible on every material.
- Derive sizes from measured text, include descenders and reserve rows for errors. Collapse optional groups or scroll before truncating a value, action or unit. Preserve the active edit and scroll anchor on resize. Keep interactive regions away from native drag and caption areas.
- Map physical window coordinates into logical units once with the current scale and invert the same page origin as rendering. Do not divide already-logical rust-glass events again. Rebuild scale-sensitive layout, buffers, glyphs and caret geometry together. Check 100%, 125%, 150%, narrow work area, large text and a cross-monitor move.
- Use [`Context::interact` and accessibility nodes](https://github.com/MasterKPG/rust-glass/blob/92ca11a5902f4804cac4dda4d287b0f44c18914d/crates/rust-glass/src/context.rs) for custom controls, or equivalent host-owned targets. Attach [semantic roles](https://github.com/MasterKPG/rust-glass/blob/92ca11a5902f4804cac4dda4d287b0f44c18914d/crates/rust-glass/src/accessibility.rs), label, state, value/range and supported actions; decorative glass is not a second focus target. In a winit host feed window events to the adapter, handle initial tree, action requests and deactivation; update changed nodes and focus. In a raw HWND host verify the separate OS bridge. A synthetic tree check is not a Narrator test.
- Check Tab and Shift+Tab in reading order, visible focus, arrows, Enter/Space, Ctrl+Tab, paste, Escape unwinding one layer, and focus returning to the opener. Keep IME preedit separate from the model. In winit map `Ime::Preedit` with UTF-8 byte ranges, clear preedit on disable/commit and insert committed text exactly once. Place the candidate window at the focused caret. In Win32 convert UTF-16 boundaries carefully. Test Japanese composition, Russian labels and grapheme deletion. An Enter used to accept a candidate must not apply a rule.

## GPU and event budget

- Record the actual adapter and backend (`Headless::describe`), surface format, alpha convention, scale, quality and present mode. Compiled DX12 support is not proof of DX12 selection. Headless may choose a different adapter from the present host. Do not infer direct interop from two successful devices.
- For a [wgpu surface](https://docs.rs/wgpu/30.0.2/wgpu/struct.Surface.html), negotiate supported format/alpha, skip zero-size presentation and release acquired frames before reconfiguration. Handle outdated/lost surfaces, transient failures and device loss separately. Preserve edits and allow the same tasks on the solid fallback.
- Reuse the host, atlas and images. A changing image needs bounded retirement via `remove_image`. Avoid a new full-frame upload for pointer-only motion. Request redraw for changes/deadlines; sleep when idle. Compare partial and full redraws for stale edges.
- Headless `step` waits for the GPU; `pixels` also allocates a staging buffer, copies, maps and waits. Keep readback out of the hot path where feasible. If the bridge needs it, measure end-to-end including conversion, upload and native present. Report warmed p50/p95 and worst frame for static, moving and resize scenarios; count unchanged idle submits. At 60 Hz one interval is 16.67 ms; at 120 Hz 8.33 ms. These are budgets, not measured display latency.

Design references: [Sidebars](https://developer.apple.com/design/human-interface-guidelines/sidebars), [Toolbars](https://developer.apple.com/design/human-interface-guidelines/toolbars), [Focus](https://developer.apple.com/design/human-interface-guidelines/focus-and-selection), [Accessibility](https://developer.apple.com/design/human-interface-guidelines/accessibility).
