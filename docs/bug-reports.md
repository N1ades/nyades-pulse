# Save a Pulse bug report

Pulse keeps a bounded local log automatically. You do not need to turn on a
setting or repeat the steps just to collect a report.

1. Right-click the Pulse icon next to the Windows clock.
2. Select **Save bug report...** and choose where to save the JSON file.
3. Attach that file to your bug report and say what you expected and saw.

If the Pulse window will not start, close any remaining Pulse process and
launch that same executable with `--save-bug-report`. This opens only the
save dialog; it does not start Pulse, connect the watch, or open SteamVR.

The report includes software versions, recent actions and results, timing and
available driver health events. It excludes health history, notifications,
credentials, raw movement, and personal paths. Nothing is uploaded. Logs are
bounded and rotated; a power loss or unavailable disk can lose the latest
events. The report does not prove that VRChat used a tracker.

## Include motion only when it is needed

Builds with elbow tracking automatically retain a rolling local motion buffer
while a motion stream is active, without starting sensors or SteamVR for logging.
The regular report never reads or includes the motion buffer. Choose **Save bug
report with motion...** and confirm to attach the latest session's raw watch
accelerometer/gyroscope counts and optical head/controller poses. Never send
this report to an untrusted person.

The standard on-disk buffer is capped at four 8 MiB files. Export includes up
to 10 minutes from the latest captured session, limited by available data and
the report size cap (under 12 MiB). The JSON states its actual coverage. A
crash or disk error can shorten the captured tail.
