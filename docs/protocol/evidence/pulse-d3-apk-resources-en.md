# HUAWEI Health 17.0.10.300: WATCH D3 resource inventory

Date: 2026-12-12. Package: `com.huawei.health`. Version code: 1700010300.

| Input or report | Bytes | SHA-256 |
| --- | ---: | --- |
| Original APK | 289300035 | `27e6c6dbaa96e09e1314a1b40d00db4e87e73e8c8c8cbb54bcd495cf386c3119` |
| pulse-d3-apk-resources.csv | 21491 | `12012c5528ef0bf31d10b5f3e8e1287dc487b6e57dbf70994972c5270587fd7d` |
| pulse-d3-apk-resources-map.csv | 137098 | `e90a9a2a3cfdcc3ca60512f0f34ad3a63e602d62d1d2194900523069d4ede8f4` |

Both CSV files use UTF-8 without a byte order mark. Each line ends with LF.
The [inventory](pulse-d3-apk-resources.csv) has 97 data rows. The [entry map](pulse-d3-apk-resources-map.csv) has 14794 data rows.

## What the files show

- The device catalog, `assets/product_map.json`, has three HUAWEI WATCH D3 entries. All three have deviceType 06D.
  RIV-B10 has deviceId 865. RIV-B11 has deviceId 866. RIV-B12 has deviceId 867.
  These numbers identify catalog models. They do not identify a user's watch.
- AndroidManifest.xml declares REQUEST_COMPANION_PROFILE_WATCH, BLUETOOTH_SCAN and BLUETOOTH_CONNECT.
  It lists android.software.companion_device_setup and android.hardware.bluetooth_le.
  It also lists CompanionDeviceDaemonService, SmartWatchHostPhysicalService and AutoTestHeartRateService.
  The manifest has 1005 activity, 107 service, 54 receiver, 43 provider and 232 uses-permission elements.
  A declaration does not show that the system granted a permission or started a service.
- The resource table maps `activity_device_continue_measure_heart_rate` to `res/raw/rez.xml`.
  Each of the six `AutoScript_*_commands.xml` files has eight command elements. One name contains `heart_rate`.
  These resources show controls and test scenarios. They do not prove which protocol the watch uses.
  They do not show the update rate or prove that the watch sends each heart beat.
- The bundle catalog lists 20 modules. It marks only PluginHiAiEngine and PluginHealthModel as builtIn=true.
  Both ZIP files match the sizes and SHA-256 values in the catalog.
  PluginWatchFace, PluginWearAbility and PluginDeviceDetectDiagnosis have builtIn=false.
  Do not count these names as local copies of the complete modules.
  The routeMap in router_plugins/route_config.json has 109 entries.

## Count the root entries once

The APK has 14794 different ZIP entry names. The entries contain 689293824 bytes before compression.
Their compressed data uses 287160234 bytes. These counts do not include the ZIP headers or signing block.

| Classification in scope top | Entries | Bytes before compression | Meaning |
| --- | ---: | ---: | --- |
| direct | 220 | 2424246 | Watch, band, catalog or companion resources. Some also apply to other devices. |
| shared | 2838 | 87159076 | Common application, connection, display or data functions. Not all are necessary for D3. |
| non-watch | 2051 | 74153139 | Phone functions, other accessories, advertisements, accounts, social features, maps and language data. Some can use watch data. |
| unknown | 9195 | 31298116 | The feature is not clear. This includes 7439 drawable or mipmap entries with numeric keys. |
| opaque | 313 | 3157659 | Protected, binary or unidentified formats. Size alone does not identify their use. |
| Total | 14617 | 198192236 | The compressed size is 98609906 bytes. |

The top scope has 13703 entries outside ArkUI-X (116248449 bytes) and 914 ArkUI-X resources (81943787 bytes).
The 914 resources include 15 direct, 311 shared, 43 non-watch, 510 unknown and 35 opaque entries.

Two assets have an ELF header but no .so extension: libwbsafeedit and libwbsafeedit_64.
The opaque category includes these two entries in group E.ELF. This review did not examine their code.
In this edition the [native report](pulse-d3-apk-native.md) excludes these two entries. Use 14617 here.

At depth 0, the excluded scope contains 48 DEX, 106 .so and 23 .abc entries.
The total is 177 entries and 491101588 bytes. This resource inventory counts those entries. See the [DEX](pulse-d3-apk-dex.md) and [native](pulse-d3-apk-native.md) reports for the separate code review.

## Keep the nested archive counts separate

Do not add nested entries to the root total. A root entry already contains all its children.

- Depth 1 (zip1): 23 ZIP containers use 40994018 bytes before outer ZIP compression.
  Inside them are 320 entries and 53709058 bytes.
  There are 236 resource files (31982010 bytes), 68 .so and 2 .dex files (21727048 bytes), and 14 directory markers.
  Read the criterion column up to !/ for the container path. The part after !/ is a group label.
- Fifteen ZIP names use product identifiers. The product and language files identify one Honor Watch S package, not a WATCH D3 package.
  The other packages cover nine scales or body composition devices, two pressure monitors, two glucose meters and one headset.
- Two ZIP files contain ArkUI-X libraries. Two contain the built-in modules.
  The remaining four are ae/res.zip, amap_resource1_0_0.png, map_custom/icons-for-custom_5_14.data and language_plugins/base-all.lpk.
  The last three have ZIP signatures despite their extensions. The ae/res.zip file has two database-related names.
  This review did not open a database.
- The APK contains 243 GZIP entries (4242979 bytes).
  Short decoded prefixes indicate 174 possible audio streams, 4 PNG images, 9 possible JSON streams, 51 unidentified formats and 5 ZIP files.
  Prefix checks do not prove the validity or number of streams in each GZIP file.
- Depth 2 (zip2): 5 GZIP files in map_assets contain ZIP files.
  These ZIP files contain 163 entries (396505 bytes) with .png extensions. Not all have PNG signatures.
  No other checked child header had a ZIP or GZIP signature. Unrecognized or protected formats can hide other layers.

## Method and limits

The review did not start the app, extract vendor files to disk, or download plug-ins.
It used the APK hash, ZIP directory records, selected resource metadata and short file headers.
It skipped header checks for 26 root names and 6 nested names that could refer to sensitive data.
It kept their directory metadata in the count. The resource inventory did not read keys or certificates. The separate signature check used the public signer certificate.

The resource reader used the [Android resource structures](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/libs/androidfw/include/androidfw/ResourceTypes.h).
Each of the 12705 res/raw paths maps to one type and key.
There are 4200 non-numeric keys (3941 different names) and 8505 numeric keys.
The types are drawable 6964, layout 3302, mipmap 1371, raw 425, color 372, anim 128, animator 90, xml 32, interpolator 16, menu 4 and font 1.
Of the 3302 layouts, 2903 have qualified tag or class names.

The reader assigns each entry to one group at its depth.
For Android resources, it first separates numeric keys.
It then checks the specific heart rate control, other accessories, watches, companion controls, app features and common components.
It leaves the rest unassigned. Counts and byte totals are exact for this APK.
Feature labels are estimates. Confidence refers to the role of a file, not to behavior on a watch.
Do not use these labels to decide which files to delete.

## Verify the groups

The map uses the original ZIP central directory order. The first entry has ordinal 0.
It contains no member names. Use only the APK with the specified SHA-256.
For each group, sort member names in ascending order.
For each member, concatenate the name, a tab, the decimal size, a tab, its CRC32 in eight lower-case hex digits, and LF.
Hash the UTF-8 result with SHA-256. Compare it with membership_sha256.

Use Python 3.11 or later. Run the following check in the directory with the two CSV files. Supply the APK path as the first argument.
It checks all 55 root groups and the separate totals for the two nested levels.
It does not print file names or extract any archive entries.

```python
import csv
import hashlib
import pathlib
import sys
import zipfile
from collections import defaultdict

def read_csv(name):
    with open(name, encoding="utf-8", newline="") as stream:
        return list(csv.DictReader(stream))

apk = pathlib.Path(sys.argv[1])
with apk.open("rb") as stream:
    assert hashlib.file_digest(stream, "sha256").hexdigest() == (
        "27e6c6dbaa96e09e1314a1b40d00db4e87e73e8c8c8cbb54bcd495cf386c3119"
    )
with zipfile.ZipFile(apk) as archive:
    entries = archive.infolist()

rows = read_csv("pulse-d3-apk-resources.csv")
mapping = read_csv("pulse-d3-apk-resources-map.csv")
assert len(rows) == 97 and len(mapping) == len(entries) == 14794
groups = defaultdict(list)
for ordinal, row in enumerate(mapping):
    assert int(row["ordinal_0"]) == ordinal
    groups[row["group"]].append(entries[ordinal])

root = {r["group"]: r for r in rows if r["depth"] == "0"}
assert len(root) == 55 and set(root) == set(groups)
for group, members in groups.items():
    record = root[group]
    assert len(members) == int(record["count"])
    assert sum(i.file_size for i in members) == int(record["bytes"])
    assert sum(i.compress_size for i in members) == int(record["compressed_bytes"])
    lines = "".join(
        f"{i.filename}\t{i.file_size}\t{i.CRC:08x}\n"
        for i in sorted(members, key=lambda x: x.filename)
    )
    assert hashlib.sha256(lines.encode()).hexdigest() == record["membership_sha256"]

for scope, expected in {
    "top": (14617, 198192236, 98609906),
    "excluded": (177, 491101588, 188550328),
    "zip1": (320, 53709058, 40913602),
    "zip2": (163, 396505, 375612),
}.items():
    assert tuple(sum(int(r[k]) for r in rows if r["scope"] == scope)
                 for k in ("count", "bytes", "compressed_bytes")) == expected
print("PASS: 55 root groups and four scope totals")
```

[Protocol reference](../huawei-watch-d3.md) | [Android package audit](../huawei-health-17.0.10.300-audit.md)
