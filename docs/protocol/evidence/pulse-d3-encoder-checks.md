# Offline tests of field values and command lists

Source: Pulse `c8fc4276c28ef4d20350a5e0805da26d6fb6685e`. All values in this section are artificial. The test did not use a watch, an application profile, or a connection. It did not send a command.

One Rust test program used the original functions from this revision. It used the original TLV encoder and decoder in `src/proto.rs:30–145`. A recorder replaced `request_ok` for the sensor test. The recorder had no transport. Only the name selection part of the media control function ran. No keyboard function ran.

The tables give the expected results. The actual results matched these values. These tests describe Pulse. They do not specify which values a watch accepts.

## Service and command lists

Source: `src/watch/d3.rs:117–241`, `service_request`, `supported_services`, `command_request`, `command_support`.

| Artificial input | Expected and observed result |
|---|---|
| No service flags | Only service `01`. Pulse adds this service. |
| One active position at a time in the service response | 46 of 46 positions selected the entry at index + 1 in the table. Extra positions had no effect. |
| Bytes `02 01 00 FF 01` in the first eligible field, then a second field with three `01` bytes | Services `01 03 06`. The second field had no effect. |
| All 47 service IDs as input to the local request builder | 34 lists. Pulse omitted services with no list. |
| One `01` in each command position in turn, `02` elsewhere and an extra `01` at the end | 173 of 173 positions selected exactly one pair from the source table. No extra pair appeared. |
| The same flag twice for one service | One pair, not two. |
| A service in the parent and a flag only in a child with no service | No pair. The child has a separate service variable. |

A position contains a byte. It is not a packed bit. These tests check the index calculation against the source lists. They do not validate the lists against firmware.

## Sensor settings: success and partial failure

The recorder used the body of `WatchCmd::ApplySensors` from `src/watch.rs:2166–2177`.
The flags came from `src/config.rs:300–333`. Input types came from `src/watch/api.rs:200–205`.

Each normal case recorded six calls for service `07`. The command order was `17, 16, 24, 1D, 22, 01`. Each call specified a timeout of 4 seconds and no slicing. An absent threshold means that tag `02` was not present. The goal used a 4-byte value.

| Local flag mask (hex) | Input: high, low, goal (decimal) | Expected and observed values |
|---|---|---|
| `01F0` | 255, 255, 99999 | 180, 70, 50000 |
| `01F0` | 0, 0, 0 | 100, 40, 1000 |
| `01F0` | 153, 51, 7777 | 153, 51, 7777 |
| `0000` | 100, 40, 1234 | absent, absent, 1234 |
| `00A0` | 143, 65, 1234 | 143, absent, 1234 |
| `0150` | 155, 47, 3456 | absent, 47, 3456 |

The six normal cases recorded 36 calls. Six other cases used mask `01F0` and values 150, 60 and 9200. The recorder returned an error at each position from 1 to 6 in separate cases. The six cases recorded 1, 2, 3, 4, 5 and 6 calls, respectively. All six returned the error. For example, an error at `07/24` stopped the sequence after the third call.

No case recorded a retry or a reversal of an earlier request. A partial failure does not establish the final settings on the watch. The recorder did not test a real timeout, a status code, or a device response.

## Alarm and time fields

Source: `src/proto.rs:529–582`, `build_alarms_tlv`, `parse_alarms`; `src/proto.rs:1097–1103`, `build_time_sync`.

| Alarm input | Expected and observed result |
|---|---|
| One enabled entry, index 9, time 07:30, repeat 31, no name | 17 bytes. Index 1. The time bytes were `07 1E`. |
| Empty list | 7 bytes. The local decoder read one disabled entry at index 1. This is not proof of deletion. |
| Six entries, index 9, time 99:99, repeat 255, name with 25 copies of U+754C | Five entries at indices 1 to 5. Time 23:59. Repeat 255. Each name had 24 Unicode scalar values or 72 UTF-8 bytes. |

The time tests used the fixed value `0x01020304`. The first field contained `01 02 03 04`. All nine offsets matched the following values in tag `02`.

| Offset in seconds (decimal) | Expected and observed bytes (hex) |
|---:|---|
| 0 | `00 00` |
| 19800 | `05 1E` |
| -12600 | `83 1E` |
| 20700 | `05 2D` |
| -20700 | `85 2D` |
| 1800 | `00 1E` |
| -1800 | `00 1E` |
| -899 | `00 00` |
| -2699 | `00 1E` |

The encoder discards fractions of 900 seconds. It gets the sign from the whole hours. It cannot distinguish −00:30 from +00:30 in this representation.

## Other field tests

The line references below refer to `src/proto.rs` unless the table specifies a different file.

| Function and source | Artificial input | Expected and observed result |
|---|---|---|
| `normalized`, `build_gallery_save`, `build_video_save` (1279–1350, 1467–1504, 1558–1588) | Style 7, font 9, size 3, position 9, color `notcolor`. Two photos at indices 9 and 8. Two videos at indices 9 and 7. | Layout 7, 8, 1, 1 and color `#FFFFFFFF`. Photo indices 0 and 1. Video indices 1 and 2. Each video had an empty image name in tag `08`. |
| `option_for_container`, `from_option`, `parse_corner_widgets` (1201–1246, 1388–1404) | 11 widget choices and 4 corners | 44 of 44 mappings matched. The default corner options were 6, 39, 53 and 74 in both lists. |
| `parse_gallery_photos`, `parse_video_layout` (1360–1385, 1435–1462) | The two save objects above, not actual read replies. Wrist switch on. | No photo entries. The video decoder read the switch as off. The read and save fields differ. Do not use a save object as a read reply. |
| `build_music_info`, `parse_music` (1105–1109, 591–611) | Artist length 81, title length 82. Playing and paused. Three records: title, file name only, neither. | Each text field kept 80 scalar values. State 3 or 2. Two records remained. The file name replaced the missing title. |
| `src/win.rs:965–972`, selection expression only | Codes 0 to 7 | Unknown, Play/Pause, Play/Pause, Previous, Next, Vol +, Vol -, Unknown. No playback test. |
| `build_notification_spec` (873–900) | ID `0x12345`. Title, trimmed name and body lengths 61, 33 and 361. Seconds `0x100000123`. Milliseconds `0x100000456`. | ID `2345` in tag `01` and full ID in tag `1A`. Text lengths 60, 32 and 360. Tag `15` kept the low 32 bits. Tag `32` kept all bits. |
| `build_notification`, `build_app_switches` (903–922, 1028–1034) | Ten styles, blank name, empty title and body. Two artificial application names. | The label replaced the blank name in 10 of 10 styles. Only Silent omitted the category. The switch list contained two entries. |
| `p2p_icon_hash`, `build_p2p_icon_packet`, JSON builders, file name and result mapping (963–1026) | Package `test.app`, bytes `01 02 03 FF`, sequence `1234` (hex). Request codes 10001, 10002, 10003 and 0. | Hash `a7a4947d`. Both JSON objects (6001, 6002) matched. File suffix numbers 1, 2, 3 and 2. Result codes 10006, 10007, 10008 and 10007. The last case tests the helper default, not an accepted request. |
| `build_weather_current_live`, `build_weather_forecast_live` (1036–1095) | Temperature −4, wind 0, humidity 150, time 3661, empty forecast | Temperature fields `FC` and `FFFFFFFC`. Wind 1. Humidity 100. Pulse generated 24 hourly and 8 daily entries. These entries are not observations. |

[Protocol reference](../huawei-watch-d3.md) | [Android package audit](../huawei-health-17.0.10.300-audit.md)
