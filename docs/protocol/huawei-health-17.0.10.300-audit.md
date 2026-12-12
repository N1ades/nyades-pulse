# Huawei Health 17.0.10.300: Android package audit for WATCH D3

[Pulse protocol reference](huawei-watch-d3.md) · [Feature comparison](huawei-watch-d3.md#feature-comparison) · [Verification](#verification)

**Question.** Which parts of the Android package can help explain a WATCH D3 function that Pulse does not expose?

**Result.** The inventory accounts for **14,794 of 14,794** outer ZIP entries.
The code review links specific Android functions to command builders.
It does not establish a complete watch protocol.
In particular, no test established a D3-specific dispatch for any of the three product variants.
No watch accepted or rejected a test command in this audit. No device test ran.

The clearest additional Android evidence concerns a smart alarm, more activity targets,
low oxygen alerts and sleep settings.
Pulse already has event alarms, a step goal and selected sensor switches.
The additional Android functions need separate firmware evidence.
An Android class, a capability check and a positive device response are not interchangeable.

## Read the evidence by question

| Question | Report | Data |
| --- | --- | --- |
| Which exact APK and products? | [File, certificate, model names and resource positions](huawei-watch-d3.md#android-package) | [Product variants](#product-boundary) |
| What is outside the watch interface? | [Resource groups](#resource-and-module-roles) | [97 resource and container groups](evidence/pulse-d3-apk-resources.csv) |
| Which classes might process watch data? | [DEX inventory](evidence/pulse-d3-apk-dex.md) | [50 DEX rows](evidence/pulse-d3-apk-dex.csv) |
| Which identifiers have direct command evidence? | [Five-family static study](evidence/pulse-d3-apk-pairs.md) | [Literal pairs and unresolved site](evidence/pulse-d3-apk-pairs.csv) |
| What remains in other execution formats? | [ArkUI-X and native files](evidence/pulse-d3-apk-native.md) | [Native and Ark groups](evidence/pulse-d3-apk-native.csv) |
| Which user actions can change the watch? | [Application operations](evidence/pulse-d3-operations.md) | 39 worker commands, targets and completion checks |
| Which commands does Pulse use? | [Pulse service and reply classes](evidence/pulse-d3-pairs.md) | [210 distinct Pulse pairs](evidence/pulse-d3-pairs.csv) |
| What did the tests verify? | [Offline encoder and write tests](evidence/pulse-d3-encoder-checks.md) | [Frame vectors](huawei-watch-d3.md#offline-test-vectors) · [Photo and transfer vectors](huawei-watch-d3.md#photo-and-transfer-vectors) |

## Product boundary

| Field | Value |
| --- | --- |
| Application | `com.huawei.health`, version code `1700010300` |
| APK size | 289,300,035 bytes |
| APK SHA-256 | `27e6c6dbaa96e09e1314a1b40d00db4e87e73e8c8c8cbb54bcd495cf386c3119` |
| Pulse comparison revision | [c8fc4276](https://github.com/N1ades/nyades-pulse/tree/c8fc4276c28ef4d20350a5e0805da26d6fb6685e) |
| Static reader | Android Build Tools 36.0.0, dexlib2 3.0.9 and local ZIP, Android resource, PANDA and ELF metadata readers |
| Execution | No APK installation, native library load, live communication, account operation or physical write |

The catalog contains three exact WATCH D3 names: `RIV-B10`, `RIV-B11` and `RIV-B12`.
Their numeric product catalog keys are 865, 866 and 867, respectively.
These are model entries, not identifiers for a person's watch.
The catalog also assigns device type `06D` to a different product, `RIV-B10B`.
Do not identify a D3 from the type or a partial name.

A generic product map reader exists in `classes2.dex` (method IDs 18603 and 18607).
None of the three exact D3 names or their smart product IDs occurred as a standalone DEX string in the selected check.
A data-driven match remains possible. The D3 branch, firmware, region and installed modules are UNKNOWN.
The certificate check verifies internal consistency. It does not establish independent publisher trust.

## Inventory and denominators

The outer APK contains 14,794 distinct names and 689,293,824 uncompressed bytes.
The compressed member sizes sum to 287,160,234 bytes.
The remaining 2,139,801 file bytes are outside that sum.
Do not treat the difference as unclassified application code.
ZIP records, alignment and signing data need not be member payloads.

| Outer partition | Entries | Uncompressed bytes | Compressed bytes | Review level |
| --- | ---: | ---: | ---: | --- |
| DEX, root | 48 | 193,814,948 | 63,566,814 | Class counts and selected static references |
| Native ELF with `.so` suffix | 106 | 276,930,264 | 117,015,135 | ABI, headers, dependencies and component roles |
| Ark `.abc` | 23 | 20,356,376 | 7,968,379 | PANDA metadata and packaging |
| Other entries | 14,617 | 198,192,236 | 98,609,906 | Resources, assets, container files, manifest and two ELF files without `.so` |
| **Total** | **14,794** | **689,293,824** | **287,160,234** | All outer entries counted once |

In the resource CSV, `scope=excluded` accounts for the first three rows.
It means “in another inventory”, not “absent from the APK”.
The two ELF files without the suffix are already in `top/E.ELF`.
The [entry map](evidence/pulse-d3-apk-resources-map.csv) assigns one group to each of the 14,794 outer entries.
`ordinal_0` is the zero-based central directory position, not a byte offset.
Join `group` to `scope=top` or `scope=excluded` in the [resource table](evidence/pulse-d3-apk-resources.csv).
The [resource audit](evidence/pulse-d3-apk-resources-en.md) specifies how to check the membership digests.
The total of 174 `.so` entries does not include them.

### Nested containers

| Level | Scope | Count and size | Accounting rule |
| --- | --- | --- | --- |
| 1 | 23 ZIP containers | 320 entries and 53,709,058 bytes after expansion | 236 resource entries, 68 `.so` entries, 2 DEX entries and 14 directories. |
| 1 | 243 GZIP members in the outer inventory | 4,242,979 source bytes before GZIP expansion | The prefix study identifies 174 numeric raw resources, 4 PNGs, 9 JSON-like entries, 51 unresolved entries and 5 ZIPs. |
| 2 | Five ZIPs inside GZIP map assets | 163 entries and 396,505 bytes after expansion | Image names and PNG content are different tests. Do not infer a transport from a suffix. |

A nested entry is a child, not a new outer entry.
These records explain the difference between **48** root and **50** total DEX files.
They also explain the difference between **106** outer and **174** total `.so` files.
Adding the compressed sizes from different levels would count parent bytes twice.
No claim of arbitrary-depth container detection follows from this scan.

## Resource and module roles

The labels describe the primary purpose of a member or group.
A direct resource can be a watch settings screen. It is not necessarily a device command.
A non-watch module can display information originally received from a watch.
An unknown or opaque module is not a negative result.

| Resource class | Outer entries | Uncompressed bytes | Examples and limit |
| --- | ---: | ---: | --- |
| Direct candidate | 220 | 2,424,246 | Product mapping, companion setup, watch controls, notifications and test resources. This category includes multiple products. |
| Shared prerequisite | 2,838 | 87,159,076 | Device services, network, health models, common UI and permissions. Independent of a particular connection. |
| Not directly watch-facing | 2,051 | 74,153,139 | Maps, coaching, legal notices, marketing, social and commerce UI, and other hardware families. |
| Unknown | 9,195 | 31,298,116 | Includes 7,439 numeric drawable and mipmap assets. Their format does not identify their use. |
| Opaque | 313 | 3,157,659 | Includes the two ELF members without a suffix. No direct interpretation of their contents. |

The Android resource table identifies 12,705 entries under the sampled resource path.
Of these, 4,200 have a symbolic name and 8,505 use a numeric name.
The layout study found application class markers in 2,903 of 3,302 layouts.
The [resource group table](evidence/pulse-d3-apk-resources.csv) gives a criterion, confidence level and membership digest for each group.
The [Android resource definitions](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/libs/androidfw/include/androidfw/ResourceTypes.h) specify the container structures.

The manifest declares watch companion, Bluetooth scan and Bluetooth connect permissions.
It names a companion daemon, a watch host service and a heart rate test service.
Declarations do not prove that the system granted access or ran a service.
The resource table maps `activity_device_continue_measure_heart_rate` to `res/raw/rez.xml`.
Six test XML files have eight command elements each.
Their file names and test labels do not establish production measurement or write behavior.

The module metadata lists 20 modules. Only `PluginHealthModel` and `PluginHiAiEngine` have `builtIn=true`.
The known non-built-in entries include `PluginWatchFace`, `PluginWearAbility` and `PluginDeviceDetectDiagnosis`.
The route map lists 109 entries. A route is not a local implementation.
The other 18 module declarations cannot be counted as 18 analyzed plugin archives.
A module can depend on remote configuration or additional files.

### Native and Ark limits

The [native inventory](evidence/pulse-d3-apk-native.md) partitions 197 entries:
134 shared, 58 non-watch, one opaque and four unknown.
This count includes both ABI copies where present.
It covers 22 Ark system components and one application module, plus 174 `.so` entries.
The opaque application module alone contains 19,870,364 uncompressed bytes.
The review did not translate those bytes into a function graph.
No D3-specific command is proven by native metadata alone.

A file name can give the wrong impression.
The radio component in the UI library refers to an option selector.
Several files with `-wear.so` in the name have evidence of a graphics role.
Neither is proof of a watch radio stack.

## Executable evidence

The [DEX study](evidence/pulse-d3-apk-dex.md) counts definitions, not distinct functions.
A duplicated library counts once per definition. The 878,404 method-ID slots include references.
They are not a count of method bodies.

| DEX primary role | Class definitions | Interpretation |
| --- | ---: | --- |
| Direct candidates | 564 | Wearable, Bluetooth, bridging and selected device managers |
| Companion UI | 2,781 | Device screens, face creation and management |
| Shared | 54,727 | Platform, health, application services and adapters |
| No direct watch role inferred | 4,988 | Primarily advertising, marketing, social, retail and payment integration |
| Opaque | 26,119 | No package path. Some selected methods still have direct evidence. |
| Unknown | 6,407 | A package path exists, but its role is not reliable. |
| Excluded | 2,373 | Sensitive or out-of-scope name groups. No absence of watch activity is implied. |
| **Total** | **97,959** | **50 DEX entries, 197,881,604 uncompressed bytes** |

The 34,899 opaque, unknown or excluded definitions remain visible in the denominator.
The other 63,060 are not 63,060 verified handlers.
A package-level classification can miss an indirect call.

### From a switch label to a command

1. **Resource.** The APK has all 20 selected UI symbols at the [listed offsets](huawei-watch-d3.md#user-interface-resource-index).
2. **Identifier.** Eleven of the 20 names also occur in DEX identifier pools.
3. **Reference.** Six names have 22 field references in 18 methods. Five have names but no field reference in this check. Nine remain resource-only.
4. **Command construction.** The independent, five-family query selected 5,069 method declarations. It found 4,971 inspectable bodies in 14 of 50 DEX entries.
5. **Command identity.** The query found 28 direct ID setters in 14 methods. Thirteen sites give two literal identifiers. One site gives only the service.
6. **Dispatch.** A method that sends a command still needs a route for the specific product and firmware. No such route was verified for the three D3 catalog entries.
7. **Effect.** A selected handler does not prove receipt, persistence, measurement or a physical effect. No device test ran.

These are different tests. The command search did not start only from the six resource references.
Do not divide the number of literal pairs by 20, by the class count or by the Pulse query count.
There is no established denominator for every possible Android or firmware command.

### Join with Pulse

A pair is the two hexadecimal values `SID/CID`.
The Android method numbers in this table are decimal.
For example, `11#14903` identifies method ID 14903 in `classes11.dex`.
The [Android candidate list](evidence/pulse-d3-apk-pairs.csv) gives the call offsets and evidence.
The [Pulse index](evidence/pulse-d3-pairs.csv) gives the sources and response checks.
A numeric match does not establish a shared schema, direction or model.

| Pair | Android evidence | In Pulse query | Pulse code and practical difference |
| --- | --- | --- | --- |
| `07/01` | `11#15787,16083`: goal construction. Step, calorie and duration references. | Yes | Step goal only. No verified D3 calorie or duration write here. |
| `07/21` | `11#15766`: HR zone configuration candidate. | Yes | No mapped path. Do not equate this with high or low resting HR alerts. |
| `08/01` | `11#14838,14915`: event alarm construction. The linked fields include a holiday option. | Yes | Alarm list write. No explicit holiday field in the Pulse writer. |
| `08/02` | `11#14903`: smart alarm fields include lead time. A second site has no confirmed subtype. | Yes | No mapped smart alarm operation. The event alarm writer is not a substitute. |
| `08/03` | `11#14929`: alarm module. Android direction UNKNOWN. | Yes | Pulse reads the alarm list. This does not resolve the Android direction. |
| `08/04` | `11#14914`: alarm module. Direction and subtype UNKNOWN. | No | No mapped path. No inference from the preceding ID. |
| `08/08` | `11#14901`: alarm module. Direction and subtype UNKNOWN. | No | No mapped path. Not an established D3 feature. |
| `17/0F` | `2#21473`: AW70 reporting path. | No | Another model. Exclude from the D3 feature count. |
| `17/12` | `2#21441`: report control candidate. The code calls the device transport. | Yes | No mapped path. Do not replace the Pulse live request with this candidate. |
| `19/03` | `2#21475`: outbound response candidate. | No | Pulse receives a BPM report. The differing directions need independent evidence. |
| `19/??` | `2#21417`: service literal only. | Not a pair | Unknown command. In particular, the Pulse request `19/01` does not resolve this value. |

Ten distinct complete pairs occur in the selected Android sites.
Of these, three occur in both Pulse sets, three in the query only, one in mapped code only and three in neither.
The AW70 row is in this arithmetic because the match is numeric, not model-specific.
The partial row is outside the arithmetic.
The Android study found no literal pair for the selected oxygen and sleep bodies.
This is a limit of the method, not proof of missing functionality.

### Additional functions without a confirmed D3 packet

The following IDs belong to `classes38.dex` unless a different DEX is given.
They identify capability checks, not returned capability values.

| Function | Android evidence | Pulse at the comparison revision | Evidence still needed |
| --- | --- | --- | --- |
| Event and smart alarms | 406 and 410 | Event list only | Distinct smart alarm support, field definitions, readback and repeat semantics |
| Daily HR and reporting | 426 and 486, separate checks | Daily preference and independent live request | Current daily setting, supported modes, live stream source and age |
| Elevated and low HR alerts | 470 and 496 | Two independent limits in one batch | Result of each write and actual stored thresholds |
| Cyclic oxygen and low oxygen alerts | 500 and 502 | Automatic oxygen switch and a recent value | Low-alert capability, units and alert policy |
| Core sleep and report state | 484 and 488 | TruSleep preference | Current setting and separate report state |
| Read sleep switch and newer file format | 490 and 527 | No mapped switch read or detailed sleep record decoder | Versioned record definitions and read-only test data |
| Breathing during sleep | 605 | No mapped analysis | Product and region support, source and units |
| Blood pressure reminders | `classes20.dex` method 5889 builds an Android notification. | A display widget, not a pressure record reader | Distinguish phone reminders from a watch schedule or an independent data export. |

## What remains unresolved

| Blind spot | Why it matters | What can reduce the uncertainty |
| --- | --- | --- |
| Indirect calls and variable IDs | A literal-only query misses registry, helper and runtime-selected command values. | Trace an identified, ordinary function through a documented API or an offline fixture. |
| Native and Ark application code | ABI and dependency metadata are not a complete call graph. | Check published interface definitions or an authorized test build with artificial data. |
| Dynamic modules | Some declarations do not include local plugin code. | Identify the exact, separately supplied module revision. Repeat the inventory for that revision. |
| Model, firmware and region | A D3 catalog name does not prove a feature gate. | Record a firmware-specific, sanitized support result from an approved compatibility test. |
| Write semantics | A setter changes a local command object. A reply is not necessarily readback. | Test separate apply, failure and verification states. Do not use a personal watch as a test fixture. |
| Unrelated or uncertain resources | The same display or data model can serve multiple features. | Keep unknown and opaque counts. Reclassify only if a source link establishes use. |

## Verification

Run the following checks from `docs/protocol` with Python 3.
They use only the CSV files. They do not need the APK, a phone or Bluetooth.
They verify arithmetic and set membership, not firmware behavior.

```python
import csv
from pathlib import Path

def read(part):
    file = Path("evidence") / ("pulse-d3-" + part + ".csv")
    with file.open(encoding="utf-8", newline="") as stream:
        return list(csv.DictReader(stream))

def count(rows, key):
    return sum(int(row[key]) for row in rows)

resources = read("apk-resources")
assert len({(r["scope"], r["group"]) for r in resources}) == len(resources) == 97
for scope, entries, size in (("top", 14617, 198192236), ("excluded", 177, 491101588),
                             ("zip1", 320, 53709058), ("zip2", 163, 396505)):
    subset = [r for r in resources if r["scope"] == scope]
    assert (count(subset, "count"), count(subset, "bytes")) == (entries, size)

from collections import Counter
entries = read("apk-resources-map")
assert [int(r["ordinal_0"]) for r in entries] == list(range(14794))
outer = {r["group"]: int(r["count"]) for r in resources if r["depth"] == "0"}
assert Counter(r["group"] for r in entries) == outer

dex = read("apk-dex")
assert len({r["dex_entry"] for r in dex}) == len(dex) == 50
assert count(dex, "class_defs") == 97959 and count(dex, "dex_bytes") == 197881604
groups = "direct companion_ui shared non_watch opaque unknown excluded".split()
assert all(sum(int(r[g]) for g in groups) == int(r["class_defs"]) for r in dex)
native = read("apk-native")
assert count(native, "count") == 197 and count(native, "raw_bytes") == 314947032
pulse = read("pairs")
assert len({r["pair_hex"] for r in pulse}) == len(pulse) == 210
query = {r["pair_hex"] for r in pulse if r["candidate"] == "yes"}
mapped = {r["pair_hex"] for r in pulse if r["mapped"] == "yes"}
assert (len(query), len(mapped), len(query & mapped)) == (173, 71, 34)
assert len(query | mapped) == 210
pairs = read("apk-pairs")
android = {r["service_hex"][2:] + "/" + r["command_hex"][2:]
           for r in pairs if r["complete"] == "yes"}
assert len(android) == 10 and count(pairs, "site_count") == 14
assert android & query & mapped == {"07/01", "08/01", "08/03"}
assert (android & query) - mapped == {"07/21", "08/02", "17/12"}
assert (android & mapped) - query == {"19/03"}
assert android - (query | mapped) == {"08/04", "08/08", "17/0F"}
print("PASS: inventories, command counts and numeric intersections")
```

[Return to the protocol reference](huawei-watch-d3.md)
