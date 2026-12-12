# Static command pairs: five user-facing families

Huawei Health 17.0.10.300, APK SHA-256 `27e6c6dbaa96e09e1314a1b40d00db4e87e73e8c8c8cbb54bcd495cf386c3119`. [Candidate list](pulse-d3-apk-pairs.csv). This is not a D3 command dictionary. No code from the APK ran, no packet was transmitted, and no response was observed.

## Scope and counts

The installed Android Studio dexlib2 3.0.9 reader enumerated class metadata for 50 identified DEX entries (97,959 class definitions). A restricted query examined pulse, alarms, goals, SpO2 and sleep. It used topic-matched Huawei device, wearable, data-model and companion UI names, plus previously linked alarm, goal, sleep, oxygen and HR methods. It excluded unrelated and security-sensitive branches. The search did not attempt to deobfuscate or execute the application.

- 14 of 50 entries had matching declarations. 5,069 declarations qualified; 4,971 had a body the reader could inspect. No selected declarations in the other 36 is a scope result, not evidence that they cannot affect a watch.
- Bodies by query label: pulse 1,351; alarms 564; goals 173; SpO2 585; sleep 2,298. Labels prioritize the matched class family and are not counts of independent commands.
- 28 direct ID-setter calls in 14 methods: 13 same-receiver sites with both literal IDs, **10 distinct complete pairs**, and 1 incomplete site. Four sites are in classes2.dex and ten in classes11.dex. A method is one site here only because each matching method had one such pair of calls.
- 0 direct ID-getter hits in the restricted bodies. This says nothing about other decoders, dynamic dispatch, embedded SDKs, or whether the app can query a device.
- No direct literal pair in the selected SpO2 or sleep bodies. The checks for those features remain separate evidence.

DEX number : declarations / bodies: 1:115/107, 2:354/352, 3:566/566, 4:79/79, 6:17/17, 7:8/1, 10:138/131, 11:246/246, 16:6/6, 17:500/499, 19:1396/1374, 38:15/15, 39:45/45, 45:1584/1533. DEX 1 denotes classes.dex. These are counts from this filter, not an exhaustive source review.

## How to read the evidence

`11#14903@76/80` means classes11.dex, local method ID 14903, service and command setter call offsets +76 and +80 in 16-bit code units from that method's instruction start. These numbers are decimal. Service/command values in the first two CSV columns are hexadecimal. There are no transmitted byte offsets in this table.

The reader accepted only direct calls on the app's DeviceCommand type to the service/command ID setters taking one integer, including both ID and Id spellings; matching zero-argument integer getters were tracked separately. Each pair uses the same receiver register version in one straight-line region. A literal must be 0..255, set by an integer constant instruction with no recognized intervening write. Tracking stops at branch boundaries, targets and exception-handler entries. Switch methods cannot establish a literal pair here. Payload field links cited with arrows were checked by exact method-reference identity, including overload signatures.

**ID setters write a local command object.** They do not prove a device-side write or an ACK. A getter on that object would not on its own prove a device read. Settings-write candidates assemble outgoing goal, HR zone or alarm data; the report-control and HR response paths call device transport. No end-to-end read, applied setting, firmware-specific result or D3 route was demonstrated. A standalone AW70 path is explicitly labeled as another model.

The unresolved HR call retains only service 0x19. Its command must not be inferred from nearby values. Alarm IDs 0x03, 0x04 and 0x08 under service 0x08 retain unknown direction and purpose beyond their module. The narrower 0x08:0x02 interpretation is established at one of two sites, not separately at both.

## Independent feature gates

The Ark-facing device bridge in classes38.dex checks event/smart alarms (#406/#410), continuous HR, elevated alerts, enable support and low alerts (#426/#470/#486/#496), cyclic SpO2 and low alerts (#500/#502), and core sleep, reporting state, switch query and new file format (#484/#488/#490/#527). A separate utility checks breathing during sleep (#605). These are predicates, not positive capability values from D3. The app can expose a setting while a given watch, region or firmware does not support it.

Code using numeric constructors, helpers, aliases, indirect calls, other modules, runtime settings or a different API can be missed. The results are scoped to this APK and this restricted set of method references, not all Huawei Health functions.

[Protocol reference](../huawei-watch-d3.md) | [Android package audit](../huawei-health-17.0.10.300-audit.md)
