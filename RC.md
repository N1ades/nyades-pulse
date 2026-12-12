# Nyades Pulse · 0.3.0-rc.2 (Windows x64)

## Pulse

**Pulse** shows the next useful action. If Windows reports a Bluetooth
authentication problem, **Check connection** opens the reason and the watch
controls, without deleting credentials or changing pairing. A connected
watch shows real readings when available. **Tools** holds Watch connection,
Alerts, Health, Screen Studio, Faces, Audio & apps, startup and Quit.
Under **OSC**, use **VRChat output & chatbox** for existing channel packs,
normalization, smoothing, OSCQuery and the destination.

## Touch

Enable OSC in VRChat. In **Touch**, match Input port with the avatar app's
OSC output (normally 9001). Select a zone, paste the exact Contact Receiver
address, then enable that zone. A receiver must already exist on the avatar.
Only input from this PC is accepted.

* **Simulate touch** runs a local release–contact–release example. It never
  uses the watch or sends UDP, even with alerts enabled.
* **Send D3 test** sends one real notification to a connected, idle Watch D3.
  This is an explicit test, not a way to control the motor or its strength.
  A device reply does not guarantee a vibration. Check the watch's notification,
  wrist detection and Do Not Disturb settings.
* **Watch alerts** enables automatic notifications separately. Choose touch,
  release or both; threshold 25–90%, minimum hold 0–2000 ms and shared cooldown
  1000–15000 ms. A release must drop below half the threshold to re-arm.
  A hold never repeats. A blocked event is not played back later.
  Keep minimum hold at zero for a one-frame OnEnter receiver.

## OSC rules

Choose a source, condition, threshold, output address and type. Each rule has
its own switch and cooldown (50–60000 ms). The shared destination is always
127.0.0.1. The default output port is 9000. It must differ from the input.
No scripts, discovery, wildcards or outgoing commands in this editor.
Existing Pulse output packs remain independent.

1. Choose a zone and enable it in Touch. Watch alerts may stay off.
2. Use **Test locally** to check converted sample values, not UDP or timing.
3. Switch **Enabled** on, then **Add rule** / **Apply**. The saved version,
   not the draft, continues running while editing.
4. Switch **Output on** to start all enabled, valid rules. Start a zone below
   its threshold. **Output off** stops new packets immediately; it cannot clear
   state already received by another app.

Examples (receiver addresses must differ from outputs):

* Head → Both edges, 0.65 → /avatar/parameters/HeadPat, Bool, Above / below.
  Sends true on contact and false below the threshold.
* Left hand → Rising, 0.65 → /avatar/parameters/Style, Int, Fixed 2.
  Sends 2 once per eligible edge, not a reset.
* Right hand → Any change → /avatar/parameters/Glow, Float, Source value.
  A Proximity receiver yields 0…1. After arming, this includes values below
  the threshold. Follow outputs coalesce through cooldown and the global
  limit of 32 rule packets per rolling second.
* HR update is a new watch data packet, not an individual heartbeat.

## Appearance and operation

Appearance adjusts the accent by −180°…+180° and can reset it without losing
custom swatches. Background opacity applies only to the window backdrop.
Reduce transparency switches to opaque surfaces. Reduce motion removes the
moving selection and pressure effect. Use Tab / Shift+Tab for focus, Enter
or Space to activate, arrows for sliders, Ctrl+A / Ctrl+V to replace text,
Ctrl+Tab to change page, Esc to cancel, close a popover or hide to the tray.

This is a Windows adaptation. The system supplies Desktop Acrylic behind
premultiplied GDI content when supported. Background opacity applies to
open areas; type receives extra protection at low opacity. Windows can
suppress effects when inactive. Unsupported presentation falls back to
opaque. Pulse reads no private desktop pixels.

## Verification and rollback

Run `cargo test --locked --offline`, then `cargo build --release --locked --offline`.
The release executable's `--audit` entry writes synthetic BMP fixtures under
target/audit, without the production runtime, personal settings or physical
notifications. It checks a hidden redirected surface and two GDI
AlphaBlend compositions of the same pixels. These are not desktop captures.
The physical watch motor and live VRChat avatar are not verified by fixtures.

Keep the pre-update executable and settings.ini together as a private rollback
copy. Exit Pulse normally from the tray before replacing either. Use the same
application path and preserve the original startup shortcut. To roll back, exit
the new app and restore the old EXE and INI from that copy. Never replace
watch-pairing data or the whole app profile.
