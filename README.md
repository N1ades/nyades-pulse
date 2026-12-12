# Nyades Pulse

Native single-binary Windows desktop + system-tray studio for **Huawei Watch D3** (direct encrypted LinkLayer + HiChain RFCOMM protocol) and **VRChat OSC**, styled in the **Nyades Native UI** flat 0px-radius studio-instrument design system.

## Four Simple, Full-Featured Workspaces

1. **Pulse** — Everyday live Heart Rate & VRChat OSC dashboard:
   - **Background Watch D3 HR + HRV (`0x19`)** over Classic BT RFCOMM (`82FF3820`) — streams live BPM, real millisecond RR-interval RMSSD HRV, wrist contact, and battery directly in the background without opening "HR Data Broadcast" on the watch.
   - Standard BLE `0x180D` fallback for any Bluetooth heart rate monitor (Watch HR Broadcast, Coospo, Polar).
   - Zero-conflict VRChat OSCQuery discovery (never binds UDP `9001`), multi-point affine calibration, Auto/All parameter packs (`VRCOSC`, `Nyades`, `Classic`, `Digits`, `Chatbox` with `{steps}` & `{hrv}`), and custom OSC routes (`Steps`, `Calories`, `HRV`, `BPM`, `Battery`).
2. **Watch** — Daily watch control, health, PC bridge, and alarms:
   - **Watch Link**: One-click Connect / Disconnect, in-app WinRT auto OS-pairing + HiChain pairing, Find Watch (ring / stop), PC Clock & Timezone sync, Language (`en-US`, `ru-RU`, `ja-JP`, `zh-CN`) and Metric/Imperial units.
   - **Health & Sensors**: Today's Steps, Calories, Distance, SpO2 / Resting HR sync; toggles for Background HR, Continuous HR, TruSleep, Auto SpO2; High/Low HR alert thresholds and Daily Step Goal.
   - **Notifications & Bridge**: Push custom wrist notifications (`02/01`), push Weather (`0F/01`), **PC Media Remote** (Watch Music screen controls Windows Play/Pause/Prev/Next/Volume & displays Windows SMTC Now Playing), and **Find-PC Chime** (`0B/01`).
   - **Watch Alarms**: Read, toggle, add, remove, and save up to 5 watch event alarms (`08/01`–`03`).
3. **Faces** — Watch Face Studio:
   - Browse all installed faces with live `ACTIVE` / `PHOTO` / `STORE` / `FACTORY` badges, 1-click **Activate**, and 2-click armed **Delete**.
   - **Gallery Photo Face (Zero Signature)**: Pick any PNG/JPG/BMP/WebP image or 1-click built-in **Nyades Pulse D3** design; auto center-crops to `408×480` and encodes native Huawei BGR24 RLE `.bin`, sets time layout & complication widget, uploads, and activates cleanly on HarmonyOS 7.0.
   - **Custom `.hwt` Face**: Extract and upload `.hwt` / `watchface.bin` packages via **Replace Store Slot** or **Direct Upload**.
4. **Media & Apps** — Watch storage & protocol diagnostics:
   - **Watch Music**: Inspect free storage & track list, 1-click upload `.mp3`/`.wav`/`.aac`/`.m4a`/`.flac`/`.opus` directly to watch internal storage, and 2-click armed track deletion.
   - **Watch Apps**: Inspect HarmonyOS runtime/API info and installed apps, install `.hap`/`.bin` packages, and 2-click armed uninstall.
   - **Protocol & Account**: Live cipher (`AES-GCM`), MTU, services/capabilities count, local Huawei `userId` management (prevents watch reset on re-pair), and 2-click armed Forget Pairing.

## VRChat Touch on Huawei Watch D3

The **VRChat Touch** tab is off by default. Turn on the zones you want, enter each exact
OSC output address, and turn on alerts. The local receiver binds only to IPv4 loopback.
Default incoming port is 9001, separate from Pulse's existing OSC output to VRChat.
If 9001 is occupied, use an unused port and configure VRChat's output to match
(`--osc=9000:127.0.0.1:PORT`), or forward from the OSC receiver you already use.
Do not change another app's working route without planning its forwarding.

Each zone needs a Contact Receiver on the worn avatar, with its own local avatar
parameter exposed as an OSC **output**. Use Constant with Bool, or Proximity with
a 0–1 Float. Defaults are `Nyades/Contact/Head`, `Chest`, `Back`, `Hips`,
`LeftHand`, `RightHand`, `LeftFoot`, and `RightFoot` in the same namespace.
Copy the exact known output; there is no global VRChat stream of body collisions.
Use Allow Others and disable Allow Self in the avatar receiver if wanted.

Pulse waits for a release/low sample before arming, then sends one alert on rising
touch. Held contacts, invalid input and messages after disconnect do not replay.
You can adjust proximity threshold and a global notification cooldown; its default
is 2500 ms. **Test watch alert** sends one ordinary notification through the existing
Watch Link. Device acknowledgement confirms delivery, not the motor. Vibration
depends on the watch's notification settings and Do Not Disturb; there is no direct
motor control, no simulated telephone call, and no health setting change.

References: [VRChat Contacts](https://creators.vrchat.com/common-components/contacts/),
[OSC Avatar Parameters](https://docs.vrchat.com/docs/osc-avatar-parameters),
[OSC ports](https://docs.vrchat.com/docs/osc-overview), and
[Huawei notifications](https://consumer.huawei.com/en/support/content/en-us16066732/).

## Build & Test

```powershell
cargo test
cargo build --release
```

## Windows watch audio

Open **Music & Apps → Watch audio / This PC** with the D3 connected. **1** selects
playback to the watch; **2** selects the watch microphone; **R** refreshes the
actual Windows state. Click the same control again (or press its shortcut twice)
and accept the Windows permission prompt to apply. Switching an endpoint off can
interrupt an active call using it or cause an app to choose its fallback device.
Switch it on again the same way. This blocks an audio route, not just its volume.

Nyades Pulse identifies the connected watch by its Bluetooth address and Windows
device container, then changes only the matching playback or capture endpoint.
It does not unpair the watch or switch off the adapter, health service, other
headsets, or the watch's own system sounds. The state belongs to Windows; the
app reads it back instead of restoring preferred settings on startup. If Windows
recreates an endpoint after pairing, refresh and check the new state. No percentage
of battery savings is promised; the effect depends on whether apps used that route.

Microsoft references: [Bluetooth Classic audio](https://learn.microsoft.com/en-us/windows-hardware/drivers/bluetooth/bluetooth-classic-audio),
[PnPUtil](https://learn.microsoft.com/en-us/windows-hardware/drivers/devtest/pnputil-command-syntax).