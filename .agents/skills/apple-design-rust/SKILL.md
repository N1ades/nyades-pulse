---
name: apple-design-rust
description: Use when designing, reviewing or porting Apple-inspired native Rust desktop UI, especially Nyades Pulse, rust-glass 0.4.0, wgpu, Win32 or winit, or when Liquid Glass looks flat, hides features or breaks input and accessibility. Not for web mockups or watch firmware.
---

# Apple design for native Rust

Preserve the user's tasks, not just the pixels. Translate the reason behind an Apple convention to the actual desktop host. This is a Windows adaptation, not Apple software, an Apple shader specification or a compliance certificate.

## Start with the actual job

Identify the build, selected renderer, event owner and evidence: source, still, synthetic frame, scripted interaction or native host. Read the manifest and lockfile. A Cargo profile is not a feature. For Pulse, **read [the study boundary and feature map](references/pulse.md) first**, even for a demo. Keep testing in the isolated study with fake transports and generated content. No production launch, desktop capture, credentials, hardware, sockets or user settings.

| Decision | Read |
| --- | --- |
| Routes, what must survive, safe tests | [Pulse study](references/pulse.md) |
| Host, draw order, keyboard, IME, accessibility, frame cost | [Rust integration](references/rust.md) |
| Surface roles, optics, motion, A/B proof | [Material lab](references/material.md) |

## Review or build

1. Trace one real task through entry, primary action, visible outcome, failure, cancel and retry. Map old actions to new destinations **before** consolidating UI. Navigation is not feature parity.
2. Check five lenses in order: access and operability; native conventions; hierarchy and visual character; interaction and recovery; wording and state honesty. Review keyboard and pointer against the same model.
3. For a redesign, compare two arrangements at normal and constrained widths. Choose the one that puts the next action next to its result. Specify text hierarchy, logical spacing, surface/ink/accent/status roles and one distinctive, useful interaction. In Pulse that can be a lens on an actual reading, not a second ornamental graph. Keep Windows caption buttons and shortcuts.
4. Verify the smallest changed route in both appearances and reduced modes, then run the affected parity checks. A review request alone does not authorize implementation. A design build does not authorize installation or publication.

## Output

Lead with the user's outcome. For each consequential finding give **severity · route/state · evidence · impact · Rust change · retest**. Critical = inaccessible, unsafe or lost task; high = misleading state or major friction; medium = local interaction or readability; low = polish. Preserve what works. Distinguish observed, computed, proposed and unverified. Separate the [HIG layout principle](https://developer.apple.com/design/human-interface-guidelines/layout) from engineering targets. Cite primary pages actually checked, paraphrase Apple, and answer in the user's language.

[Origin, pinned versions and rights](NOTICE.md) · [MIT license](LICENSE).
