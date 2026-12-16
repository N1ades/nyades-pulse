Nyades Pulse @VERSION@ | Windows x64
https://github.com/N1ades/nyades-pulse

Extract the ZIP (or keep Nyades-Pulse-Windows-x64.exe in a private local folder
inside your Windows user profile). If Pulse is running, choose Options > Quit Pulse.
Launch Nyades Pulse.exe. To start without reconnecting, use --manual-connect.
This build reuses the saved Windows pairing and Pulse settings on this PC.

Portable updates
Nyades Pulse checks the latest published stable GitHub Release at startup and
periodically while running. Open Options > Updates (or click the version badge
in the sidebar) to check manually or install a newer release. Downloads are
verified against the GitHub SHA-256 digest and swapped atomically with rollback.

Local diagnostics (automatic, no upload)
%LOCALAPPDATA%\NyadesPulse\pulse.log is UTF-8 JSON Lines. Each start or full
file rotates the local log, retaining .1, .2 and .3 (1 MiB per file, 4 MiB
total). Read the current file first. Events include UTC Unix milliseconds,
version, operation, status, and relevant calibration quality checks.
The log contains no XYZ samples, calibration coefficients, device addresses,
account data, health readings, messages, file paths or OSC values. Operation
categories and event times may still be sensitive. Logging is best effort;
disk or queue failures never prevent Stop. No debugging flag is needed.

Watch > Accelerometer
Use Start while the watch is connected. Pulse reads the sensor list for this
connection. It starts only one identified accelerometer. X, Y and Z are signed
raw counts, not g or m/s^2. The displayed rate is the number of samples per
second received on the PC. It does not set the sensor frequency.
Use Stop before leaving. Leaving this page, switching apps or minimizing
Pulse also requests Stop. If Pulse cannot verify Stop, check the watch and
reconnect. Reopening the page or reconnecting never restarts the stream.
Motion samples stay in memory during the view. Pulse does not store them in
History, write them to a file or send them to OSC or VRChat.

Wrist calibration (local test builds only)
Open Watch > Accelerometer > Wrist calibration. If this viewer is receiving
motion, the button requests Stop for that stream. Pulse waits for a matching
reply and a quiet period. Opening the panel does not start either sensor.
If Stop is not verified, check the watch and reconnect before starting.
Keep the watch secure on your forearm. Move your whole arm slowly,
as if holding a full cup. Pause where comfortable. No exact angle or
countdown. Never force your wrist. Stop if a movement is uncomfortable.

12 is the top edge of the watch face; 3 is the right edge. Select Start
calibration once. Keep Pulse in front. Both sensors must acknowledge
Start. Pause in each starting position until Ready to turn appears.
It means Pulse detected a pause, not that it can read the dial.
The arrow shows which edge to lift. The needle shows estimated tilt
from the starting pose, not a goal, percentage, or elbow position.
Movement and acceleration affect the estimate. The needle disappears
without fresh readings. If the guide asks you to return, settle in the
starting pose to retry just this step. Previous accepted steps stay.

1. With the screen facing up, raise the 12 side in one broad, easy tilt.
   Pause at the end so Pulse can check the first movement.
2. Return to face up and pause. Now raise the 3 side and pause again.
   This is a different motion, not the reverse of the first.
3. Keep the screen upright, facing you, with 12 at the top. Rotate the
   face toward the 3 side going up, in its own plane. Pause.

Pulse looks for a useful sweep between two rests. If you see Paused
partway, stay there as needed, then continue in the same direction.
A usable, settled endpoint completes the step. There is no separate
deadline on the sweep. If the guide asks you to retry because the path
changed, return to the start and pause. The same step becomes
ready automatically, keeping the previous good steps in this stream.
Reset step discards only the current attempt. It does not restart the
sensors. Use Stop or Esc to cancel. After 60 seconds with no completed
step or explicit reset, Pulse requests Stop for both sensors.

The third turn checks the fit from the first two. Pulse displays the errors
only after the watch confirms both stops and the stream becomes quiet.
A timing error shows a reason and relative timing ranges, not sensor values.
A and G mean accelerometer and gyroscope. UTC and PC intervals are in ms.
Device ticks are counters. Their units are not known.

If you see Stop not verified, check the two sensor results. A 200 reply
means the watch acknowledged the request. Pulse also checks for further
data. A missing confirmation does not tell you if the sensor is still on.
Check the watch. Go to Connection and reconnect before any new test.
A new connection clears the old warning. It does not confirm the prior
Stop, start a new measurement, or restore a result. Diagnostic details
stay in memory only.

If the sensor check passes but the orientation of the watch face cannot
be confirmed, Pulse shows Sensor fit only. Save sensor fit exports the
derived sensor values without a case frame, wrist or mounting position.
It is not a tracking pose.

After a full check, select Save profile to export the derived values
locally. To include mounting information, choose both the wrist and the
edge closest to the fingers. Otherwise leave both fields blank. No wrist
or mounting direction is inferred. Save before closing or running another
test. The file is %LOCALAPPDATA%\NyadesPulse\arm-calibration-v1.txt.
Subsequent saves use a numbered suffix. Pulse never overwrites a profile.
There is no automatic import. Files contain the fit, bias, coordinate
bases, validation errors and optional mounting information. They contain
no raw samples, device identifiers, absolute timestamps or session yaw.
This is a calibration check, not an elbow tracker. It does not send a pose
to VR, OSC or any other program.

When you take off your watch
If the watch reports that it is off your wrist, Pulse asks it to stop
only a live or interval stream opened by Pulse on that connection.
A charging report, no recent readings, or a battery level is not enough.
The watch might not report every change. Pulse does not poll for wear.

After the watch reports that it is back on your wrist, click Resume live HR.
For an active interval, Pulse waits for its next scheduled time. It does not
make up missed readings. You can still stop the interval while it is paused.
If a request was not confirmed, reconnect before starting again. A new
connection has no previous wear status. The watch can use the sensor for
its own features. Pulse does not change those settings.

Interval readings
Connect your watch. On Pulse, turn Live HR off and open Interval.
Choose a preset or type a positive whole number. Select Seconds or Minutes.
The unit applies to the number you typed. Check the duration, then click
Start interval. This starts the first request on this connection only.
It never starts automatically after reconnecting or restarting.

The interval is a minimum between requests, not a hardware sampling rate.
Pulse requests Stop after one fresh reading or a 15-second report window.
The next request also waits for a positive Stop reply. There is no queue
of missed readings. Click Stop interval to cancel. If a request cannot be
verified, the schedule pauses. Reconnect before trying again. Other watch
features can still use the sensor. Pulse cannot confirm that it is off.

Local history
Pulse records decoded measurements and watch status received on this PC.
Open History to filter by time or metric, review older pages or refresh.
Pulse plots up to 200 recent heart-rate observations at a time. This is
a display window, not a retention limit. A saved value is not a live reading.
Received is the PC time when a reading arrived. Measured is shown only when
the watch provides a known measurement time. From RR is an estimate based on
intervals. A point received without a request is not a new sensor request.
An Interval point is a separate reading requested by Pulse. Watch history is
a reading saved on the watch. Cred. is the raw watch credibility code, and
SQI is the RR signal quality index. Neither field is a percentage.
Turning off Live HR does not erase stored history or enable daily monitoring.

The local SQLite file is %LOCALAPPDATA%\NyadesPulse\history.sqlite3.
It contains private health readings. It is not encrypted by Pulse. Do not
share the file or its companion files. No tokens, raw packets, notification
text or plaintext device addresses are stored there. There is no automatic
deletion or application storage quota. Space on the disk is finite; check
History for storage errors, pending writes or readings that were not saved.
The database does not request or import a full archive from the watch.

Touch alerts
1. Click a zone button on the avatar. Choose Back to edit the back receiver.
   Left and right always refer to the avatar.
2. Check the VRChat Contact Receiver address and turn on Enable zone.
   A check mark identifies each enabled receiver.
3. Match Input port to the local OSC output port in VRChat.
4. To receive notifications, turn on Watch alerts, choose when to notify
   and click Save.

Simulate touch stays on this PC. Send D3 test requests one notification even
with the zones and Watch alerts off. It needs the current authorized session,
not a particular spelling of the watch name. It waits during a transfer or a
pending alert. The watch decides whether to vibrate. Cooldown and Min. hold
accept nonnegative whole milliseconds. Cooldown 0 removes the extra delay;
a held contact does not repeat.

Manual call pulse test
Open Touch alerts > Test call vibration. Set the on time, gap and pulse count,
then press Start test. This sends watch-only call alerts. It does not dial
a phone or change ordinary touch alerts. Timing refers to commands, not to
the vibration motor. Watch settings and response time can change what you feel.
Press Stop to cancel. Pulse repeats only after matching replies for the
current notification and each step. An OK by order alone does not permit
another pulse. A reply is not confirmation from the vibration motor.
If Stop is not verified, check your watch. If it is still ringing, press
Stop. If it is quiet, reconnect before starting another test. In Notifications,
select Details next to Stop to check the latest steps and times. These
details stay in memory. A lost connection cannot guarantee a final stop.

VRChat output
VRCOSC, Nyades, Classic, Digits and Chatbox are fixed entries with independent
switches. A new profile starts with these enabled. Existing saved choices win.
Chatbox can show your data to other users. Turn it off before connecting if
you do not want that. Changes apply live; select Save to keep them.
Use Add parameter with a name or /avatar/parameters/... path, choose a signal,
then switch that row on. Each address can have one active source. Auto filters
by known avatar parameters. Stored rules from older builds do not run.

Appearance
New profiles use Custom: #000500 background, #2C2C2C panel, white text and tint,
Hue +10 degrees, Background opacity 9%, Background blur 69%.
Reset appearance restores this look. Undo reverses it before the next
edit or closing Appearance. Existing saved settings take priority.
Appearance saves automatically on release, after a brief pause while
dragging, or as soon as you confirm a change with the keyboard. No need
to close Pulse. This does not save other edits or apply watch settings.
0% opacity removes all fills. Blur still softens the windows behind Pulse.
Set blur to 0% as well to see the background unfiltered. Very bright or
busy backgrounds can make text hard to read at low opacity.
At 100% opacity, in solid mode or without compositor support, blur pauses.
Windows accessibility settings override the display, not your saved values.
Use Tab, the arrow keys, Home and End to adjust a focused slider.

Live heart rate
Use Pulse > Live HR from watch to control readings on the PC. This is
separate from Continuous HR, the daily monitoring setting on the watch.
Turning live readings off clears PC readings and asks the watch to end the
stream that Pulse opened in this session. Pulse shows whether it received a
positive stop reply. If there is no confirmation, you can reconnect without
live HR after any transfer ends. A reply is not proof the sensor is off:
other features can use it. Pulse does not change daily monitoring.

Screen Studio
Pulse starts with an empty design and Scrim edges. There is no built-in text.
You can add your own text under Layers. Changes go to one local draft. Saving
the draft never sends a file to your watch.
Install a current FFmpeg with libx264 on PATH for video / GIF preview and upload.
The preview follows timestamps as decoded by FFmpeg. For GIF, the standard
decoder treats delays shorter than 20 ms as 100 ms. If a render falls behind,
the player skips late frames. The editor repeats the selected portion.
Video speed (0.25x to 3x) affects playback and export; the selected duration
is a maximum. Output stays silent H.264 at 30 fps. Short sources are not padded.
The stage shows media independent of the window fill. Clock digits are local
samples of D3 font slots 1-8. The watch draws its own time and widget values.
Clock and widget backings are part of the background: use Push to change or
reposition them. Sync alone never transfers or replaces a background.
Auto sync only runs after a cosmetic edit on a verified active watch face.
Use Choose slot to select a custom row. Widgets are shared on
that face. Esc cancels pending edits. Turn off Auto sync to edit offline.
Sync all requires confirmation and can change all layouts, the wrist switch
and the active face. Only a matching watch readback is called verified.
Video thumbnails come from confirmed local uploads. Up to 24 are cached
for 30 days under %LOCALAPPDATA%\NyadesPulse\StudioThumbnails. You can
delete this folder with Pulse closed. Unknown slots show No preview.

Third-party notices are in licenses/. File checksums are in SHA256SUMS.txt.
