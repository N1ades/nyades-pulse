# HUAWEI WATCH D3 and Nyades Pulse: protocol and feature reference

**Scope:** Windows client, authorized Bluetooth Classic RFCOMM connection.

**Reading guide:** Start with the difference between daily monitoring and the live stream.
Use the [feature comparison](#feature-comparison) to check which functions Pulse exposes.
Use the [pair index](evidence/pulse-d3-pairs.md) to trace a packet to a source line.

**Code:** [Nyades Pulse at c8fc4276](https://github.com/N1ades/nyades-pulse/tree/c8fc4276c28ef4d20350a5e0805da26d6fb6685e).

**Comparison:** Huawei Health for Android 17.0.10.300 (1700010300).

**Review date:** 2026-12-12. **Physical watch tests in this review:** none.

## Why Pulse can show a heart rate when Continuous HR is off

**Continuous HR** controls the daily monitoring setting. It does not control the connection to Pulse.
Pulse starts a separate live report when the watch connects.
With **HRV Mode** off, Pulse requests beats per minute (BPM).
With **HRV Mode** on, Pulse requests intervals between beats (RR intervals).
Neither position tells Pulse to stop both reports.

The **Continuous HR** switch shows a local preference.
In this code version, **Apply Sensor Settings to Watch D3** sends that preference to the watch.
**Sync Health** reads other data. It does not read the switch.
A successful reply does not prove that the watch kept the new setting.

The switch alone cannot identify the source of a specific displayed value.
For a source diagnosis, see [Heart rate](#heart-rate) and [Data age and output](#data-age-and-output).

## Contents

**Companion documents:** [39 application operations](evidence/pulse-d3-operations.md) · [Android package audit](huawei-health-17.0.10.300-audit.md) · [210-pair index](evidence/pulse-d3-pairs.md) · [Command table](evidence/pulse-d3-pairs.csv) · [Offline write and encoder tests](evidence/pulse-d3-encoder-checks.md)

- [Scope and evidence](#scope-and-evidence) · [Android package](#android-package) · [Feature comparison](#feature-comparison)
- [Priority changes](#priority-changes) · [Notation](#notation) · [Transport](#transport)
- [Capability discovery](#capability-discovery) · [Heart rate](#heart-rate) · [Data age and output](#data-age-and-output)
- [Sensor settings and history](#sensor-settings-and-history) · [Alarms and messages](#alarms-and-messages)
- [Clock and device status](#clock-and-device-status) · [Weather](#weather) · [Music and applications](#music-and-applications)
- [File transfer](#file-transfer) · [Watch faces](#watch-faces) · [Photo format](#photo-format)
- [Bluetooth Heart Rate Service](#bluetooth-heart-rate-service) · [Offline test vectors](#offline-test-vectors) · [Limits and acceptance tests](#limits-and-acceptance-tests)

## Scope and evidence

This is an implementation reference. It is not a Huawei protocol specification.
The bit positions and field order describe a specified encoder or decoder.
A decoder can accept more formats than the encoder sends.
A name in an Android resource does not specify a packet.

| Label | Evidence | What the evidence does not prove |
| --- | --- | --- |
| CODE | A code path in Pulse at the revision above | A watch accepts the request. |
| TEST | An offline check with artificial data | A physical sensor produced the data. |
| APK | A named resource or static reference in the specified Android package | A command exists, or this watch supports it. |
| MODEL | Huawei lists the feature for the D3 family. | This firmware, region or Windows connection supports it. |
| STD | A Bluetooth SIG definition | The D3 advertises this service. |
| OBSERVED | A result from a specific watch, firmware and authorized session | Support on another watch. No row in this audit has this level. |
| UNKNOWN | The available evidence does not answer the question. | A negative result. Do not equate this label with “unsupported”. |

Use the code revision to resolve all source line numbers.
The application files at [79451d57](https://github.com/N1ades/nyades-pulse/tree/79451d57bf40ac7df8559fa3f37e89b71b8cb77b) and `c8fc4276` are identical.
Only the Windows workflow changed between these two revisions.
The [integration base 5275ef0b](https://github.com/N1ades/nyades-pulse/tree/5275ef0bd3ccd89dec16a4e3c3965dff6a6ae954) changes appearance code.
It does not change `src/proto.rs`, `src/watch.rs`, `src/watch/`, `src/runtime.rs`, `src/osc.rs`, `src/contact.rs` or `src/rules.rs`.
Use `c8fc4276` for UI and configuration line numbers.
The [source directory](https://github.com/N1ades/nyades-pulse/tree/c8fc4276c28ef4d20350a5e0805da26d6fb6685e/src) contains the following evidence.

| ID | Source | Use |
| --- | --- | --- |
| P | [src/proto.rs](https://github.com/N1ades/nyades-pulse/blob/c8fc4276c28ef4d20350a5e0805da26d6fb6685e/src/proto.rs) | Field order, byte order, masks, encoders and decoders |
| W | [src/watch.rs](https://github.com/N1ades/nyades-pulse/blob/c8fc4276c28ef4d20350a5e0805da26d6fb6685e/src/watch.rs) | Requests, indications, timing and side effects |
| D | [src/watch/d3.rs](https://github.com/N1ades/nyades-pulse/blob/c8fc4276c28ef4d20350a5e0805da26d6fb6685e/src/watch/d3.rs) | Reply checks and capability discovery |
| A | [src/watch/api.rs](https://github.com/N1ades/nyades-pulse/blob/c8fc4276c28ef4d20350a5e0805da26d6fb6685e/src/watch/api.rs) | Connection and transfer states, application commands |
| R | [src/runtime.rs](https://github.com/N1ades/nyades-pulse/blob/c8fc4276c28ef4d20350a5e0805da26d6fb6685e/src/runtime.rs) | Heart rate processing, contact events and output |
| O | [src/osc.rs](https://github.com/N1ades/nyades-pulse/blob/c8fc4276c28ef4d20350a5e0805da26d6fb6685e/src/osc.rs) | Legacy Open Sound Control (OSC) output |
| C | [src/config.rs](https://github.com/N1ades/nyades-pulse/blob/c8fc4276c28ef4d20350a5e0805da26d6fb6685e/src/config.rs) | Local settings and bit masks |
| U | [src/ui.rs](https://github.com/N1ades/nyades-pulse/blob/c8fc4276c28ef4d20350a5e0805da26d6fb6685e/src/ui.rs) | Controls and application actions |
| H1 | [Huawei D3 compatibility matrix](https://consumer.huawei.com/cn/support/content/zh-cn16113924/) | D3 model features for four mobile platform groups. Windows is not a column. |
| H2 | [Huawei heart rate measurement](https://consumer.huawei.com/en/support/content/en-us00737153/) | General watch guidance. Not a D3 wire specification. |
| H3 | [Huawei heart rate broadcasts](https://consumer.huawei.com/en/support/content/en-us15827504/) | General broadcast operation. No D3 packet identifier. |

Line references such as `W:939–996` refer to the table above.
The writing follows the short sentence guidance in [ASD-STE100, Issue 9](https://www.asd-ste100.org/assets/files/ASD-STE100_ISSUE9.pdf#page=87).
No formal language certification is implied.

**Boundary:** this document starts at the application data interface of an authorized connection.
It excludes credentials, key material, account recovery and authentication exchanges.
All numeric examples use artificial data.
No Android executable, proprietary source, device identifier, notification or personal health record is part of this document.

## Android package

### Identity

APK evidence applies to one local file. No application was installed to get this evidence.

| Property | Result |
| --- | --- |
| File | `com.huawei.health_17.0.10.300-1700010300_minAPI26(arm64-v8a,armeabi-v7a)(nodpi)_apkmirror.com.apk` |
| File length | 289300035 bytes |
| SHA-256 | `27e6c6dbaa96e09e1314a1b40d00db4e87e73e8c8c8cbb54bcd495cf386c3119` |
| Package | `com.huawei.health` |
| Version name / code | `17.0.10.300` / `1700010300` |
| Android API, minimum / target / compile | 26 / 35 / 36 |
| Native application binary interfaces | `arm64-v8a` and `armeabi-v7a` |
| Android Build Tools 36.0.0 | `aapt2 dump badging` and `apksigner verify --verbose --print-certs` |
| Signature check | Exit 0. APK Signature Scheme v2 verified. One signer certificate. |
| Certificate SHA-256 | `b92825c2bd5d6d6d1e7f39eecd17843b7d9016f611136b75441bc6f4d3f00f05` |

The signature check verifies the file against the included certificate.
This review did not compare that certificate with an independent trusted Huawei certificate.

### Product catalog

Source: `assets/product_map.json`. SHA-256 of the uncompressed member:
`ed9c0df572b94944599e0520e8bde65dfbaad114d069daf9766db96aa337ef69`.
Each row has the JSON Pointer prefix `/18/productList/`. The index starts at zero.

| Index | Product name | `modelName` | `smartProductId` | `deviceType` |
| ---: | --- | --- | --- | --- |
| 130 | HUAWEI WATCH D3 | `RIV-B10` | `M0FF` | `06D` |
| 131 | HUAWEI WATCH D3 | `RIV-B11` | `M0FG` | `06D` |
| 132 | HUAWEI WATCH D3 | `RIV-B12` | `M0FH` | `06D` |
| 133 | HUAWEI WATCH H9D30 | `RIV-B10B` | `M0FI` | `06D` |

The three D3 rows have `productType = wearWatch` and `manufacturerId = 001`.
These values are catalog strings. They are not service numbers.
The fourth row is a negative test. Neither a prefix match nor the value `06D` identifies a D3.

Pulse checks the three exact model names for a contact alert (`A:72–85`).
It can also accept the exact product name, without a case distinction.
An idle transfer state is necessary.
This check is not a firmware capability check.

### Application data types

Source: `assets/FunctionSetCardConfig.json` version 1.0.15. Uncompressed SHA-256:
`b54a821cf82c4966eb4637ca811d9a252106a9d845f5d7715cd8a027c93299b1`.
All 13 `deviceCapability` arrays in `/cardConfigList` are empty.
The table gives selected `dataTypes` in decimal order as stored.

| Array index | Card | Values |
| ---: | --- | --- |
| 1 | Heart rate | `46019, 2002` |
| 2 | Sleep | `44102, 44103, 44101, 44105, 44001, 44002, 44108, 44104` |
| 4 | Stress | `44307, 2034` |
| 5 | Oxygen saturation | `47204` |
| 7 | Blood pressure | `2006, 2007` |
| 8 | Temperature | `2104, 400011975, 400012430` |
| 11 | Activity rings | Empty array |

These numbers do not specify command numbers, bit masks, Bluetooth UUIDs or sensor addresses.
For example, the presence of a glucose card does not prove that the watch has a glucose sensor.
The Huawei matrix specifies a separate accessory for that function (H1, note 1).

### User interface resource index

Source: `assets/arkui-x/arkuix/resources.index`. Uncompressed SHA-256:
`c0220abcd1e98930f3da552dab982eba5e3bf1fede7267dced5055268267a529`.
Each offset identifies the first standalone ASCII symbol in that member.
Byte zero is the first byte after decompression. These are not ZIP offsets or packet offsets.

| Symbol | Offset | Evidence limit |
| --- | ---: | --- |
| `IDS_heart_rate_switch_description` | `0x1D9629` | The application has a switch description. |
| `IDS_high_heart_rate_reminder` | `0x1D9A8F` | No high threshold encoding. |
| `IDS_low_heart_rate_reminder` | `0x200E38` | No low threshold encoding. |
| `IDS_spo2_rate_switch_description` | `0x2158F7` | No sample period. |
| `IDS_blood_pressure_remind_plan` | `0x1BFAD4` | No cuff control command. |
| `IDS_ecg_remind_settings` | `0x22F6E7` | No electrocardiogram data format. |
| `IDS_steps_goal` | `0x21745F` | No field width. |
| `IDS_activity_rings_settings` | `0x1BC920` | No target write format. |
| `IDS_modify_goal` | `0x20196D` | No list of permitted values. |
| `IDS_single_circle_active_target_desc` | `0x21C886` | No command for one ring. |
| `IDS_single_circle_intensity_target_desc` | `0x21C8EA` | No intensity measurement format. |
| `IDS_device_alarm_clock` | `0x1C31A8` | No alarm count or day mask. |
| `IDS_sleep_detection_default_alarm` | `0x21F6F3` | Separate symbol. Not proof of a watch alarm type. |
| `IDS_trusleep_five_avg_breath_rate` | `0x218F60` | Average, not a live stream. |
| `IDS_trusleep_five_avg_heart_rate` | `0x218FB6` | Average, not a live stream. |
| `IDS_trusleep_five_avg_hrv` | `0x218FFE` | Average, not a live stream. |
| `IDS_trusleep_five_avg_spo2` | `0x219042` | Average, not a live stream. |
| `IDS_low_blood_oxygen_range` | `0x200D90` | No threshold unit or field width. |
| `IDS_wearing_normal_sleep` | `0x28DC52` | No data channel. |
| `IDS_wearing_scientific_sleep` | `0x21A0A6` | No history schema. |

The review confirmed 20 of 20 selected resource names at the specified offsets.
The [DEX study](evidence/pulse-d3-apk-dex.md) separates identifier matches from code references.
The [package audit](huawei-health-17.0.10.300-audit.md) compares command construction with Pulse.
This count covers only the selected names. It is not a measure of Android protocol coverage.
The Android package contains information for multiple products.
No resource string in this table proves the direction, permissions, timing or reply code of a D3 request.

## Feature comparison

The first column identifies the evidence. The second column separates the D3 family from a specific watch.
`MODEL / ?` means Huawei lists the feature, but the firmware of the test unit is unknown.
`APK / ?` identifies Android evidence only. `CODE / ?` identifies a Pulse code path only.
`Local` means the function does not require watch support.
A question mark never indicates a firmware rejection.

**Pulse status:** FULL means that the specified local operation has an implementation.
PARTIAL identifies a missing control, result check or data path.
NONE means no corresponding path in the reviewed version.
The status does not certify performance on a physical watch.
Unless a row states otherwise, use simulated replies for the tests in the last column.

### Heart rate and health

| Function and source | D3 family / unit | Pulse behavior | Missing function and safe test |
| --- | --- | --- | --- |
| Daily heart rate, H1, H2, APK, `07/17` | MODEL / ? | PARTIAL. Boolean preference and batch write. | Show local, sent and verified values. Test a failed second write. |
| Smart and real-time monitoring, H2 | General Huawei guidance / ? | NONE. No daily mode selection. | Verify model support before adding a selector. |
| Live BPM, `19/01 → 19/03` | CODE / ? | PARTIAL. Default live report. | Add a separate live switch. Keep the link open in the off test. |
| RR and heart rate variability (HRV), H1, `19/05` | MODEL for HRV / ? for RR packets | PARTIAL. Pulse calculates its own HRV. | Preserve interval order. Test alternating intervals. |
| Single reading, H2 | General guidance / ? | NONE. A live subscription is not one reading. | Establish a documented read interface first. |
| Heart rate broadcast, H1 and H3 | MODEL / ? | NONE for a separate Bluetooth Heart Rate Service receiver. | Verify service discovery and notifications before offering this mode. |
| Workout history and automatic workout detection, H1 | MODEL / ? | NONE. No workout session model. | Test a read-only import of two sessions with different time zones. |
| Steps, energy and distance, `07/03` | CODE / ? | PARTIAL. Sums records. No data age. | Distinguish no reply from a real zero. |
| Activity goals, H1, APK, `07/01` | MODEL / ? | PARTIAL. Step target only. | Keep other ring targets separate. Verify their field definitions first. |
| Oxygen saturation, H1, APK, `07/24`, `07/0B` | MODEL / ? | PARTIAL. Auto switch and one retained value. | Add a time and source. Test a record without oxygen data. |
| Resting heart rate, `07/0B` | CODE / ? | PARTIAL. One retained value. | Label the result as history. Test the previous day boundary. |
| High and low rate alerts, APK, `07/1D`, `07/22` | APK + CODE / ? | PARTIAL. Two local thresholds, one batch. | Report the result of each write. Test a timeout between the two. |
| Sleep, H1, APK, `07/16` | MODEL / ? | PARTIAL. TruSleep switch only. | No stages or sleep summary. Verify an authorized history schema. |
| Blood pressure, H1, APK | MODEL / ? | NONE for readings. A face widget is not an import. | Use only a documented read-only record. Do not start a measurement. |
| Body and skin temperature, H1, APK | MODEL / ? | NONE. | Verify units, body site and time before display. |
| ECG, H1, APK | MODEL / ? | NONE. A reminder label is not a trace. | Require an authorized export specification. |
| Stress, APK | APK / ? | NONE for measurements. A face widget exists. | Do not infer sensor data from the widget number. |
| Sleep breathing and other regional health functions, H1 | MODEL, regional / ? | NONE. | Check region, product and access conditions. Do not infer a Windows interface. |

### Device, messages and output

| Function and source | D3 family / unit | Pulse behavior | Missing function and safe test |
| --- | --- | --- | --- |
| Connect, pair, cancel and disconnect, `A:87–170` | CODE / ? | PARTIAL. Separate commands. No multi-watch selection. | Test two simulated devices with different model names. |
| Service and command discovery, `D:107–245` | CODE / ? | PARTIAL. Pulse uses selected flags during setup. | Retain a capability report per session. Test a short response. |
| Battery and wear state, `01/08`, `34/01` | CODE / ? | PARTIAL. Poll and event data. | Show unknown state and age when a field is missing. |
| Clock, locale and units, `01/05`, `0C/01` | CODE / ? | PARTIAL. Clock write and language controls. | Compare the reply with the sent offset. Test half-hour zones. |
| Find watch and Find PC, H1, `37/01`, `0B/01` | MODEL for watch and phone / ? for PC | PARTIAL. Ring command and PC sound. | Distinguish command sent from audible output. |
| Alarms, H1, APK, `08/01` and `08/03` | MODEL / ? | PARTIAL. Add, enable, delete, save and refresh. | Add edit, custom days and readback comparison. Test a failed refresh. |
| Messages, H1, `02/01` | MODEL / ? | PARTIAL. Manual messages and Windows alerts. | Add per-application selection. Test a disabled source. |
| Replies and call feedback, H1, `02/*` | MODEL, platform dependent / ? | PARTIAL. Test call state only. | No phone call bridge or message reply. Test an incoming status without a call. |
| Touch alerts, `W:1996–2016` | CODE / ? | PARTIAL. Pulse sends a notification. | No direct motor control. Distinguish preview, reply and physical vibration. |
| Contact input, `src/contact.rs:15–31,414–425,526–557` | Local | FULL for eight local zones and preview. | Test threshold, hold time and cooldown without a watch. |
| OSC rules, `src/rules.rs:9–54` | Local | FULL for eight rules and 16 source choices. | Oxygen, distance and resting rate are not sources. Test age limits before adding them. |
| Legacy VRChat output, `O:168–214` | Local | PARTIAL. Four packs, custom routes and chat output. | Show the actual output value. Compare two normalization formulas. |
| Weather, H1, `0F/*` | MODEL / ? | PARTIAL. Manual and automatic updates. | Identify estimated forecast entries. Test missing hourly data. |

### Media, files and appearance

| Function and source | D3 family / unit | Pulse behavior | Missing function and safe test |
| --- | --- | --- | --- |
| Music, H1, `25/*` | MODEL / ? | PARTIAL. Track list, upload, removal and PC controls. | Verify a new track by identifier. Test a repeated page. |
| Audio endpoint selection, `src/audio.rs:180–300` | Local | FULL for local Windows endpoint control. | Do not infer a call transport from this control. |
| Application management, H1, `2A/*` | MODEL for the mobile store / ? | PARTIAL. List, file upload and removal. | Verify installation and version separately. Test a transfer without a new list entry. |
| File transfer, `28/*` | CODE / ? | PARTIAL. Progress, cancel and timeout. | Verify the final result and target. Test a delayed failure after 100%. |
| Installed faces, `27/02`, `27/03`, `27/06` | MODEL / ? | PARTIAL. List, activate, remove and install. | Select the exact replacement slot. Test two eligible slots. |
| Gallery photo, H1, `27/08` and `27/09` | MODEL / ? | PARTIAL. Upload, order, removal and layout. | Show the item that will leave a full gallery. Test cancellation. |
| Gallery video, H1, `27/0F` and `27/10` | MODEL / ? | PARTIAL. Upload, order, removal and preset visibility. | Preserve visibility. Test a full gallery with no custom item. |
| Screen Studio, `U:1513–1578,1900–1974` | Local editor / ? for delivery | PARTIAL. A cached layout can supply the editor. | Distinguish a cached layout from a new read. JSON export is not installation. |
| Maps, calendar, notes and remote camera, H1 | MODEL / ? | NONE in the reviewed routes. | No supported Windows commands established. |
| Wallet, access cards and regional services, H1 | MODEL, platform dependent / ? | NONE. Outside the scope of this interface. | Do not infer device access from a mobile feature list. |

The ten navigation routes start in `src/ui/shell.rs:9–44`.
Other controls: `src/ui/home.rs:581–694`, `src/ui/connection.rs:110–153`, `src/ui/touch.rs:108–208,288–439` and `src/ui/rules_view.rs:108–158,221–276`.
See `U:873–1282,1981–2352` for output, messages, health, watch faces, audio and applications.
`A:169–247` defines 39 application commands.
This count includes local operations. It is not a count of D3 services.

## Priority changes

These are audit findings, not changes to the executable.

1. **Separate live reporting from daily monitoring.** Give the user a live OFF state.
   Show the source and age of the last value. Keep the Bluetooth connection for other functions.
   A local output control can stop BPM messages to OSC. It cannot prove that the watch stopped its sensor.
2. **Preserve RR order.** Use a copy for the median. Keep the original order for interval differences.
   Do not present packet order as chronological order until the device format confirms it.
3. **Report each write result.** Keep local, sent, accepted and verified states separate.
   Do not show a successful refresh when the last read failed.
4. **Protect existing content.** Show the exact face, photo or video before a replacement.
   Stop the operation if the available slots change. Verify the resulting list.
5. **Show negotiated support.** Keep the session capability map and flag incomplete replies.
   Do not expose a new command solely because the APK has a related label.

## Notation

- `PC → D3` is an outgoing message. `D3 → PC` is an incoming message.
- `SID/CID` is the service identifier and command identifier. Each identifier is one hexadecimal byte.
- Tag names and byte sequences use hexadecimal notation. A prefix of `0x` also identifies hexadecimal notation.
- Counts, field widths, durations, indices and numerical examples use decimal notation unless specified.
- `u8`, `u16`, `u32` and `u64` are unsigned integers. `i8` and `i32` are signed integers.
- `BE` means the most significant byte comes first. `LE` means the least significant byte comes first.
- Bit 0 is the least significant bit. Byte offsets start at zero. The end of `[start,end)` is excluded.
- `tag:type=value` specifies a field. `Ø` specifies a value of zero bytes. It is not the byte `00`.
- `{…}` encloses child fields. `*` permits repetition. `?` permits omission. `str` means UTF-8 bytes.
- `ACK` means a protocol reply. A write to the Bluetooth stream is not an ACK.
- No example below is an instruction to transmit data to a watch.

## Transport

### Frame format

The Windows client uses a Bluetooth Classic RFCOMM byte stream. One read can contain part of a frame or more than one frame. Pulse reads a maximum of 4096 bytes at a time. If a write transfers only part of the data, Pulse writes the remaining bytes.

Source: `src/win.rs:196–241`, `RfcommStream`. See also `src/watch.rs:313–351`, `send_raw`, `wire_packets`, and `pump`.

| Byte position from zero | Size in bytes | Field |
|---|---:|---|
| 0 | 1 | Start byte `5A` |
| 1 | 2 | Length `L:u16be`. The count starts at the flag. It stops before the CRC. |
| 3 | 1 | Flag: `00` complete, `01` first, `02` intermediate, `03` last |
| 4 | 1 | SID for a complete frame. Sequence number (SEQ) for a fragment. |
| 5 | 1 | CID for a complete frame. SID for the first fragment. Data starts here in other fragments. |
| 6 | 1 | CID for the first fragment. Data starts here in a complete frame. |
| `3+L` | 2 | CRC-16/XMODEM, `u16be` |

The total frame size is `L+5`. The body size `N` excludes SID and CID. For protected messages, `N` includes the protection fields.

```text
Complete      5A L_hi L_lo 00     SID CID body      CRC_hi CRC_lo   L = 3 + N
First         5A L_hi L_lo 01 00  SID CID part_0    CRC_hi CRC_lo   L = 4 + len(part_0)
Intermediate  5A L_hi L_lo 02 seq         part_i    CRC_hi CRC_lo   L = 2 + len(part_i)
Last          5A L_hi L_lo 03 seq         part_last CRC_hi CRC_lo   L = 2 + len(part_last)
```

The CRC covers `frame[0..3+L)`. This includes the start byte and length. Each fragment has its own CRC. The polynomial is `1021`. The initial value and final XOR are `0000`. There is no bit reflection. The CRC of ASCII `123456789` is `31 C3`. A correct CRC does not prove that the source is authentic.

Source: `src/proto.rs:18–28,177–223`, `crc16_xmodem`, `serialize_unsliced`, and `serialize_sliced`.

### Frame assembly

`PacketParser::feed` keeps incomplete data for the next read. It finds `5A` and reads the length. It waits for `L+5` bytes. If `L=0` or `L>32767`, the parser clears both buffers. If the CRC is incorrect, the parser discards the frame and clears the fragment buffer.

For fragments, the parser removes the flag and SEQ. It joins the data in the order of arrival. Flag `03` ends the message. The first two bytes of the result are SID and CID. All subsequent bytes are the body.

**Limit of this implementation:** The receiver does not check the sequence numbers. It treats flags outside `01..03` as a complete frame. An independent decoder should accept only the four specified flags. It should check fragment order and limit the total size.

Source: `src/proto.rs:225–291`, `PacketParser::feed`.

### Exact fragment sizes

The client limits the negotiated frame size `S` to 64 through 1022 bytes. The default is 244. The separate MTU field has a default of 20. The writer does not use this field for the frame size. The `sliced` argument selects the function. Not all requests use fragmentation.

For the specified range, `M = S−7`. The function uses `max(16, saturating_sub(S,7))`. The number of frames is `K = ceil((N+2)/M)`. If `K≤1`, the function makes one complete frame without SEQ.

For `K>1`, the first body offset `off` is zero. For each frame `i` from zero through `K−1`:

1. Calculate `size = min(S, N−off+7)`.
2. Set `L = size−5`.
3. Set `SEQ = i mod 256`.
4. For the first fragment, include SID and CID.
5. Copy `size−9` body bytes for the first fragment, or `size−7` for a subsequent fragment.
6. Increase `off` by the number of body bytes.
7. Append the CRC of this frame.

The first size calculation occurs **before** the adjustment for SID and CID. This detail affects the first boundary. A fragment can divide a TLV field.

| Body size N | Frame sizes at S=64, in bytes |
|---:|---|
| 55 | 63, complete |
| 56 | 63, 9 |
| 57 | 64, 9 |
| 58 | 64, 10 |
| 112 | 64, 64 |
| 113 | 64, 64, 8 |

Source: `src/proto.rs:188–223,379–402` and `src/watch.rs:313–338`. The offline test checked all six rows.

### Tag, length, value (TLV)

The client keeps the fields in order. A tag can occur more than once. Each field has this structure: `tag:u8 || length:varuint || value[length]`. The length counts only the bytes of the value.

Bit 7 of each length byte is 1 if another length byte follows. Bits 6 through 0 contain seven bits of the length. The most significant group comes first. This is not LEB128. For each byte, the decoder calculates `v = (v << 7) | (byte & 0x7F)`. The initial value of `v` is zero.

| Length | 0 | 127 | 128 | 255 | 300 | 16383 | 16384 |
|---|---|---|---|---|---|---|---|
| Bytes | `00` | `7F` | `81 00` | `81 7F` | `82 2C` | `FF 7F` | `81 80 00` |

- `01 00` is an empty field with tag `01`. It is not an absent field.
- `sub` stores the complete child TLV in the value. The message definition identifies the child fields.
- `u8`, `u16`, `u32`, and `u64` use 1, 2, 4, and 8 bytes. The most significant byte comes first.
- `get_u64` accepts 1 through 8 bytes. `get` returns the first matching value. A decoder for repeated fields must examine the list.
- Strings use UTF-8 without a final zero. Example: `07 02 D0 AF` contains the letter “Я”. The reader replaces invalid UTF-8. It removes NUL, CR, LF and spaces at both ends.
- The parser permits one final `00` byte. An incomplete length or value gives `None`.
- `Packet::new` does not decode a TLV for `0A/05`, `2C/05`, `1C/05`, or `28/06`.

Source: `src/proto.rs:30–175`, `encode_varint`, `decode_varint`, `Tlv`, and `Packet`.

### Protected bodies and result fields

The authorized transport supplies a verified application body to the decoder.
At the frame boundary, count the whole protected body in `N`.
Protection fields are not application settings.
Do not parse a body if the transport cannot verify it.
This reference does not define the security exchange.

A tag byte `7F` identifies a result. A value byte `7F` in another field does not. The standard Pulse success value is `100000` decimal. Its TLV is `7F 04 00 01 86 A0`. The general check also accepts numeric zero.

`Packet::ok` permits an absent result. `check_d3_code` rejects an invalid TLV, a repeated result tag, or a result field without a valid number. `request_ok` includes this check. `request` alone does not. An absent result does not prove that the watch applied a change.

Source: `src/proto.rs:6,168–175`, `src/watch/d3.rs:59–74`, `src/watch.rs:354–364`.

### Decoder selection and supported functions

The client does not register decoders at run time. It uses `(SID,CID)`, the current request, and the `match` in `Session::on_unsolicited`. The lists of supported functions do not register decoders.

In an established session, `wait_for` first checks the queue. Then it reads packets and selects the matching SID and CID. Other packets go to the event handler. SEQ identifies a fragment, not a request. During session verification, the client does not execute unrelated events.

| Incoming pair | Handler or destination |
|---|---|
| `19/03`, `19/05` | Heart rate decoder. The result is a `WatchEvent::LiveBeat` event. |
| `02/02`, `02/03`, `02/05` | The handler clears an active `call_id`. It does not identify a specific button. |
| `34/01` | For source `BatteryEventMgr`, field `07` contains JSON. Pulse reads `powerValue` from 0 through 100. It compares `chargingStatus` and `wearingStatus` with `ON`. Charging has priority. The handler puts icon data in a separate queue. |
| `01/10`, `0B/01`, `25/01`, `25/03` | Client information, Find PC sound, and media functions. Client flags control the last two functions. |
| `27/05`, `0F/03`, `0F/04` | Watch face and weather handlers. These packets do not enter the upload queue. |
| `28/*`, `25/09` | Queue for file or track information. |
| `1A/06` | The client does not confirm an account reset. |

Source: `src/watch.rs:340–524,2059–2081`, `src/runtime.rs:209–238`. The output check is in `src/watch/d3.rs:6–12` and `src/watch.rs:317–319`.

## Capability discovery

| Pair | Interpretation |
|---|---|
| `01/02` | Service `01` is implicit. Pulse examines the first field other than `7F` or `7C`. If byte `i` is 1, the service is `D3_SERVICES[i+1]`. This is a byte array, not a packed bit mask. |
| `01/03` | Request container `81` has pairs of `02` (service) and `03` (command list). In the reply, `04` contains one byte per command for the preceding `02`. Byte `i` with value 1 selects entry `i` in that service's command list. It does not select CID `i`. |
| `01/31` | This is a query about settings. Pulse accepts a success result or a nonempty field from `01` through `06`. Pulse rejects empty or repeated fields in this range. It does not interpret all possible values. This reply does not prove that the initial setup is complete. |

The list of requested functions does not prove that the watch supports them. Source: `src/watch/d3.rs:117–245,329–389`, `supported_services`, `command_support`, and `post_auth`.

### Request and reply fields

1. `01/07` requests product data. Pulse sends these empty tags in order: `01 02 07 09 0A 11 12 16 1A 1D 1E 1F 20 21 22 23`.
   The reply needs a nonempty field in `01`, `02` or `07`.
   `07` identifies the firmware string. `0A` is the model. Omit private device fields from any report.
   Pulse also reads the name from `0F` if present. It does not explicitly request `0F` here.
   The optional `1F` setup flag must be unique and numerical (0 or 1).
   Value 1 stops the setup sequence. Absence is not a recorded zero.
2. `01/05` sets the clock. Thus a connection is not a read-only operation.
3. `01/02` has one field: `01` with 46 service bytes. The table below gives their order after implicit service `01`.
   The code requires service `1A` in this response.
4. `01/03` has one `81` container for the entire query.
   Each supported service with a command list contributes `02:u8`, then `03:bytes`.
   Pulse processes nested fields when the high tag bit is 1.
   Each nested level starts with no current service. A one-byte `02` selects a service at this level.
   Each `04` uses the command order for that service.
5. The setup checks require `01/31` and `1A/05` support. The latter is an account check outside this document.
   Optional requests include `01/37` with `01:Ø` and `01/12` with `81:Ø`.
   A positive flag for `26/02` leads to a request for `26/01` with `02:Ø, 01:Ø`.
   This difference is in the code. Its protocol rationale is UNKNOWN.
6. After the account check, `01/31` requests empty tags `01` through `06`.
   This is not a readback of `07/17`.

Source: `D:107–115,171–269,345–389`, `P:405–421`.
The code does not retain this full command table for all subsequent UI decisions.
An omitted response byte does not prove that the watch lacks a function.
Bytes other than `01` do not add a positive flag. The code ignores excess indices.
The interpretation of non-binary values is UNKNOWN.

### Ordered query table

Source: `D:117–169`, `D3_SERVICES` and `D3_COMMANDS`.
There are 47 service entries. Of these, 34 have command lists with 173 service and command pairs.
The other 13 services have no command list in this code.
The table preserves array order. The middle column is a decimal count.

| SID | Count | CID bytes, in query order |
| --- | ---: | --- |
| `01` | 30 | `04 07 08 09 0A 0D 0E 10 11 12 13 14 1B 1A 1D 21 22 23 24 29 2A 2B 32 2E 31 30 35 36 37 2F` |
| `02` | 6 | `01 04 05 06 07 08` |
| `03` | 3 | `01 03 04` |
| `04` | 1 | `01` |
| `05` | – | No list |
| `06` | – | No list |
| `07` | 27 | `01 03 05 07 08 09 0A 0E 10 13 16 15 17 18 1B 1C 1D 1E 21 22 23 24 25 28 29 06 1F` |
| `08` | 3 | `01 02 03` |
| `09` | 6 | `01 0B 0C 0D 0E 0F` |
| `0A` | 3 | `01 09 0A` |
| `0B` | 2 | `01 03` |
| `0C` | 1 | `01` |
| `0D` | – | No list |
| `0E` | – | No list |
| `0F` | 9 | `01 03 05 06 07 08 0A 0B 0C` |
| `10` | – | No list |
| `11` | – | No list |
| `12` | – | No list |
| `13` | – | No list |
| `14` | – | No list |
| `15` | – | No list |
| `16` | 3 | `01 03 07` |
| `17` | 10 | `01 04 06 07 0B 0C 10 12 15 17` |
| `18` | 6 | `01 02 04 05 06 09` |
| `19` | 2 | `01 04` |
| `1A` | 5 | `01 03 07 05 06` |
| `1B` | 4 | `01 0F 19 1A` |
| `1C` | – | No list |
| `1D` | 10 | `01 02 03 04 05 06 07 08 09 0A` |
| `1E` | – | No list |
| `1F` | – | No list |
| `20` | 6 | `01 02 03 04 09 0A` |
| `22` | 1 | `01` |
| `23` | 2 | `02 0B` |
| `24` | 12 | `01 02 03 04 05 06 07 08 09 0A 0B 0C` |
| `25` | 3 | `02 04 0E` |
| `26` | 2 | `02 03` |
| `27` | 2 | `01 0E` |
| `2A` | 2 | `01 06` |
| `2B` | 1 | `12` |
| `2D` | 1 | `01` |
| `2E` | 3 | `01 02 03` |
| `30` | 1 | `01` |
| `32` | 1 | `01` |
| `33` | 2 | `01 02` |
| `34` | 1 | `01` |
| `35` | 2 | `03 04` |

These are candidate queries, not a list of permitted operations.
Not all runtime packets occur in this table.
For example, the table lists `19/01` and `19/04` but not the incoming `19/03` or `19/05` reports.
The runtime also uses `07/0B`, `28/*` and `37/01` outside these command lists.

### Artificial capability examples

`01/02` value bytes `00 01 00 00 00 01` indicate services `03` and `07`.
The parser also includes service `01`. It cannot determine the missing service flags.
This short example does not meet the setup requirements.

For service `19`, the request list is `01 04`.
The synthetic reply body `81 07 02 01 19 04 02 00 01` selects only `19/04`.
The seven bytes inside `81` consist of a three-byte service field and a four-byte flag field.
The second flag selects CID `04`, not CID `02`.

### Coverage of the implementation

The [machine-readable command index](evidence/pulse-d3-pairs.csv) gives a row for each of the 210 distinct pairs.
The [coverage guide](evidence/pulse-d3-pairs.md) gives the reply classes and the count per service.

These counts refer to Pulse source paths, not Android handlers.
They count unique pairs, not calls or successful operations.

| Set | Rule | Count |
| --- | --- | ---: |
| A | Literal SID and CID in `send`, `send_raw`, `request`, `request_ok` or `wait_for` (W:403–545,754–1801,1875–2268) | 53 |
| B | Additional incoming pairs from `on_unsolicited` or the file handler | 11 |
| C | Product, clock, discovery and setting queries from `D:345–389`, without the account exchange | 8 |
| A ∪ B ∪ C | `01/05` occurs in both A and C. | 71 |
| Pairs in both the union and the ordered query table | Source path and query candidate | 34 of 173 |
| Pairs only in the union | A source path outside the query table | 37 |
| Pairs only in the query table | No mapped path in this selection | 139 |
| Physical watch confirmation | No hardware session in this review | 0 of 71 tested. The number of eligible pairs is UNKNOWN. |

B = `19/03 19/05 02/02 02/03 02/05 0B/01 25/01 25/03 0F/03 0F/04 28/05`.
C = `01/07 01/05 01/02 01/03 01/31 01/37 01/12 26/01`.
The counts omit authentication, account operations and open-ended wildcard expansion.
A positive capability flag alone does not count as a command handler.

```text
In the query table and the mapped code:
01/07 01/08 01/10 01/12 01/31 01/37 02/01 02/04 02/05 02/06
07/01 07/03 07/0A 07/16 07/17 07/1D 07/22 07/24 08/01 08/03
0B/01 0C/01 0F/01 0F/03 0F/05 0F/06 0F/08 0F/0A 19/01 25/02
25/04 2A/01 2A/06 34/01
In the mapped code only:
01/02 01/03 01/05 02/02 02/03 02/0B 07/0B 0B/02 0F/02 0F/04
0F/09 19/03 19/05 25/01 25/03 25/05 25/08 25/09 26/01 27/02
27/03 27/05 27/06 27/08 27/09 27/0F 27/10 28/01 28/02 28/03
28/04 28/05 28/06 28/07 28/08 2A/03 37/01
```

## Heart rate

### Control and data paths

```text
Local preferences                    Authorized session              PC data path
AUTO_HR  ── Apply Sensors ──────────> 07/17        (daily setting)
HRV_RRI ── stream controller ──────> 19/01        (live mode)
                                     19/03  ─────> filtered BPM ──┐
                                     19/05  ─────> RR + SQI ──────┴─> LiveBeat → HrTracker → UI and OSC
Sync Health or timer ───────────────> 07/03, 07/0A, 07/0B ──────────> totals, resting rate, SpO₂
```

`AUTO_HR` and `HRV_RRI` are different bits in PC memory (`C:299–332`).
They are not bits in the same outgoing watch packet.
`SetWatchPrefs` updates the worker and calls `maintain_bg_hr`.
It does not issue `07/17`. Source: `U:1165–1212`, `src/app.rs:497–498,638`, `R:250–262` and `W:1907–1914`.

| Local bit | Mask | Flag | Initial state in `WatchFlags::DEFAULT` |
| ---: | --- | --- | --- |
| 0 | `0001` | No named flag here | 0 |
| 1 | `0002` | `MEDIA_BRIDGE` | 1 |
| 2 | `0004` | `FIND_PC` | 1 |
| 3 | `0008` | `IMPERIAL` | 0 |
| 4 | `0010` | `AUTO_HR` | 1 |
| 5 | `0020` | `TRUSLEEP` | 1 |
| 6 | `0040` | `AUTO_SPO2` | 1 |
| 7 | `0080` | `HIGH_HR` | 0 |
| 8 | `0100` | `LOW_HR` | 0 |
| 9 | `0200` | `HRV_RRI` | 0 |
| 10 | `0400` | `AUTO_WEATHER` | 0 |
| 11 | `0800` | `WIN_NOTIFS` | 0 |
| 12–15 | `F000` | No named flags here | 0 |

The initial `u16` value is `0x0076`. A saved setting can differ.
The actual value on a watch is UNKNOWN until a separate read confirms it.

### Live mode selection

Source: `W:939–996,1907–1914,1953–1965,1977,2040,2059–2062`.
All fields in the next table have a one-byte value. The fields are in transmission order.

| Mode | Selection | Open request `19/01` | Close request `19/01` | Expected input |
| --- | --- | --- | --- | --- |
| `SilentBpm` | `HRV_RRI = 0` | `01=01, 02=02` | `01=02, 02=02` | `19/03` |
| `ActiveRri` | `HRV_RRI = 1` | `01=03` | `01=04` | `19/05` |
| `Off` | Internal state | None | None | No selected stream |

The worker does not check `AUTO_HR` to select the live mode.
With an active session, it selects one of the first two modes.
There is no independent user control for a permanent live OFF state in this revision.

- The open request uses `request_ok` with a 4 s timeout. Pulse then marks `bg_hr_active` true on success.
- This field is a client state. It is not a daily setting or proof of a new sample.
- The close function waits up to 3 s. It does not use the reply to confirm sensor status.
- The worker waits at least 3 s after a mode closure. It uses a 15 s delay after an open attempt.
- For an open stream, a silent-stream retry requires 45 s since opening and 45 s without a valid event.
- If the mode is still `Off` after an unsuccessful open, Pulse can retry after the 15 s delay.
- A file upload can interrupt `ActiveRri`. The upload path sets a 7 s delay before a new attempt.
- The event handler can accept either report independently of the selected mode. A late report can arrive during a change.
- The source comments estimate 5 s between BPM reports and 4 s between RR reports. These times are not guarantees.

**Four different operations:** suppression of OSC output, closure of a report, disconnection and stopping a sensor.
A local OSC filter can stop selected outgoing data without changing the watch connection.
The report close request changes the client stream state.
`Disconnect` stops automatic reconnection for this run. It attempts a stop without waiting for a reply, then closes the link.
None of these results proves that the physical sensor stopped sampling.
A new application version would need separate status indications for these operations.

### Report fields and numerical checks

| Pair | Field path | Read operation | Accepted range and output |
| --- | --- | --- | --- |
| `19/03` | `81 → 82* → 03` | BE integer, then `u16` | First value in 30–230 BPM. `rr_ms = 0` indicates no interval. |
| `19/05` | `82 → 83* → 04` | BE integer, then `u16` | RR interval in ms. Keep 350–1500 inclusive. |
| `19/05` | Same `83`, field `05` | BE integer, then `u8` | Signal quality index (SQI). Missing means 0. Keep SQI ≥ 50. |

The generic reader accepts one through eight value bytes.
These casts specify the decoder, not a confirmed wire width for all firmware versions.
The offline vectors use one BPM byte, two RR bytes and one SQI byte.
Source: `P:129–135,723–746` and `W:425–439,526–545`.

The receiver sorts the valid intervals into ascending order.
For `n > 0` it selects `rr[floor(n/2)]`, the upper median for an even count.
It calculates `round(60000 / median_ms)` with single-precision floating point.
If a filtered BPM is at most 12 s old, Pulse compares the two values.
A difference greater than 15 BPM selects the filtered value. A difference of exactly 15 does not.
Pulse emits one `LiveBeat` per valid interval with the same selected BPM.
An empty accepted set does not cause an event.

### Interval order and HRV

Pulse passes the sorted intervals to the tracker (`W:535–544`).
The tracker keeps up to 20 accepted intervals (`R:91–115`).
It needs at least four intervals. It ignores consecutive differences with an absolute value above 250 ms.
With at least two retained differences, the calculation is `sqrt(sum(delta²)/count)` in ms.
This is a local estimate of the root mean square of successive differences (RMSSD).
It is not a recorded Huawei HRV value.

**Test case:** an artificial packet contains `800, 1000, 800, 1000` ms.
The input order gives `sqrt(120000/3) = 200` ms.
The sorted sequence is `800, 800, 1000, 1000` ms.
It gives `sqrt(40000/3) ≈ 115.47` ms.
Both sequences give the same upper median. They do not give the same RMSSD.
The watch order itself still needs independent validation.

### Other measurement contexts

H2 distinguishes an individual reading, smart monitoring, real-time monitoring and workout measurement.
H3 describes a separate broadcast function. H1 lists heart rate broadcast for the D3 family.
None of these sources identifies these modes with `19/03` or `19/05`.
Pulse has no dedicated single-reading request in the reviewed path.
A history read does not generate `LiveBeat`.

## Data age and output

### Tracker

Source: `R:52–149,217–229,405–446`, `src/ui/home.rs:279–281` and `src/ui/shell.rs:732–825`.

- An event with BPM 0 does not update the tracker. Other accepted events set the local reception time.
- The raw value is the latest accepted BPM. The displayed live value requires a connected watch and a live sample.
- `alpha = 1 − clamp(smoothing_percent / 100, 0, 0.85)`.
- If the previous smoothed value is at most 1, the new value is the raw BPM.
- Otherwise, `new = previous + alpha × (raw − previous)`.
- The sample window accepts one point per 850 ms at most. It keeps 30 values, not 30 seconds.
- The average uses integer division. The graph holds at most 120 points.
- At an age of 40 s or more, Pulse clears the live state, raw BPM and smoothed BPM.
- The age check alone does not clear the average, history, range or last HRV estimate.
- A change in the connected device identity resets the tracker. A statistics reset clears the stored windows.

A fresh BPM report does not necessarily mean a fresh RR interval.
Pulse does not keep a separate visible age for each source.
An interval-derived value can remain in the tracker when the current packet contains only BPM.

### OSC output

Source: `O:97–124,168–214,247–299`, `R:323–348,405–441`, `src/rules.rs:9–54` and `U:873–949`.

| Path | Value | Important distinction |
| --- | --- | --- |
| Rule `Bpm` | Raw BPM while the link exists and the sample is less than 40 s old | Not the calibrated legacy value |
| Rule `Beat`, label `HR update` | 1 for less than 120 ms after the last live update, else 0 during valid input | A packet event, not an individual heartbeat |
| Rule `Link` | Presence of the connection | A connection can exist without current BPM. |
| Legacy `Connected` and `Enabled` | Tracker live state | Not the Bluetooth connection bit |
| Legacy `Beat` | Live phase below 0.22 of a cycle | A computed pulse, not a measured beat |
| `HeartBeatToggle` | Changes state when the phase completes a cycle | Phase advances by elapsed seconds × raw BPM / 60. |
| `VRCOSC/Heartrate/Value` and `HR` | Rounded calibrated BPM | `cal = clamp(bpm × scale + offset, 0, 255)`. Use the smoothed BPM if above 1. |
| `VRCOSC/Heartrate/Normalised` | `clamp(cal / max(1,norm_max), 0, 1)` | The Nyades counter uses the same value. |
| Classic `HRPercent` | `clamp((cal − min) / max(1,max − min), 0, 1)` | The display label does not guarantee this formula. |
| Classic `floatHR` | `2 × HRPercent − 1` | Signed range from −1 through 1 |

Example: `cal=100`, `norm_max=200`, `min=55`, `max=195`.
The normalized result is 0.5. Classic `HRPercent` is approximately 0.32143.

There are eight contact zones and eight other rule sources.
The latter are BPM, average, battery, HRV, HR update, link, steps and calories.
The rule engine has eight rule slots and a limit of 32 outputs per second.
This limit does not describe the watch sample rate.
Disabling rules alone does not disable legacy packs, custom routes or chat output.
An OSC discovery reply does not confirm delivery of a UDP packet.

## Sensor settings and history

### Write sequence

`ApplySensors` is one user action and six separate requests.
The fields below describe the encoder, not instructions to change a physical watch.
Each request uses `request_ok` and a 4 s timeout. The first error stops the sequence.
Pulse does not undo prior changes. A timeout does not establish whether the last write had an effect.

| Step | PC → D3 | Fields, in order | Client limits |
| ---: | --- | --- | --- |
| 1 | `07/17` | `01:u8 = AUTO_HR` | 0 off, 1 on |
| 2 | `07/16` | `01:u8 = TRUSLEEP` | 0 off, 1 on |
| 3 | `07/24` | `01:u8 = AUTO_SPO2` | 0 off, 1 on |
| 4 | `07/1D` | `01:u8 = HIGH_HR, 02:u8? = high_hr` | Field `02` only if enabled. Clamp to 100–180 BPM. |
| 5 | `07/22` | `01:u8 = LOW_HR, 02:u8? = low_hr` | Field `02` only if enabled. Clamp to 40–70 BPM. |
| 6 | `07/01` | `81 {02:u8=1, 04:u32be=step_goal}` | Clamp to 1000–50000 steps. |

A Boolean field contains one byte. Its value is 0 or 1, not the original PC bit mask.
The step goal container has nine value bytes: three bytes for type and six for the target.
These limits are software limits. They are not medical recommendations.

```text
Local preference ── Apply ──> sent ── reply passes client check ──> accepted by client
                                │                                   │
                                └─ timeout: outcome unknown         └─ no sensor readback here
Any error stops the remaining writes. Prior accepted requests can still have an effect.
```

Source: `U:1140–1213` and `W:2159–2178`.
A local autosave operation must remain distinct from this batch write.
No sensor setting should be inferred from a local file timestamp.

### Reads

The decoder opens the first `81` container. A star identifies repeated child records.

| Pair | Data and interpretation |
|---|---|
| `07/03` | `81 → 83*`. Field `05` gives steps, `06` calories, and `07` distance in meters. The client adds each field across records. Each total has an upper limit of `u32::MAX`. |
| `07/0A` | `81 → 02` gives the record count for the last 86400 seconds. The request has an empty `81`. Fields `03` and `04` are the start and end times in Unix seconds, `u32be`. |
| `07/0B` | Index `81 → 02:u16be`. Pulse reads a maximum of three batches, from `max(0,count−3)` through `count−1`. The sample data is in `81 → 84* → 06`. |

**Bit positions in the sample field.** The first byte is `b1`. Bit 0 has mask `01`. If bit 7 of `b1` is 1, the next byte is `b2`. Otherwise, `b2` is zero and uses no space.

For each set bit from 0 through 4 of `b1`, the decoder skips two bytes. For each set bit from 5 through 6, it skips one byte. Then it examines bits 0 through 7 of `b2` in sequence. Each set bit uses one byte.

| Bit of b2 | Value that Pulse keeps |
|---|---|
| 0 | SpO₂ from 70 through 100 |
| 1 | Resting heart rate from 35 through 140 |
| 2 through 7 | None. The decoder advances one byte per set bit. |

The last valid value of each type replaces the previous value. Example: `80 03 62 3C` contains both masks and the values 98 and 60. Pulse does not identify the skipped fields.

```text
byte 0, b1        b7       b6      b5      b4      b3      b2      b1      b0
                  ext    skip 1  skip 1  skip 2  skip 2  skip 2  skip 2  skip 2
byte 1 if ext     b7       b6      b5      b4      b3      b2      b1      b0
                  ?        ?       ?       ?       ?       ?     rest HR  SpO₂
```

Let `p` be the offset of the first data byte for the second mask.
`p = 1 + ((b1 >> 7) & 1) + 2 × popcount(b1 & 0x1F) + popcount(b1 & 0x60)`.
For an active bit `j` in `b2`, its value offset is `p + popcount(b2 & ((1 << j) − 1))`.
Each such value has width one byte. No byte order conversion is necessary.
Question marks indicate unknown meanings. The code does not establish that these bits are reserved.

If the extension byte is missing, Pulse skips that sample.
If a later value is missing, it stops reading that sample. Earlier values can remain valid.
Different retained metrics can come from different samples or different batches.
A later read without one of the metrics does not clear the previous value.

The count request covers the interval from `max(0,now−86400)` to `now` in Unix seconds.
The start and end inclusion rules on the watch are UNKNOWN.
The client sends `07/03` with `01:Ø` before it reads the count.
It uses a 4 s timeout for each health request.
The worker checks for an update after 120 s. It can also refresh on connection or after **Sync Health**.
The timer records a refresh attempt even when a read fails.
A display of zero steps does not distinguish an empty data set from a missing response.
Source: `P:657–721` and `W:768–830,2073–2076,2159–2163`.

## Alarms and messages

### Alarms

`RefreshAlarms` reads `08/03`. `SaveAlarms` uses `08/01` for the list and then reads `08/03` again. Changes in the editor are local until the user saves them. Container `81` contains repeated `82` records.

| Tag | Field |
|---|---|
| `03` | Index, `u8`. The decoder ignores index 0. The writer numbers the first five entries from 1 in list order. |
| `04` | Enable flag. A nonzero value means enabled. |
| `05` | Hour byte, then minute byte. The format is not BCD. Example: `07 1E` means 07:30. Limits are 23 and 59. |
| `06` | Repeat mask, `u8`. `00` once, `1F` weekdays, `60` weekend, `7F` daily. Other values show as Custom. These presets do not identify each individual day. |
| `07` | Optional UTF-8 name. The writer omits an empty name. It keeps at most 24 Rust `char` values, not 24 bytes. |

For an empty list, Pulse encodes `81 {82 {03:u8=1}}`. No time, mask or name follows. It is not the absence of a request. The write result and the subsequent read are separate. A success message alone does not prove that all values agree.

Source: `src/ui.rs:1215–1282,2647–2660`, `src/proto.rs:529–582`, `src/watch.rs:833–839,2179–2191`.

### Messages

The manual control uses `SendNotification`. It rejects an empty message. For an empty title, the worker uses “Nyades Pulse”. Windows notification forwarding requires `WIN_NOTIFS`. The client checks Windows notifications at intervals of at least 1200 ms.

The client prepares notification support with `02/04` and registers application identifiers with `02/0B`. It does not change the setting for silence when the watch is off the wrist. The normal message route is `02/01`. Pulse permits fragmentation for this message.

| Tag in serialization order | Field |
|---|---|
| `01` | Low 16 bits of the message ID, `u16be` |
| `02`, `03` | Notification type and message flag, one byte each. The normal message flag is `01`. |
| `84 → 8C → 8D*` | Text entries in this order: title, application name, message |
| `11`, `12` | Application package and optional category. Pulse omits an empty category. |
| `15`, `18` | Unix time in seconds, `u32be`. Then an empty field. |
| `19`, `1A` | Text identifier (`str`), then full message ID (`u32be`) |
| `1B`, `32` | Channel name (`str`, `default`), then Unix time in milliseconds (`u64be`) |

Inside each `8D`, tag `0E` identifies the title (3), application (2), or message (1). Tag `0F` gives format 2. Optional tag `10` contains UTF-8 text. The limits are 60, 32, and 360 Rust `char` values, respectively. An empty entry still has a type and format.

The `Silent` preset omits the category. Its name does not guarantee silence. A reply to a notification does not prove that the watch displayed it or that the motor operated. The contact alert path checks the event age before and after preparation.

Source: `src/ui.rs:1002–1029`, `src/proto.rs:762–818,860–922,1028–1034`, `src/watch.rs:754–766,1023–1060,1088–1096,1166–1191,1996–2016,2152–2155`.

### Alarm verification

The client sends `08/03` with `01:Ø`. The response list uses `81 → 82*`.
The 5 s write timeout is separate from the 4 s read timeout.
A failed read can leave the old list in memory.
The user interface can then show the old count in a success message.
A valid test compares the requested index, time, enable flag, repeat mask and name with a new response.
The presets do not establish the meaning of bit 7 in the repeat mask.

### Notification state and call test

| Pair | Direction | Ordered data and effect |
| --- | --- | --- |
| `02/04` | PC → D3 | `81 {02:u8=1, 03:u8=1}`. Preparation timeout 4 s. |
| `02/0B` | PC → D3 | `81 {82* {03:str=package, 04:u8=1}}`. Initial timeout 5 s. Later registration of one package uses 4 s. |
| `02/01` | PC → D3 | Normal message or call state. The text key in field `19` uses the package and decimal ID. |
| `02/02`, `02/03`, `02/05` | D3 → PC | Clear the displayed call state if applicable. These handlers do not map the exact action. |
| `02/06` | PC → D3 | `01:u32be=id`. A call test uses this after the end states. |

The manual message presets use `02=7F` except for SMS (`02`) and email (`0F`).
The normal category is `msg`, or `email` for email. Silent has no category.
The text key format is `0|package|id||0`. This is a string, not a series of numeric fields.
The limits on text count Unicode scalar values. The length fields still count UTF-8 bytes.

The call test uses package `com.android.incallui` and category `call`.
Start has type `01`, flag 1 and extra field `1C:u8=0`.
The stop sequence uses types `0C` and `0D` with flag 0 and one empty text entry.
Pulse then sends `02/06` with the same full ID.
The stop path clears the local state even if the responses fail.
This function does not implement a phone call or a programmable vibration pattern.
Source: `P:805–818,873–961,1028–1034` and `W:440–449,754–766,1088–1096,2119–2143`.

### Contact alert route

```text
Local OSC input → address and zone → threshold → hold → cooldown → event
                                                                      │
Watch reply ← 02/01 message ← expiry check ← notification setup ← availability check
```

The eight zones are head, chest, back, hips, both hands and both feet.
The active address must identify one enabled zone.
Pulse uses `threshold = clamp(percent,25,90)/100`.
A level at or above the threshold can start a contact.
A level at or below half the threshold arms the next contact.
The trigger can select contact, release or both.

The cooldown is global. Pulse limits it to 1000–15000 ms.
Only one notification reservation can be pending.
For a contact, expiry is `start + hold + 350 ms`.
A normal reservation uses `reservation time + 350 ms`.
A different settings generation also invalidates the event.
A suppressed contact does not wait in a queue for the next cooldown interval.

The worker checks the connection, transfer state, model and event age.
It checks the age again after notification setup.
An initial setup can take longer than the event lifetime.
An expired event does not cause a delayed alert.
A local preview does not exercise `02/01`.
Source: `src/contact.rs:11–31,153–171,194–286`, `A:72–85` and `W:1996–2016`.

### Application icon exchange

`34/01` carries a message between application endpoints. It can also carry a battery report.
The outgoing icon message uses `01:u8=2, 02:u16be=seq, 03:str=source, 04:str=destination`.
Fields `05` and `06` identify the source and destination functions. Field `07` contains JSON bytes.
For an incoming message of type 2, the client replies with type 3.
It copies the sequence number, exchanges the source and destination, and adds `08:u32be=0xCF`.

The icon cache uses a 96 × 96 BGRA image.
The hash starts at `0x811C9DC5`. The input is the package in UTF-8, then the BGRA bytes.
For each byte, `h = ((h XOR byte) × 0x01000193) mod 2³²`.
The result is eight lowercase hexadecimal characters. It is not a security check.

| JSON condition | Pulse action |
| --- | --- |
| `msgType=6001, retCode=10000` | Query with `appInfoHash`, `appPkgName` and `appName`. |
| `6001` and `10001`, `10002` or `10003` | Select icon type 1, 2 or 3. Limit width and height independently to 24–192 pixels. |
| `6001` and `10004` or `10005` | Stop the icon exchange. The exact watch state is UNKNOWN. |
| File transfer success | Send `6002` with `10006`, `10007` or `10008` for type 1, 2 or 3. |
| File transfer failure | Send `6002` with `10009` if possible. |
| Incoming `6002` | Stop the reply loop. |

Pulse allows three reply waits of 2800 ms each.
The transfer uses file type 7 and photo encoding option 0.
The file name pattern is `<hash>_<package-without-dots>_<type>.bin`.
The local cache can mark an application as handled without a successful icon transfer.
Source: `P:964–1026` and `W:479–515,1062–1164`.

## Clock and device status

### Local time and units

`01/05` sends the PC time. Pulse checks the reply within 5 s.
The fields are ordered. They are not a formatted local date.

| Tag | Value offset | Width | Representation |
| --- | ---: | ---: | --- |
| `01` | 0 | 4 | Unsigned big-endian seconds since 1970-01-01 00:00:00 UTC |
| `02` | 0 | 1 | Bit 7 is the sign of the truncated hour. Bits 6–0 are the absolute hour count. |
| `02` | 1 | 1 | Minute count: 0, 15, 30 or 45. This is not a quarter-hour count. |

For a UTC offset in seconds, `q = trunc(offset / 900)` and `h = trunc(q / 4)`.
The minute byte is `15 × abs(q − 4h)`.
Truncation is toward zero. Examples: UTC+05:30 → `05 1E`; UTC−03:30 → `83 1E`.
The encoder loses the sign for a negative offset below one hour in magnitude.

The setup reply check has a special case for a clock echo.
It requires the pair `01/05`, exactly three fields and `7F = 00 01 86 A0`.
The four bytes in `01` and the two bytes in `02` must match the request.
The echo is not a later clock reading. No general reply format follows from this exception.

`0C/01` sends `01:str=locale, 02:u8=imperial`. Zero selects metric units.
One selects imperial units. The reply limit is 5 s. Supported locale names depend on the watch.
Source: `P:1097–1103`, `W:801–805,2144–2151`, `D:16–56`.

### Status and location alerts

| Pair | Direction | Fields and action | Limit of the result |
| --- | --- | --- | --- |
| `01/08` | PC → watch → PC | Request `01:empty`. Read integer `01` within 4 s. Limit the displayed value to 100%. | No valid field leaves the battery value unknown. |
| `01/10` | Watch → PC → watch | Ignore a sole success code. Omit requested tags `00,0F`. Return empty `02,04,15`, `08:str="14"`, `11:u32be=1600103320`. Return zero as `u8` for other tags. | These are client constants. Do not identify the PC, watch, OS or APK from them. |
| `0B/01` → `0B/02` | Watch → PC → watch | If Find PC is on and `01` is nonzero, play the PC chime. Reply with `01:u8=2`. | The reply does not show that the user heard a sound. |
| `37/01` | PC → watch | `01:str=hw.unitedevice.finddevice, 02:str=findDevice, 83{84{05:u32be=900100002, 06:u8=action}}`. Action 2 requests start. Action 1 requests stop. | Local send only. No physical ring confirmation. |

A full refresh creates a new connected snapshot.
It starts with a screen size of 408 × 480 pixels.
It can enable notifications. Then it reads health, alarms, watch faces, music and applications.
A failed part does not necessarily fail the refresh.
**Reset stats** operates on PC statistics. It is not a watch reset.
Source: `W:403–424,450–458,768–799,2113–2118`, `P:752–758`.

## Weather

### Sequence

The manual route uses the values in Pulse.
The live route obtains weather data for the configured city.
Automatic mode requires a nonempty city and an active connection.
It records the attempt time before the network request. The next interval is 30 minutes, even after failure.

Each push uses two complete cycles. The second timestamp is the first timestamp plus one second.
This is client behavior, not a proven firmware requirement.

| Step | PC request | Payload | Reply handling |
| ---: | --- | --- | --- |
| 1 | `0F/09` | `01:u8=3` | Check within 4 s. Process incoming data for 1000 ms. |
| 2 | `0F/05` | `01:u8=0` | Check within 4 s. |
| 3 | `0F/02`, `0F/06`, `0F/0A` | `01:empty` in each request | Allow 4 s each. Ignore individual failures. |
| 4 | `0F/01` | Current conditions below | Check within 5 s. |
| 5 | `0F/08` | Forecast below. Fragmentation is enabled. | Check within 6 s. |
| 6 | Between cycles only | No weather request | Process incoming data for 700 ms. |

Pulse answers watch indications `0F/03` and `0F/04` on the same pair with the success result.
A failed mandatory request stops the sequence.
The other requests may already have changed watch data.
Pulse updates the local summary after the second cycle. It does not read the display back.

### Current conditions

The order in the table is the wire order. Units refer to the PC data model.
Signed temperatures use the two's complement representation.

| Tag path | Width or type | Value |
| --- | --- | --- |
| `81/02`, `81/03` | `u8`, `u16be` | Icon, `0x0802` |
| `85/06`, `85/07` | `i8`, `i8` | Low and high temperature in °C |
| `04` | `u16be` | Wind in km/h, at least 1 |
| `08` | UTF-8 | First 40 Unicode scalar values of the city name |
| `09` | `i8` | Current temperature in °C |
| `0A`, `0B` | `u8`, `u16be` | 0, 25 |
| `0C` | `u32be` | Cycle timestamp in Unix seconds |
| `0E`, `0F` | UTF-8, `u8` | `Nyades Pulse`, 2 |
| `10` | `u8` | Relative humidity, at most 100% |
| `11`, `12` | `u32be`, `i32be` | 10, sign-extended current temperature in °C |

The meanings of the numeric constants are UNKNOWN. They do not specify physical measurements.

### Forecast

| Container | Repeated item | Fields in order |
| --- | --- | --- |
| `81` | 24 × `82` | `03:u32be=seconds, 04:u8=icon, 05:i8=temperature, 06:u8=0, 07:u8=2` |
| `90` | 8 × `91` | `12:u32be=seconds, 13:u8=icon, 14:i8=high, 15:i8=low, 1E:u8=5` |

Pulse generates missing rows. For hour index `h`, the time is `floor(now / 3600) × 3600 + h × 3600`.
It adds 2 °C for indices 10 through 16. It subtracts 1 °C for other indices.
These indices are offsets, not local clock hours.
For day index `d`, the time is `now + 86400 × d`.
Pulse repeats the current icon and daily range.

Manual mode starts with empty hourly and daily lists.
It sets low and high to the input temperature minus and plus 3 °C.
The signed 8-bit operations saturate. It sets humidity to 55% and wind to 12 km/h.
These are artificial values, not a weather observation.
Source: `P:1051–1095` and `W:516–519,1193–1237,2063–2072`.

## Music and applications

### PC media controls

The PC media bridge is optional. It is not the Bluetooth audio transport.
With the bridge on, Pulse replies to `25/01` and `25/03` with `7F:u32be=100000`.
For `25/03`, the low byte of `01` selects a Windows media key.

| Value | Windows action |
| --- | --- |
| 1 or 2 | Toggle play and pause. Two equal requests can undo each other. |
| 3 or 4 | Previous or next track, respectively |
| 5 or 6 | Increase or decrease volume, respectively |

Both indications request an immediate update.
Otherwise, the client checks at intervals of at least 3 s.
It sends `25/02` only if the title is not empty and the data changed or the update was forced.
The order is `01:str=artist, 02:str=title, 03:u8=state, 04:u8=100, 05:u8=50`.
Each string has at most 80 Unicode scalar values.
State 3 means playing. Pulse uses 2 for other states.
The last two fields are constants, not measured volume levels.
A successful send does not confirm the remote display.

### Music library

| Pair | PC fields | Result |
| --- | --- | --- |
| `25/04` | Empty tags `01,02,03,04,05` | Page count in `01`, free space indicator in `02`. Wait up to 4 s. |
| `25/05` | `01:u16be=page, 04:u16be=end` | `82{83*{04=ID, 05=title, 06=artist, 07=file name}}`. Wait up to 4 s per page. |
| `25/08` | `01:u8=4, 02:u8=0, 04:u16be=track ID` | Delete request. Check the reply within 6 s. Refresh the list. |
| `25/09` | Response to the watch: `01:u16be=index, 03:str=title, 04:str=artist` | Echo the index from `01`. Limit the strings to 72 and 54 scalar values. |

The reader converts the page count to `u16`. It limits the value to 1–250 with a default of 1.
For the free space estimate, it converts the raw value to `u32`.
Above 16384, it divides by 1024. Otherwise, it uses the raw value.
The display says MB. The protocol unit is UNKNOWN.

The first page is 0. The first end value is 65535.
If a page has exactly two usable rows, the second ID becomes the next end value.
The reader uses the file name if the title is empty. It skips a row if both are empty.
It converts the ID to `u16` with a default of zero. It keeps the first row for each ID.
An empty page or a failed request ends the read. The visible list can be incomplete.

Pulse can send an MP3 directly. Conversion of other supported audio requires FFmpeg.
The conversion target is 44.1 kHz stereo MP3 at 192 kbit/s.
The transfer type is 2. The title source is the file stem. The artist is `Nyades Pulse`.
The watch can request metadata during transfer or after completion.
Pulse waits up to 3500 ms after completion for `25/09`.
A transfer can return success without this request or a matching library row.

### Watch applications

| Pair | Request | Result |
| --- | --- | --- |
| `2A/06` | `01:empty` | Within 4 s, read the first valid `81/82`. Tags `04,05,07,08` give API, OS, width and height. |
| `2A/03` | `01:empty` | Within 4 s, read `81{82*{03=package, 04=version, 06=name}}`. Ignore empty package names. |
| `2A/01` | `01:u8=1, 02:str=package` | Remove the specified package. Check the reply within 8 s. Refresh the list. |

Pulse converts the dimensions to `u16`. Missing dimensions default to 408 and 480.
It accepts the pair only if both values are at least 120.
Do not identify the hardware from these defaults.
Application upload uses file type 6. The client refreshes the list after the transfer.
It does not compare the returned package and version with the intended package and version.
The transfer does not prove installation, compatibility or successful launch.
A Wear Engine layout export creates local data. It does not install a watch application.

Source: `P:591–655,1105–1109`, `W:460–470,888–938,998–1021,1286–1311,2219–2266`,
`src/win.rs:872–906,964–978` and `U:1900–1974,2218–2352`.

## File transfer

### State and responsibility

Pulse sends content in an authorized connection. The watch requests ranges.
A range is not a transport fragment. One range can require many chunks.
One chunk can require many transport fragments. Keep all three counters separate.

```text
Optional gallery write 27/09 or 27/10
    → watch file request 28/01 → PC echo 28/01
File description 28/02 → reply check
    → watch digest request 28/03 → PC digest 28/03
    → watch settings 28/04 → PC acknowledgment 28/04
    → [watch range 28/05 → PC data 28/06 × chunks] × requests
    → watch end 28/07 → PC acknowledgment 28/07
    → optional music metadata 25/09 → refresh → compare target
Alternate end: watch rejection 28/08, cancellation, stall or timeout
```

This is the expected interaction. Pulse dispatches by command ID.
It does not enforce each transition in this order.
The final target comparison is an acceptance check. Most current paths do not perform it.

### File description and control records

| Pair | Origin | Ordered fields or action |
| --- | --- | --- |
| `28/01` | Watch | Gallery request: `01` file name, `02` type and optional `05` bytes. Pulse returns the name, type, optional field and `7F:u32be=100000`. |
| `28/02` | PC | `01:str=name, 02:u32be=byte count, 03:u8=type`. See the extra fields below. Check the reply within 10 s. |
| `28/03` | Watch | The first byte of `01` sets the file ID. The default is 0. Pulse responds with `01:u8=ID, 03:bytes[32]=SHA-256` of all file bytes. |
| `28/04` | Watch | Integer `05` sets the chunk size. Default 200 bytes. Minimum 32 bytes. `09` selects the file data mode. |
| `28/04` | PC | `7F:u32be=100000, 01:u8=ID`. An optional `09` echoes the negotiated file data mode. The authorized session still controls the transfer. |
| `28/05` | Watch | Integer `02` is the absolute offset in bytes. Integer `03` is the requested size in bytes. The decoder uses zero for a missing field. |
| `28/06` | PC | Binary record, not TLV. See the byte table below. |
| `28/07` | Watch | For a decoded TLV, Pulse attempts a success reply with `7F:u32be=100000, 01:u8=ID`. It does not compare the returned digest or verify the final target here. |
| `28/08` | Watch | Reject. Pulse reports the integer from `7F`. Missing field → 0. This default is not an approval. |

| Type, decimal | Use | Additional fields in `28/02` |
| ---: | --- | --- |
| 1 | Watch face binary | `05:str=name, 06:str=version`. Split at the first underscore. If absent, use version `1.0.0`. |
| 2 | Music | Metadata uses `25/09`. |
| 3 | Photo fallback | Use the type from `28/01` if present. The image data is not a PNG stream. |
| 6 | Watch application | No extra field in this builder. |
| 7 | Application icon | `08:str=source package, 09:str=destination package, 0A:empty, 0B:str=source function, 0C:str=destination function` |
| 10 | Video fallback | Use the type from `28/01` if present. |

### Chunk representation

Let `L` be the number of source bytes, `a` the requested offset and `s` the requested size.
Let `u` be the effective chunk size. Pulse calculates `z = min(saturating_add(a, s), L)`.
For `a < z`, the request contains `ceil((z − a) / u)` chunks.
The index `i` starts at zero for **each** range request.
The absolute offset is `p = a + i × u`. The piece size is `n = min(u, z − p)`.

| Offset in `28/06` body | Width, bytes | Field |
| ---: | ---: | --- |
| 0 | 1 | File ID |
| 1 | 1 | `i mod 256`. This value can repeat within one range. |
| 2 | 4 | `p` as `u32be`. Offset zero is the first source byte. |
| 6 | `n` | Exact source bytes in the half-open interval `[p,p+n)` |

The body has `6 + n` bytes before protection and framing.
The implementation casts length and offset to 32 bits. No larger file limit follows from this layout.
An empty or invalid range emits no data. Another request can repeat a previous range.
The end offset measures progress. It does not count distinct received bytes.

### Failure and recovery

| Condition | Client action | Still unknown |
| --- | --- | --- |
| A normal upload has no activity for 20 s. An icon transfer has none for 8 s. | Attempt `28/08` and `28/07` with `0x000186A1`. A visible upload requests a link reset. | Which bytes or list entries remain on the watch. |
| The client cancels a visible upload or stops during the loop. | Stop the chunk loop. Attempt the same two messages. Request a link reset. | Whether the peer received the stop. |
| The loop reaches 180 s for a visible upload or 15 s for an icon. | Request a link reset. Return a timeout. | Watch state after expiry. |
| A chunk send fails. | Return the error. Previously sent records remain possible. | No atomic rollback or automatic resume is established. |
| An end indication arrives. | Attempt the acknowledgment. For music, wait for a metadata request. | Installation, activation and the identity of the installed item. |

The deadlines start after the description reply.
The upload loop counts a `28` packet or `25/09` request as activity.
A 100% reading can occur before the peer sends `28/07`.
Do not retry a list edit or installation only because the display stopped updating.
First compare a fresh list with the intended result.
If active interval reporting was running, the client tries to stop it before transfer.
After the normal return path it sets a 7 s retry delay, unless it resets the connection.
Source: `W:1239–1446,1461–1526,1605–1699`.

## Watch faces

### Installed face list

| Pair | Action | Fields |
| --- | --- | --- |
| `27/02` | List, 6 s | Request `01:u8=1, 02:u8=1`. Parse `81{82*{03=name, 04=version, 05=flags, 10=extension}}`. Ignore empty names. |
| `27/06` | Resolve titles, 6 s | Request `81{82*{03:str=name, 04:str=version, 06:empty}}`. Match reply `03` to the name. Copy nonempty title `06`. |
| `27/03` | Activate or remove, normally 6 s | `01:str=name, 02:str=version, 03:u8=operation`. Value 1 selects activation. Value 2 selects removal. |
| `27/05` | Watch indication | Pulse echoes strings `01` and `02`, then sends `7F:u32be=100000`. It does not queue this packet as a transfer reply. |

The decoder converts flags and extension to `u32`. A missing field gives zero.
The bit table describes client interpretation, not a complete firmware enumeration.

| Bit of flags | Mask | Client interpretation |
| ---: | --- | --- |
| 0 | `0x01` | Active |
| 1 | `0x02` | Factory face. Exclude from replacement. |
| 2 | `0x04` | Required for replacement, but insufficient alone |
| 3 | `0x08` | UNKNOWN. This bit does not block replacement. |
| 4 | `0x10` | Video. Exclude from replacement. |
| 5 | `0x20` | Photo. Exclude from replacement. |
| 6, 7 | `0xC0` | UNKNOWN. Either bit blocks replacement. |
| 8–31 | `0xFFFFFF00` | UNKNOWN. Any set bit blocks replacement. |

```text
eligible = (flags AND 0xFFFFFF00) == 0
       AND (flags AND 0x04) != 0
       AND (flags AND 0xF2) == 0
       AND extension == 0
```

**Replace Slot** finds the first eligible entry after a refresh.
It is not bound to a slot selected by the user. An active face can meet this condition.
The code increments the version, checks `27/03` within 8 s and sends a type 1 file.
It waits 2 s and refreshes the list. It does not compare the returned version with the requested version.
New installation uses a generated name and version `1.0.0`.
This path checks for a name, not the content or active status.
Never infer the firmware rules from a fallback UI message.
Source: `P:424–528`, `W:472–478,841–863,1771–1801,2192–2218`.

### Gallery read and write formats

The photo and video formats are different.
The write record is not a copy of the read record.
The following notation uses one byte for each numeric **write** field unless another width is given.
An integer **read** field uses the general TLV integer decoder.
The list readers convert the capacity and slot numbers to `u8`.

| | Photo | Video |
| --- | --- | --- |
| Read and write pairs | `27/08` and `27/09` | `27/0F` and `27/10` |
| Empty request tags, hex | `01 02 03 04 08 09 0A 0B 11 12 13` | All tags from `01` through `15` inclusive |
| Read limit | 5 s during refresh. 6 s before an edit. | Same |
| Maximum from tag `01` | Default 20. The push path uses at least one slot. | Default 11 |
| Read list | `84{85*{06=index, 07=name, 0C=position, 0E=style, 0F=color, 19=font, 29=size}}` | `83{84*{05=index, 06=MP4, 07=kind, 08=preview, 09=hidden, 10=style, 11=font, 12=size, 13=color, 14=position}}` |
| First item position and style fallback | Top-level `08,09` | Top-level `0A,0B` |
| Wrist switch read | `11` nonzero | `0D` nonzero |
| Widget read | `93{94*{15=corner,16=option}}` | `95{96*{17=corner,18=option}}` |
| File encoding | Top-level `0B` selects [photo format](#photo-format). | MP4 file |
| Save limit | 8 s, fragmentation enabled | 8 s, fragmentation enabled |

The layout reader uses the first item.
If neither item nor top-level value is available, position defaults to 1 and style to 2.
Missing size and font default to 1.
The image row list skips an empty name. The video row list skips an empty MP4 name.

**Photo save, `27/09`.** The top-level order is:

```text
01=count
82={83*{04=index from 0, 05=name:string, 0A=position, 0B=0,
        0C=style, 0D=color:string, 0E="#00000000":string, 29=size,
        15=style, 16=font, 17=position, 1C=0}}
06=position, 07=style, 09=0, 0F=wrist switch, 10=1
91={92*{13=corner, 14=option}}
1C=0
9D={9E{1F=0}, 9E{1F=0}}
```

**Video save, `27/10`.** The top-level order is:

```text
83={84*{05=index from 1, 06=MP4:string, 07=kind, 08=empty string,
        09=hidden, 10=style, 11=font, 12=size, 13=color:string, 14=position}}
01=count, 02=1, 0A=position, 0B=style, 0C=0, 0F=wrist switch
95={96*{17=corner, 18=option}}
```

Both encoders apply the normalized layout to all rows.
The write index depends on the new list order, not the old index.
The video encoder clears the preview field even if the previous list had a value.
Preservation of unrelated and unknown watch fields is not established.

### Layout and widget numbers

Numeric values in this subsection are decimal.
The encoder limits style to 1–10 and font to 1–8.
For an invalid position or size, it uses the first permitted value.

| Style | Position | Size |
| --- | --- | --- |
| 1, 8, 9 | 3 left, 4 right | 1, 2, 3 |
| 3, 4 | 6 top left, 7 top right, 8 bottom left, 9 bottom right | 1, 2, 3 |
| 2, 5, 6 | 1 top, 2 bottom | 1, 2, 3 |
| 7, 10 | 1 top, 2 bottom | 1, 2 |

The color format is a string such as `#FFFFFFFF`.
The normalizer checks the initial `#` and a length of nine bytes.
It does not check every digit. Invalid shape selects `#FFFFFFFF`.

Corner IDs 1, 2, 3 and 4 mean top left, top right, bottom left and bottom right.
For a nonempty widget, `option = 24 × (corner − 1) + base`.
An empty widget always has option 0.
The decoder maps a nonzero option to `((option − 1) mod 24) + 1`.
An unknown base maps to no widget.

| Widget | Base | Top left | Top right | Bottom left | Bottom right |
| --- | ---: | ---: | ---: | ---: | ---: |
| Blood pressure | 1 | 1 | 25 | 49 | 73 |
| Weather | 2 | 2 | 26 | 50 | 74 |
| SpO₂ | 3 | 3 | 27 | 51 | 75 |
| Steps | 5 | 5 | 29 | 53 | 77 |
| Heart rate | 6 | 6 | 30 | 54 | 78 |
| Stress | 7 | 7 | 31 | 55 | 79 |
| Calories | 8 | 8 | 32 | 56 | 80 |
| Standing | 12 | 12 | 36 | 60 | 84 |
| Battery | 15 | 15 | 39 | 63 | 87 |
| Date | 21 | 21 | 45 | 69 | 93 |

A blood pressure widget is a display selection.
It does not give Pulse a blood pressure measurement, history reader or device control.
Source: `P:1198–1245,1281–1588` and `W:864–886`.

### Edit semantics and partial changes

| Action | Target and operation | Main risk |
| --- | --- | --- |
| Push photo | Append a generated photo name. To make room, drop the first row until the new list fits. | This changes the proposed list before the file upload. The user does not select the removed row. |
| Push video | Remove the last custom row while full. Stop if none remains and the list is still full. Insert the new file at index 1. Hide presets. | Order and preset visibility can change. |
| Apply layout | Read the list. Refuse an empty list. Rewrite the list with one layout. | Earlier per-item differences can disappear. |
| Delete photo | Exclude matching names. Refuse an empty result. | A missing target need not cause an error. |
| Delete video | Exclude matching custom files. Show presets only when no custom video remains. | The preset rule also changes visibility. |
| Reorder | Move a photo by one list position. Move a video between adjacent **custom** positions. | No write at the boundary. A repeated move after a timeout can move twice. |
| Show or hide presets | Change the hidden flag for preset rows. | The write still contains the entire video list. |

Pulse identifies a preset video by the `A100_` file name prefix.
Kind 1 denotes a preset. Kind 2 denotes a custom video.
These are client rules. They do not prove file ownership or the firmware's internal storage policy.

A photo or video push writes the new list **before** it waits up to 10 s for `28/01`.
The returned name and type become the transfer target.
A later failure can leave a partially changed list. There is no verified rollback.
After transfer, Pulse waits 550 ms for a photo or 650 ms for a video.
It can send `27/03` for the first matching face.
The push paths ignore this activation result. An “activated” message is not evidence that the face became active.
A valid confirmation requires a fresh list, the expected entry, the expected order and the active flag.
Source: `W:1461–1770` and `U:1513–1578,1981–2211`.

## Photo format

The gallery encoder consumes pixels in the input order.
Each source pixel has four bytes: blue, green, red and alpha.
The caller supplies `width × height` pixels. The function itself does not reject a short input.
Validate the source byte count before encoding.

| File offset | Width, bytes | Field |
| ---: | ---: | --- |
| 0 | 4 | Magic bytes from the table below |
| 4 | 2 | Width, `u16le` in pixels |
| 6 | 2 | Height, `u16le` in pixels |
| 8 | Variable | Run-length encoded pixels. No separate row delimiter. |

| Option | Magic | Escape | Pixel representation | Count |
| --- | --- | --- | --- | --- |
| 0 | `45 23 88 88` | `89 67 45 23` | BGRA, unchanged | `u32le` |
| 1 or other fallback | `45 23 88 08` | `89 67 45` | BGR, premultiplied | `u24le` |
| 2 | `45 23 65 F5` | `89 67` | RGB565, premultiplied, `u16le` | `u16le` |

For the last two formats, each channel is `floor(channel × alpha / 255)`.
For RGB565, store the high five red bits in bits 15–11.
Store the high six green bits in bits 10–5. Store the high five blue bits in bits 4–0.

```text
RGB565 value, before little-endian byte order:
bit   15             11 10                5 4                0
      [ R7 R6 R5 R4 R3 ][ G7 G6 G5 G4 G3 G2 ][ B7 B6 B5 B4 B3 ]
```

Let `b` be the encoded pixel size in bytes.
The maximum run count is `2^(8b) − 1`.
For four or more equal pixels, write the escape, one pixel and the count.
Use the same form for a pixel equal to the escape, including a single pixel.
For other runs of one to three pixels, write the literal pixels.
A run record has `3b` bytes. The count includes the stored pixel.
Count equal **encoded** pixels, not original BGRA values.
See [Photo and transfer vectors](#photo-and-transfer-vectors).
Source: `P:1594–1652`, `W:1461–1512`.

## Bluetooth Heart Rate Service

**This is a different interface.** H1 lists heart rate broadcasting for the D3 family.
H3 describes the Huawei broadcast setting.
Neither source specifies the Bluetooth identifiers on the connected watch.
Pulse at the specified revision uses RFCOMM and `19/03` or `19/05`.
It does not use a Bluetooth Low Energy Heart Rate Service (HRS) receiver.

A separate HRS implementation would need evidence for service `0x180D`, characteristic `0x2A37`,
the Notify property and the client configuration descriptor `0x2902`.
A Bluetooth Classic connection does not establish these properties.
A service name alone does not establish receipt of measurements.

### Standard measurement layout, not the Pulse vendor packet

Offsets start at the first byte of the characteristic value.
All multibyte fields in this subsection are little-endian.
Let `h = 1 + bit0` and `e = 2 × bit3` in the flags byte.

| Offset | Width, bytes | Field |
| --- | --- | --- |
| 0 | 1 | Flags |
| 1 | `h` | Unsigned heart rate in BPM |
| `1+h` | `e` | Energy expended, `u16le` in kJ if bit 3 is 1 |
| `1+h+e` | 2 per value | RR intervals if bit 4 is 1. Each `u16le` unit is 1/1024 s. |

| Bit | Meaning |
| ---: | --- |
| 0 | 0 = 8-bit rate. 1 = 16-bit rate. |
| 1 | Sensor contact detected when 1. Interpret only when bit 2 is 1. |
| 2 | Sensor contact feature supported when 1. |
| 3 | Energy value present when 1. |
| 4 | One or more RR values present when 1. |
| 5–7 | Reserved for future use. Do not assign vendor meanings. |

For a value of length `n`, let `r = n − 1 − h − e`.
An RR list needs positive even `r`. The number of intervals is `r / 2`.
Without this list the defined fields consume all bytes.
For example, `16 4B 00 04 00 03` gives contact detected, 75 BPM, 1024 ticks and 768 ticks.
These are two intervals of 1000 ms and 750 ms. It is an artificial layout example.
Do not apply the Pulse millisecond decoder to these ticks.
The characteristic has no measurement timestamp.
The server selects the notification interval. A notification can contain several intervals.

STD sources: [Assigned Numbers, ``3.4, 3.7, 3.8](https://www.bluetooth.com/wp-content/uploads/Files/Specification/HTML/Assigned_Numbers/out/en/index-en.html),
[Heart Rate Service 1.0, ``3.1–3.4](https://www.bluetooth.com/wp-content/uploads/Files/Specification/HTML/HRS_v1.0/out/en/index-en.html),
[Heart Rate Profile 1.0, ``4.3–4.4](https://www.bluetooth.com/wp-content/uploads/Files/Specification/HTML/HRP_v1.0/out/en/index-en.html)
and [Bluetooth SIG, Personal Health Devices Transcoding, RR interval units](https://www.bluetooth.com/wp-content/uploads/2019/03/PHD_Transcoding_WP_v16.pdf#page=25).

## Offline test vectors

The [encoder test report](evidence/pulse-d3-encoder-checks.md) covers the 46 explicit service flags and the 173 command flag positions.
It also covers six sensor write profiles and a simulated failure at each of the six write positions.
The frame and file tests below use separate fixtures.

**Test scope:** The test used only the pure Rust functions in `src/proto.rs:6,18–291,529–561,657–746`. Git blob: `2dbd995658c9295ae052b980abdbad5f167e6006`. The test did not start Pulse or use Bluetooth. These examples put synthetic application values directly in a frame for parser tests. They do not include the protection layer.

Each line below is one independent frame. The first six frames represent incoming data. The test joined the frames, then supplied three bytes at a time to `PacketParser::feed`. The result was six packets in the original order.

```text
5A 00 06 00 01 08 01 01 49 B0 E4
5A 00 0A 00 19 03 81 05 82 03 03 01 48 98 29
5A 00 0E 00 19 05 82 09 83 07 04 02 03 20 05 01 50 2F 04
5A 00 19 00 07 03 81 14 83 12 05 04 00 00 13 88 06 04 00 00 00 7B 07 04 00 00 07 D0 D4 7D
5A 00 0D 00 07 0B 81 08 84 06 06 04 80 03 62 3C AA 01
5A 00 19 00 08 03 81 14 82 12 03 01 01 04 01 01 05 02 07 1E 06 01 1F 07 03 4C 61 62 74 A7
```

| Line | Pair | Expected result |
|---:|---|---|
| 1 | `01/08` | Battery field 73 |
| 2 | `19/03` | 72 BPM |
| 3 | `19/05` | RR 800 ms, SQI 80 |
| 4 | `07/03` | 5000 steps, 123 calories, 2000 m |
| 5 | `07/0B` | SpO₂ 98, resting heart rate 60 |
| 6 | `08/03` | Alarm 1, enabled, 07:30, weekdays, name “Lab” |

**Fragment test.** The artificial pair `E0/E1` has no assigned function in this test. The body is `11 81 00` followed by the 128 consecutive bytes `00` through `7F`. Thus `N=131`. At `S=64` the three frames contain 64, 64, and 26 bytes. The parser returned one packet with the original TLV.

```text
5A 00 3B 01 00 E0 E1 11 81 00 00 01 02 03 04 05 06 07 08 09 0A 0B 0C 0D 0E 0F 10 11 12 13 14 15 16 17 18 19 1A 1B 1C 1D 1E 1F 20 21 22 23 24 25 26 27 28 29 2A 2B 2C 2D 2E 2F 30 31 32 33 3F 20
5A 00 3B 02 01 34 35 36 37 38 39 3A 3B 3C 3D 3E 3F 40 41 42 43 44 45 46 47 48 49 4A 4B 4C 4D 4E 4F 50 51 52 53 54 55 56 57 58 59 5A 5B 5C 5D 5E 5F 60 61 62 63 64 65 66 67 68 69 6A 6B 6C 0D F6
5A 00 15 03 02 6D 6E 6F 70 71 72 73 74 75 76 77 78 79 7A 7B 7C 7D 7E 7F 97 AB
```

**Independent checks:** Python `binascii.crc_hqx(data,0)` and the length calculation agreed for all nine frames. The Rust test also checked seven length encodings, one UTF-8 example, and six fragment boundaries. The parser rejected a frame with an incorrect CRC.

**Not verified on hardware:** This test does not establish firmware coverage, delivery times, individual alarm day bits, or physical effects. The comment at `src/proto.rs:872` refers to an earlier notification test with firmware `7.0.0.109` and a specific watch setting. That comment does not verify the current version on a device.

### Photo and transfer vectors

**TEST.** Rust 1.98.1 compiled the photo encoder from `P:1594–1652`.
The mock used the exact range body at `W:1405–1420`.
The watch source blob was `17c2192d1ba7e358f47564518a2b4dfe8c5b6bda`.
The harness supplied numeric fields, a cancellation flag and an in-memory sink for `send_raw`.
It did not run the transport, session, application, or UI.

For each photo, repeat the input BGRA pixel to fill the stated size.
Compare every output byte, including the header. All eight comparisons passed.

| Option | Size | Input BGRA | Expected file bytes |
| ---: | --- | --- | --- |
| 0 | 3 × 1 | `11 22 33 FF` | `45 23 88 88 03 00 01 00 11 22 33 FF 11 22 33 FF 11 22 33 FF` |
| 1 | 4 × 1 | `20 40 80 80` | `45 23 88 08 04 00 01 00 89 67 45 10 20 40 04 00 00` |
| 2 | 1 × 1 | `00 00 FF FF` | `45 23 65 F5 01 00 01 00 00 F8` |
| 1 | 1 × 1 | `89 67 45 FF` | `45 23 88 08 01 00 01 00 89 67 45 89 67 45 01 00 00` |
| 2 | 256 × 256 | `FF 00 00 FF` | `45 23 65 F5 00 01 00 01 89 67 1F 00 FF FF 1F 00` |
| 0 | 1 × 1 | `89 67 45 23` | `45 23 88 88 01 00 01 00 89 67 45 23 89 67 45 23 01 00 00 00` |
| 2 | 1 × 1 | `48 F0 60 FF` | `45 23 65 F5 01 00 01 00 89 67 89 67 01 00` |
| 3 | 1 × 1 | `80 22 FF 00` | `45 23 88 08 01 00 01 00 00 00 00` |

For the range tests, use file ID `2A`, chunk size 32 and 80 source bytes `00` through `4F`.
The mock checked the pair `28/06` and both the protection and fragmentation flags.
All eight cases passed. The numbers in the two input columns are decimal.

| Offset | Size | Condition | Captured result |
| ---: | ---: | --- | --- |
| 5 | 38 | Normal | Two records. See below. |
| 37 | 6 | Overlap with prior request | Index returns to 0. Header `2A 00 00 00 00 25`. Same last six data bytes. |
| 79 | `2^64 − 1` | Saturation on the 64-bit test host | One record: `2A 00 00 00 00 4F 4F` |
| 82 | 1 | Beyond file | No records |
| 0 | 31 | Cancellation set before first chunk | No records |
| 1 | 0 | Empty request | No records |
| 0 | 8193 | Replace input with 8193 copies of `07`. | 257 records. Last record `2A 00 00 00 20 00 07`. Index wraps. |
| 5 | 38 | Mock rejects the second write. | One record remains. The function returns an error. |

The first case gives the following two application bodies:

```text
2A 00 00 00 00 05 05 06 07 08 09 0A 0B 0C 0D 0E 0F 10 11 12 13 14 15 16 17 18 19 1A 1B 1C 1D 1E 1F 20 21 22 23 24
2A 01 00 00 00 25 25 26 27 28 29 2A
```

The first byte after the offset can equal the last offset byte in this test.
It is still file content. It is not a second index.
The fixture does not test a negotiated chunk size, a real file transfer, or a displayed image.

## Limits and acceptance tests

A local edit, a request, a reply and an observed effect are different events.
Keep an independent result for each requested change.
Do not report a saved preference as a watch setting.

| Result | Minimum evidence | What to do next |
| --- | --- | --- |
| LOCAL | The client has a new preference. | Verify persistence separately. Do not tell the user that the watch changed. |
| SENT | The local transport accepted the data. | Wait for the expected reply or event. |
| REPLIED | The expected pair passed the appropriate reply check. | Record whether a result field was present. |
| READ BACK | A new, independent read returned the requested target and value. | Compare the version, order or identity when relevant. |
| OBSERVED | The intended effect occurred on the specified device. | Record only the outcome and the required nonpersonal conditions. |
| PARTIAL | Some operations finished before another failed. | Identify the last successful operation. Check any uncertain state before retry. |
| UNKNOWN | There is no reliable observation. | Do not convert a timeout, default value or old snapshot to success. |

This table defines a verification policy. It is not an implemented Pulse state machine.
The [pair index](evidence/pulse-d3-pairs.md) separates requests, events and reply classes.
The [Android audit](huawei-health-17.0.10.300-audit.md) separates Android evidence from Pulse code.

### Checks for future changes

1. Give each test an artificial input, a known initial state and an expected output.
2. Check exact tag order, number of bytes and nested lengths.
3. Inject a failure at each write in a compound operation.
4. Check for an unintended second request after the failure.
5. Check the user message against the strongest available evidence.
6. Mark the device result UNKNOWN if only a mock ran.

| Operation | Necessary check before a repeat | Why |
| --- | --- | --- |
| Sensor settings | Compare each available setting. Identify the first failed field. | An earlier setting can remain changed. Daily HR has no verified getter in this code. |
| Alarms | Compare the full set, including names, enabled flags and repeat modes. | Rewriting a partial list can change unrelated alarms. |
| Media keys and alerts | Do not repeat without an explicit user action. | A second toggle can undo the first. A second alert can interrupt the user. |
| Weather | Check the last complete generation and its time. | The client already sends two cycles. |
| Gallery and watch faces | Compare stable targets, capacity, order, version and visibility. | Indexes can change. List and file writes are separate. |
| App or music file | Compare a fresh list with the intended package or track. | The last byte sent does not prove installation. |
| Heart rate output | Observe the local receiver separately from the input path. | Disabling an OSC route does not stop sampling on the watch. |

Do not send unknown command IDs to test for support.
A new connection can set the clock. A refresh can enable notifications.
Neither is a passive hardware test.
A device test needs explicit scope, a target, an expected effect and a recovery plan.
Do not include account data, health values, message content or raw device packets in a report.
