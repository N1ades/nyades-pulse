# WATCH D3: Pulse command and event index

Scope: [Pulse at c8fc4276](https://github.com/N1ades/nyades-pulse/commit/c8fc4276c28ef4d20350a5e0805da26d6fb6685e). This audit uses the source files, not a connection to a watch.

The file [pulse-d3-pairs.csv](pulse-d3-pairs.csv) has **210 distinct pairs**. Import `pair_hex` as text. It has one row for each pair in the two sets combined. A pair is a service ID and a command ID. One pair can have several functions. A service list is not a list of supported actions.

- The source contains 53 direct pairs, 11 additional incoming pairs and 8 selected setup pairs. The clock pair occurs twice. Thus the client set has 71 pairs.
- The query lists contain 173 distinct pairs. Of these, 34 also have a mapped client path. The other 139 have no such path in this scope.
- The client uses another 37 pairs outside the lists. The union is `173 + 71 − 34 = 210`.
- This review tested **0 of 71** mapped pairs on a physical watch. The number of pairs that a particular firmware version supports is UNKNOWN.

The following table shows only services with a mapped path. Counts are decimal. The complete CSV also includes the other query candidates.

| SID | Mapped | Listed | Both | Mapped only | Listed only |
|---|---:|---:|---:|---:|---:|
| `01` | 9 | 30 | 6 | 3 | 24 |
| `02` | 7 | 6 | 4 | 3 | 2 |
| `07` | 9 | 27 | 8 | 1 | 19 |
| `08` | 2 | 3 | 2 | 0 | 1 |
| `0B` | 2 | 2 | 1 | 1 | 1 |
| `0C` | 1 | 1 | 1 | 0 | 0 |
| `0F` | 9 | 9 | 6 | 3 | 3 |
| `19` | 3 | 2 | 1 | 2 | 1 |
| `25` | 7 | 3 | 2 | 5 | 1 |
| `26` | 1 | 2 | 0 | 1 | 2 |
| `27` | 8 | 2 | 0 | 8 | 2 |
| `28` | 8 | 0 | 0 | 8 | 0 |
| `2A` | 3 | 2 | 2 | 1 | 0 |
| `34` | 1 | 1 | 1 | 0 | 0 |
| `37` | 1 | 0 | 0 | 1 | 0 |

There are 36 distinct service IDs in the CSV. Of 15 mapped services, 13 have a query list.
Services 28 and 37 (hexadecimal) are not in the service discovery array.
The 13 services with no query list have no rows in this index.
The union of the service array and the mapped services has 49 IDs.
This is not a count of the services in a watch.

The two sets must stay separate. For example, `19/03` and `19/05` are incoming reports. Neither occurs in the command list. The code checks the flag for `26/02` but uses `26/01`. A flag check alone is not an implementation of `26/02`. The file transfer handler uses specific commands for `28`. The general queue for that service does not identify more commands.

**CSV key.** `A` means a literal service and command pair in the application worker. `B` means another explicit incoming case. `C` means a selected setup query or the clock update. `AC` is the same pair in both paths. The index columns start at zero. The service index refers to `D3_SERVICES`, including the implicit first service. The command index refers to the list for that service. A blank index means no entry in that list. Direction uses `P` for Pulse and `W` for the watch. The sign `>` shows the expected direction. `BOTH` covers independent traffic in both directions. No direction proves delivery.

Source references use these prefixes: `W` = `src/watch.rs`, `D` = `src/watch/d3.rs`, `P` = `src/proto.rs`, `U` = `src/ui.rs`, `H` = `src/ui/home.rs`, `T` = `src/ui/touch.rs` and `R` = `src/runtime.rs`. The CSV separates the exact call or event line from the surrounding source context.

| Reply class | Pairs | What Pulse does |
|---|---:|---|
| SETUP | 7 | Checks setup replies. The available fields and the meaning of the result depend on the pair. |
| READ | 13 | Requests data and reads fields. Missing data can leave an old value or a default. |
| STATUS | 19 | Uses `request_ok`. A valid reply can lack an explicit success code. |
| REPLY | 11 | Sends a reply to a watch request. This is not a second acknowledgment from the watch. |
| EVENT | 5 | Handles a report or feedback. There is no separate reply in this branch. |
| OTHER_PAIR | 2 | Receives an event. The response has a different command ID. |
| SEND | 4 | Sends without a matching confirmation in this path. |
| IGNORED | 3 | Requests an intermediate weather reply but does not use its result. |
| MIXED | 7 | Uses different checks for different actions or states. |
| UNKNOWN | 139 | No operational path in the selected scope. Do not infer the command from adjacent IDs. |

These classes describe the call sites, not hardware results. See `W:354-403` and `D:59-74`. A reply is not proof of persistence, display, vibration, delivery, or measurement accuracy.

## Future checks without a change to the watch

Prefer an offline decoder test with artificial fields. If the owner permits a later observation, use an existing authorized session. Do not start a new connection for this test. Pulse can set the clock during connection. A full refresh can prepare notifications. Neither is a read-only test.

1. Select one existing input path. Examples are a battery reply or a report from an already active stream.
2. Observe only a reply that the normal client already receives. Do not start a stream or send a command.
3. Record only the firmware version, pair, direction, number of fields, validation result and response class. Do not record user data or packet contents.
4. Distinguish an explicit result from a missing result, a timeout and an event.
5. Keep unobserved values UNKNOWN. A missing event does not prove that the watch lacks a function.

Do not test a candidate by sending its ID. Do not use a write, alert, upload, removal, or settings change as a read test. If a check needs such an action, stop. A separate device test needs its own scope and permission.

[Protocol reference](../huawei-watch-d3.md) | [Android package audit](../huawei-health-17.0.10.300-audit.md)
