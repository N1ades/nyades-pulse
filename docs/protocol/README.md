# WATCH D3 interface guide

**Nyades Pulse for Windows** · **Huawei Health 17.0.10.300** · **2026-12-12**

Start with [the client and wire reference](huawei-watch-d3.md) for a Pulse question.
Use [the Android package audit](huawei-health-17.0.10.300-audit.md) for a compatibility question.
This is a description of the reviewed implementations. It is not a vendor specification.

## Find a behavior

| Question | Read first | Check next |
| --- | --- | --- |
| Why does a live rate appear with **Continuous HR** off? | [Daily setting and live report](huawei-watch-d3.md#heart-rate) | [Source, age and OSC](huawei-watch-d3.md#data-age-and-output) |
| What happens when I apply a setting? | [Six writes and partial results](huawei-watch-d3.md#sensor-settings-and-history) | [Success and failure cases](evidence/pulse-d3-encoder-checks.md#sensor-settings-success-and-partial-failure) |
| Does a VRChat touch control the motor? | [Contact alert path](huawei-watch-d3.md#contact-alert-route) | [Notification and call state](huawei-watch-d3.md#notification-state-and-call-test) |
| Can a transfer change an existing item? | [Gallery operations](huawei-watch-d3.md#edit-semantics-and-partial-changes) | [Transfer completion and recovery](huawei-watch-d3.md#failure-and-recovery) |
| What does Pulse not implement? | [Feature comparison](huawei-watch-d3.md#feature-comparison) | [Android comparison](huawei-health-17.0.10.300-audit.md#join-with-pulse) |
| Does a command work on my firmware? | [Capability discovery](huawei-watch-d3.md#capability-discovery) | [Evidence requirements](huawei-watch-d3.md#limits-and-acceptance-tests) |

## Trace a function in either direction

- **From a control:** [39 application operations](evidence/pulse-d3-operations.md) → [Pulse pair index](evidence/pulse-d3-pairs.md) → [field layouts](huawei-watch-d3.md#transport).
- **From an incoming frame:** [framing and CRC](huawei-watch-d3.md#frame-format) → [decoder selection](huawei-watch-d3.md#decoder-selection-and-supported-functions) → [CSV source lines](evidence/pulse-d3-pairs.csv).
- **From an Android label:** [byte offsets](huawei-watch-d3.md#user-interface-resource-index) → [DEX references](evidence/pulse-d3-apk-dex.md) → [command candidates](evidence/pulse-d3-apk-pairs.md).
- **From an archive entry:** [ordinal map](evidence/pulse-d3-apk-resources-map.csv) → [group criteria](evidence/pulse-d3-apk-resources.csv) → [resources](evidence/pulse-d3-apk-resources-en.md) or [native components](evidence/pulse-d3-apk-native.md).

Example: **Continuous HR** changes a local flag.
**Apply Sensor Settings** sends `07/17` first.
The live stream uses `19/01`. A rate report can arrive on `19/03`.
A match for `19/03` in the Android package does not prove the same direction or a D3 route.

## Interpret the counts

| Unit | Result | What the number does not mean |
| --- | --- | --- |
| Archive entries | 14,794 outer entries, each in one group | Not 14,794 functions |
| Android code | 97,959 class definitions in 50 DEX files | Not a complete analysis of all method bodies |
| Selected Android sites | 14 sites in five feature families. Ten distinct complete ID pairs and one unresolved command. | Not ten proven D3 commands |
| Pulse service and command pairs | 173 query candidates, 71 mapped pairs, 34 in both sets. The union contains 210 pairs. | Not 210 supported operations |
| Physical watch | No live device tests in this review | No conclusion about a particular firmware revision |

## Repeat the checks

1. Run the [CSV comparison](huawei-health-17.0.10.300-audit.md#verification) from this directory.
2. If the exact APK is available locally, check [the 55 outer groups](evidence/pulse-d3-apk-resources-en.md#verify-the-groups) without installing it.
3. Compare a decoder with the [synthetic frame vectors](huawei-watch-d3.md#offline-test-vectors).
4. Compare a mock writer with the [encoder cases](evidence/pulse-d3-encoder-checks.md) and [file cases](huawei-watch-d3.md#photo-and-transfer-vectors).

Use the pinned source revision for line numbers. Import hexadecimal pairs as text to prevent date conversion.
The evidence contains no personal readings, device captures or APK files.
