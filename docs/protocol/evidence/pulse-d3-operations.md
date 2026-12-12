# Pulse application operations: input, target and completion

[Protocol reference](../huawei-watch-d3.md) · [Pair index](pulse-d3-pairs.md) · [Offline tests](pulse-d3-encoder-checks.md)

This index starts with a user action, not with a packet.
It covers all 39 variants of [WatchCmd at c8fc4276](https://github.com/N1ades/nyades-pulse/blob/c8fc4276c28ef4d20350a5e0805da26d6fb6685e/src/watch/api.rs#L170-L247).
An operation can use several pairs, one pair, or no pair.
Background events also exist outside this list.
No row records a test on a physical watch.

**References:** U = `src/ui.rs`, H = `src/ui/home.rs`, A = `src/ui/account.rs`,
R = `src/runtime.rs`, P = `src/app.rs`, W = `src/watch.rs`.
The source column gives an example origin and the worker branch.
The last column describes a verification target. It is not necessarily implemented.
A local action can trigger a later remote action.

## Connection and preferences

| Operation | Source | Current effect | Completion evidence to require |
| --- | --- | --- | --- |
| `Connect` | H:583 → W:1967 | Request a connection. Setup can set the clock and start a live report. | Established application link. Keep measurement freshness separate. |
| `Disconnect` | H:594 → W:1953 | Disable automatic reconnection for this run. Attempt stream closure. Close RFCOMM. | Link closed. No claim that all sensors stopped. |
| `PairWatch` | H:668 → W:1972 | Explicit pairing flow. This is not a read test. | A confirmed device association and application link are separate results. |
| `RefreshAll` | U:993 → W:2109 | Replace the snapshot and request several categories. Can enable notifications. | Separate time and outcome for each category. |
| `SetWatchPrefs` | R:261 → W:1907 | Change worker flags and city. Reevaluate the live stream, media and Windows notification settings. | Local state, storage and actual sensor writes must have separate results. |
| `SaveAccountId` | A:84 → W:1923 | Local preference change only. | Local save outcome, not proof of watch acceptance. |
| `ClearAccountId` | A:56 → W:1923 | Local preference change only. | Local removal only. Do not equate this with forgetting a session. |
| `ForgetSession` | A:123 → W:1936 | Separate local session operation. No account procedure is documented here. | Local operation status. No claim that a watch or Windows registration changed. |

## Notifications, alerts and clock

| Operation | Source | Current effect | Completion evidence to require |
| --- | --- | --- | --- |
| `FindWatch` | H:591 → W:2113 | Start or stop request `37/01`. A local flag changes after send. | A separate observation of sound or stop. |
| `CallVibrate` | U:1041 → W:2119 | Send a test call state or stop it. Not a phone call. | Keep command status separate from physical vibration. |
| `SendNotification` | U:1027 → W:2152 | Prepare notification support. Deliver a message through `02/01`. | Message status and actual display are separate results. |
| `VrchatTouch` | R:289–317 → W:70,1996 | Route a current contact event to a watch notification. The local preview is a different path. | Compare the expected zone and expiry with the simulated notification. |
| `SyncTime` | H:584 → W:2144 | Change clock and zone with `01/05`. | Compare the requested time and zone with an independent reading. |
| `SetLanguage` | U:1112 → W:2148 | Change locale and unit flag with `0C/01`. | Check both fields, not just the language. |
| `PushWeather` | U:1068 → W:2156 | Push a manual summary with generated forecast data. | Label generated values. Differentiate completion of each cycle. |
| `FetchLiveWeather` | U:1056 → W:2157 | Fetch city data and send weather cycles. | Distinguish network, encoding, watch reply and display failures. |

## Health and alarms

| Operation | Source | Current effect | Completion evidence to require |
| --- | --- | --- | --- |
| `SyncHealth` | U:1161 → W:2159 | Read totals and selected recent data, not the daily HR switch. | Show the last successful read time for each value. |
| `ApplySensors` | U:1207 → W:2165 | Write six separate settings in order. | Report the first failure, all previous replies and each unknown value. |
| `RefreshAlarms` | U:1221 → W:2179 | Read `08/03`. A failed read can leave an earlier list. | Fresh data or an explicit stale indication. |
| `SaveAlarms` | U:1225 → W:2185 | Renumber and save the list with `08/01`. Request `08/03`. | Compare the read result to all expected records, not only the count. |

## Screen Studio and watch faces

| Operation | Source | Current effect | Completion evidence to require |
| --- | --- | --- | --- |
| `RefreshFaces` | U:2013 → W:2192 | Refresh installed names, photos and videos. | Separate status for all lists. |
| `ActivateFace` | U:2191 → W:2198 | Request activation for a name and version. | Verify the active flag for that entry. |
| `DeleteFace` | U:2198 → W:2204 | Request removal by name and version. | Verify absence using a new complete list. |
| `PushStudioPhoto` | U:1524 → W:2210 | Save the proposed list before upload. A full list can drop the first row. | Confirm any replacement target before the write. Verify list, file and active face separately. |
| `PushStudioVideo` | U:1531 → W:2211 | Insert first, hide presets and remove a last custom entry if necessary. | Show the exact change before saving. Verify order and visibility. |
| `ApplyStudioLayout` | U:1543 → W:2212 | Rewrite the selected photo or video list with a common layout. | Compare all four corners, position, style, wrist flag, color and font. |
| `DeleteGalleryPhoto` | U:2073 → W:2213 | Remove matching names from the proposed list. Refuse an empty result. | Check the difference, including unchanged rows. |
| `ReorderGalleryPhoto` | U:2067 → W:2214 | Move one position. No write at the boundary. | Verify the new index before another move. |
| `DeleteGalleryVideo` | U:2105 → W:2215 | Remove a matching custom entry. Recalculate preset visibility. | Compare all rows and visibility flags. |
| `ReorderGalleryVideo` | U:2099 → W:2216 | Exchange adjacent custom positions. | Compare custom order, not a numeric slot alone. |
| `TogglePresetVideos` | U:2020 → W:2217 | Change the hidden flags of presets and rewrite the video list. | Confirm the intended flag on every preset. |
| `InstallHwt` | U:2207 → W:2218 | Upload a new face or use the first eligible replacement. | Require a stable user-approved target. Verify name, version and content. |

## Music, applications and transfer control

| Operation | Source | Current effect | Completion evidence to require |
| --- | --- | --- | --- |
| `RefreshMusic` | U:2269 → W:2219 | Request capacity and paged track data. | Distinguish an empty list from an interrupted read. |
| `UploadMusic` | P:626 → W:2225 | Prepare audio, upload and refresh tracks. | Compare the new track and its metadata. |
| `DeleteMusic` | U:2308 → W:2241 | Remove by numeric track ID. | Verify that ID against a complete new list. |
| `RefreshApps` | U:2320 → W:2247 | Request platform information and installed packages. | Mark fallback dimensions as estimates. |
| `InstallApp` | P:631 → W:2253 | Send the selected watch application file and refresh the list. | Compare package and version. Do not infer successful launch. |
| `DeleteApp` | U:2347 → W:2262 | Remove a named package. | Verify that the package is absent from a complete new list. |
| `CancelTransfer` | U:849 → W:79,1993,2158 | Request cancellation. Active and idle paths differ. | Check whether a list edit preceded cancellation. Do not imply rollback. |

## Events outside the operation list

The worker also handles unsolicited packets and timed tasks.
Examples are live BPM reports, interval reports, Find PC, media keys, weather updates and notification polling.
See [decoder selection](../huawei-watch-d3.md#decoder-selection-and-supported-functions) and
[transfer failure handling](../huawei-watch-d3.md#failure-and-recovery).
A count of 39 application operations is not a count of the available watch commands.
