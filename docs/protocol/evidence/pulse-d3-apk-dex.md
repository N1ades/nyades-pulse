# Huawei Health 17.0.10.300: DEX coverage and compatibility evidence

Applies only to APK SHA-256 `27e6c6dbaa96e09e1314a1b40d00db4e87e73e8c8c8cbb54bcd495cf386c3119`. This is a static inventory, **not** a percentage of the protocol understood. [Per-DEX counts](pulse-d3-apk-dex.csv) use one row per entry. No APK installation, execution, pairing, health records or device traffic were involved.

## Denominator

| Scope | DEX entries | Unpacked bytes | Class definitions |
|---|---:|---:|---:|
| Root classes.dex through classes48.dex | 48 | 193,814,948 | 92,893 |
| Nested PluginHiAiEngine | 1 | 3,645,844 | 4,723 |
| Nested PluginHealthModel | 1 | 420,812 | 343 |
| Total | 50 | 197,881,604 | 97,959 |

All 50 identified DEX entries use format 038. Android Studio's installed dexlib2 3.0.9 was used for package metadata and targeted reference queries. All class definitions were counted; nested classes, generated classes and duplicated libraries remain separate. The 878,404 method-ID table slots include references, not 878,404 implementations. The 4,673 distinct visible named packages exclude the default and redacted buckets. Package names can recur across rows. The compressed-size column is local to the immediate container; nested sizes are not additive with APK size.

### What is directly related to a watch?

Assignments are by package family, not a call graph. Counts are exact for the rules used. Confidence in purpose is moderate for recognizable families, low for each individual class, and unknown for any specific D3 firmware. No bucket proves a live feature. Zero direct candidates in a row does **not** rule out a watch path there.

| CSV bucket | Definitions | Evidence and limits |
|---|---:|---|
| direct | 564 | 381 wearable, Bluetooth or device bridge candidates; 183 selected device managers such as HR, alarm, watch-face transfer and sync. Not necessarily D3 or even active. |
| companion_ui | 2,781 | 1,263 device screens and related UI; 1,518 watch-face creation and management. Includes some multi-device UI. |
| shared | 54,727 | Platform, app services, health data and other-device adapters. These can carry watch data. Includes 4,600 generated-name candidates. |
| non_watch | 4,988 | 3,936 ads/marketing and 1,052 retail/social/payment integration candidates. No direct watch-control role inferred from their primary purpose. Indirect activity is possible. |
| opaque | 26,119 | No package path. Some of these methods participate in the alarm and goal paths below. They were not reassigned from the namespace census. |
| unknown | 6,407 | A package exists but its purpose was not assigned reliably. |
| excluded | 2,373 | Conservative name-based exclusion for out-of-scope security, identity or privacy areas. These may include false positives. |

**34,899 definitions** are opaque, unknown or excluded. This does not imply the other 63,060 were individually traced. The CSV reason column partitions each row by the following rule families; each class counts once.

- Out-of-scope names were suppressed, obvious generated resource/build names grouped as shared, and default-package names left opaque. More specific package rules took precedence over broad app/library rules.
- `wear_bridge` and `device_manager` are direct candidates. `device_ui` and `watch_faces` are companion UI. Watch-face device transfer was kept separate from editors.
- `platform`, `app_infra`, `app_services`, `health_data`, `other_devices`, `wear_adapter` and `generated` are shared. Examples include Android libraries, network, maps, voice, health history and multi-device measurement.
- `advertising` and `retail_social` are non-watch by primary role. `no_package`, `unresolved` and `out_of_scope` are opaque, unknown and excluded respectively.

## Resource names versus handlers

The denominator here is the **20 selected Ark UI identifiers**, not every symbol in the app. Matching tested exact DEX string-table identifiers, direct string references and field references in in-scope methods. DEX identifiers were found in 44 entries. The categories are mutually exclusive:

| Strongest observed link | Targets | Evidence |
|---|---:|---|
| Executable field reference, not a verified write path | 6 | 22 references in 18 methods: active target text (7), intensity target text (11), upper and lower HR reminders (1 each), HR switch description (1), blood pressure reminder plan (1). Includes display, mapping and formatting uses. |
| Identifier table only in this query | 5 | SpO2 switch description and four sleep averages: respiration, HR, HRV and SpO2. |
| Resource only in this exact-name search | 9 | Low oxygen range, ECG reminder, normal/scientific sleep, steps goal, ring settings, edit goal, device alarm and default sleep alarm. |

No one-to-one binding from these names to a D3 command was established. Numeric resource IDs, aliases, indirect calls, runtime data, Ark bytecode and native code are not resolved by these queries. An absent identifier does not mean the feature is missing.

## Independent production-code evidence

Static method references below are **separate** from resource-name hits. Indexes are decimal method IDs local to the named DEX, not wire commands, code offsets or addresses. These are selected reference sites, not a proven end-to-end sequence.

| Family | Reference sites | What the references establish |
|---|---|---|
| Pulse | classes3.dex #50541, #50554; classes2.dex #21417, #21441 | Device checks distinguish continuous HR, HR enablement, high and low alerts. The reporting path builds a command with service, command, length and body and calls device transport. No sampling interval or D3 response inferred. |
| Alarms | classes17.dex #2912, #3335; classes11.dex #14747, #14915, #14938 | Edit permission, smart and event support are separate checks. Smart fields include index, enabled, hour, minute, repeat and lead time. Event handling references time, repeat, name and a holiday flag. Command construction is present. No bit order, count limit or D3 availability established. |
| Goals | classes2.dex #5582; classes11.dex #15751, #15753 | A UI change sets goal type and step count. Separate goal-processing methods read step, calorie and duration fields and construct bytes. No D3 commit or acknowledgement established. |
| SpO2 | classes3.dex #51279; classes11.dex #15580, #15601 | Cyclic measurement and low alerts are separate capability checks. A capability check does not imply a true result. |

**D3-specific dispatch remains unknown.** Three variants were identified in the product catalogue. None of their three exact model names or paired smart-product IDs occurred as a standalone DEX string in this check. Generic product-map loader references exist in classes2.dex (#18603, #18607), and a card-config reference exists in classes18.dex (#14787). A data-driven match is possible; no model-specific handler or negotiated capability map was demonstrated.

Outside this DEX census: 23 Ark .abc files (20,356,376 bytes; one app module and 22 system components), 174 .so entries including nested archives and ABI copies (294,590,656 bytes), resources, assets, remote configuration, dynamic modules and firmware. Counts describe visible archive entries, not unique libraries or completeness of all possible runtime paths.

[Protocol reference](../huawei-watch-d3.md) | [Android package audit](../huawei-health-17.0.10.300-audit.md)
