//! Standalone Bluetooth LE Heart Rate Profile (`0x180D` / `0x2A37`) & Battery (`0x180F` / `0x2A19`) client.
//!
//! Strictly isolated from `src/win.rs` (Huawei Classic RFCOMM pairing) so BLE GATT heart-rate monitors
//! (Polar H10, Coospo, Garmin, Xiaomi, Apple Watch BLE bridges, etc.) can feed live BPM, RR-interval
//! HRV, off-wrist contact state, and battery directly into Nyades Pulse's VRChat OSC, HeartSpike,
//! Chatbox 2.0, History, and Mini-Widget pipeline.

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BleHrSample {
    pub bpm: u16,
    pub rr_ms: Vec<u16>,
    pub contact_supported: bool,
    pub contact_detected: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BleDeviceEntry {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BleHrSnapshot {
    pub active: bool,
    pub scanning: bool,
    pub connected: bool,
    pub device_name: String,
    pub device_id: String,
    pub status: String,
    pub battery: Option<u8>,
    pub last_bpm: u16,
    pub contact_lost: bool,
    pub devices: Vec<BleDeviceEntry>,
}

static SNAP: Mutex<BleHrSnapshot> = Mutex::new(BleHrSnapshot {
    active: false,
    scanning: false,
    connected: false,
    device_name: String::new(),
    device_id: String::new(),
    status: String::new(),
    battery: None,
    last_bpm: 0,
    contact_lost: false,
    devices: Vec::new(),
});

pub fn snapshot() -> BleHrSnapshot {
    SNAP.lock().ok().map(|g| g.clone()).unwrap_or_default()
}

fn update_snap(f: impl FnOnce(&mut BleHrSnapshot)) {
    if let Ok(mut g) = SNAP.lock() {
        f(&mut g);
    }
}

/// Decodes a standard Bluetooth SIG Heart Rate Measurement characteristic (`0x2A37`) payload.
///
/// Spec layout:
/// - Byte 0: Flags
///   - Bit 0: `0` => 8-bit BPM (`u8`), `1` => 16-bit LE BPM (`u16`)
///   - Bits 1..=2: Sensor Contact (`0b10` = supported/not detected, `0b11` = supported/detected)
///   - Bit 3: Energy Expended field present (`u16` LE, 2 bytes)
///   - Bit 4: One or more RR-Interval fields present (`u16` LE in `1/1024` s resolution)
pub fn parse_hr_measurement(data: &[u8]) -> Option<BleHrSample> {
    let flags = *data.first()?;
    let bpm_16 = (flags & 0x01) != 0;
    let contact_bits = (flags >> 1) & 0x03;
    let contact_supported = contact_bits >= 2;
    let contact_detected = contact_bits == 3;
    let has_energy = (flags & 0x08) != 0;
    let has_rr = (flags & 0x10) != 0;

    let mut pos = 1usize;
    let bpm = if bpm_16 {
        let lo = *data.get(pos)?;
        let hi = *data.get(pos + 1)?;
        pos += 2;
        u16::from_le_bytes([lo, hi])
    } else {
        let v = *data.get(pos)?;
        pos += 1;
        u16::from(v)
    };

    if has_energy {
        if data.len() < pos + 2 {
            return None;
        }
        pos += 2;
    }

    let mut rr_ms = Vec::new();
    if has_rr {
        while pos + 2 <= data.len() {
            let lo = *data.get(pos)?;
            let hi = *data.get(pos + 1)?;
            pos += 2;
            let raw = u16::from_le_bytes([lo, hi]);
            if raw > 0 {
                // Convert 1/1024 s ticks to nearest millisecond.
                let ms = ((u32::from(raw) * 1000 + 512) / 1024).min(u32::from(u16::MAX)) as u16;
                if (250..=2500).contains(&ms) {
                    rr_ms.push(ms);
                }
            }
        }
    }

    Some(BleHrSample {
        bpm,
        rr_ms,
        contact_supported,
        contact_detected,
    })
}

#[derive(Clone, Debug)]
pub enum BleCmd {
    Scan,
    Connect(Option<String>),
    Disconnect,
}

#[cfg(feature = "study")]
pub struct BleHrControl;

#[cfg(feature = "study")]
impl BleHrControl {
    pub fn spawn(_on_sample: Arc<dyn Fn(BleHrSample) + Send + Sync>) -> Self {
        Self
    }
    pub fn send(&self, cmd: BleCmd) {
        match cmd {
            BleCmd::Scan => update_snap(|s| {
                s.active = true;
                s.scanning = false;
                s.status = "Simulation · BLE 0x180D scan stays in memory.".into();
            }),
            BleCmd::Connect(_) => update_snap(|s| {
                s.active = true;
                s.connected = false;
                s.status = "Simulation · No BLE hardware used.".into();
            }),
            BleCmd::Disconnect => update_snap(|s| {
                s.active = false;
                s.connected = false;
                s.last_bpm = 0;
                s.battery = None;
                s.status = "Disconnected".into();
            }),
        }
    }
    pub fn stop(&self) {}
}

#[cfg(not(feature = "study"))]
pub struct BleHrControl {
    tx: std::sync::mpsc::Sender<BleCmd>,
    stop: Arc<AtomicBool>,
}

#[cfg(not(feature = "study"))]
impl BleHrControl {
    pub fn spawn(on_sample: Arc<dyn Fn(BleHrSample) + Send + Sync>) -> Self {
        let (tx, rx) = std::sync::mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = Arc::clone(&stop);
        let _ = std::thread::Builder::new()
            .name("ble-hr-0x180d".into())
            .spawn(move || ble_worker_loop(rx, stop_bg, on_sample));
        Self { tx, stop }
    }

    pub fn send(&self, cmd: BleCmd) {
        let _ = self.tx.send(cmd);
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Release);
        let _ = self.tx.send(BleCmd::Disconnect);
    }
}

#[cfg(not(feature = "study"))]
const UUID_HR_SERVICE: windows::core::GUID = windows::core::GUID::from_u128(0x0000180d_0000_1000_8000_00805f9b34fb);
#[cfg(not(feature = "study"))]
const UUID_HR_MEASUREMENT: windows::core::GUID = windows::core::GUID::from_u128(0x00002a37_0000_1000_8000_00805f9b34fb);
#[cfg(not(feature = "study"))]
const UUID_BATTERY_SERVICE: windows::core::GUID = windows::core::GUID::from_u128(0x0000180f_0000_1000_8000_00805f9b34fb);
#[cfg(not(feature = "study"))]
const UUID_BATTERY_LEVEL: windows::core::GUID = windows::core::GUID::from_u128(0x00002a19_0000_1000_8000_00805f9b34fb);

#[cfg(not(feature = "study"))]
struct ActiveBleConn {
    _device: windows::Devices::Bluetooth::BluetoothLEDevice,
    _hr_service: windows::Devices::Bluetooth::GenericAttributeProfile::GattDeviceService,
    hr_char: windows::Devices::Bluetooth::GenericAttributeProfile::GattCharacteristic,
    token: i64,
}

#[cfg(not(feature = "study"))]
impl Drop for ActiveBleConn {
    fn drop(&mut self) {
        use windows::Devices::Bluetooth::GenericAttributeProfile::GattClientCharacteristicConfigurationDescriptorValue;
        let _ = self.hr_char.RemoveValueChanged(self.token);
        if let Ok(op) = self
            .hr_char
            .WriteClientCharacteristicConfigurationDescriptorAsync(
                GattClientCharacteristicConfigurationDescriptorValue::None,
            )
        {
            let _ = op.join();
        }
    }
}

#[cfg(not(feature = "study"))]
fn scan_ble_hr_devices() -> Result<Vec<BleDeviceEntry>, String> {
    use windows::Devices::Bluetooth::GenericAttributeProfile::GattDeviceService;
    use windows::Devices::Enumeration::DeviceInformation;

    let mut out = Vec::new();
    let selector = GattDeviceService::GetDeviceSelectorFromUuid(UUID_HR_SERVICE)
        .map_err(|e| format!("BLE HR selector: {e}"))?;
    let list = DeviceInformation::FindAllAsyncAqsFilter(&selector)
        .map_err(|e| format!("BLE HR find: {e}"))?
        .join()
        .map_err(|e| format!("BLE HR enumerate: {e}"))?;
    let count = list.Size().unwrap_or(0);
    for i in 0..count {
        if let Ok(info) = list.GetAt(i) {
            let id = info.Id().map(|s| s.to_string()).unwrap_or_default();
            let name = info.Name().map(|s| s.to_string()).unwrap_or_default();
            if !id.is_empty() {
                let label = if name.trim().is_empty() {
                    "BLE Heart Rate Sensor".to_owned()
                } else {
                    name
                };
                if !out.iter().any(|e: &BleDeviceEntry| e.id == id) {
                    out.push(BleDeviceEntry { id, name: label });
                }
            }
        }
    }
    Ok(out)
}

#[cfg(not(feature = "study"))]
fn connect_ble_hr(
    preferred_id: Option<&str>,
    on_sample: &Arc<dyn Fn(BleHrSample) + Send + Sync>,
) -> Result<(ActiveBleConn, String, String, Option<u8>), String> {
    use windows::Devices::Bluetooth::BluetoothLEDevice;
    use windows::Devices::Bluetooth::GenericAttributeProfile::{
        GattCharacteristic, GattClientCharacteristicConfigurationDescriptorValue,
        GattCommunicationStatus, GattDeviceService, GattValueChangedEventArgs,
    };
    use windows::Foundation::TypedEventHandler;
    use windows::Storage::Streams::DataReader;

    let devices = scan_ble_hr_devices()?;
    update_snap(|s| s.devices.clone_from(&devices));
    if devices.is_empty() {
        return Err("No paired BLE Heart Rate (0x180D) monitor found. Pair your strap/watch in Windows Bluetooth first.".into());
    }
    let chosen = preferred_id
        .and_then(|pid| devices.iter().find(|d| d.id == pid))
        .or_else(|| devices.first())
        .ok_or_else(|| "No BLE Heart Rate monitor selected.".to_owned())?;

    let svc_id = windows::core::HSTRING::from(&chosen.id);
    let hr_service = GattDeviceService::FromIdAsync(&svc_id)
        .map_err(|e| format!("Open BLE HR service: {e}"))?
        .join()
        .map_err(|e| format!("BLE HR service unavailable (keep monitor awake/nearby): {e}"))?;
    let device = hr_service
        .Device()
        .map_err(|e| format!("BLE device handle: {e}"))?;
    let dev_name = device
        .Name()
        .map(|s| s.to_string())
        .ok()
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| chosen.name.clone());

    let chars = hr_service
        .GetCharacteristicsForUuidAsync(UUID_HR_MEASUREMENT)
        .map_err(|e| format!("Query 0x2A37: {e}"))?
        .join()
        .map_err(|e| format!("Read 0x2A37 characteristics: {e}"))?;
    if chars.Status().ok() != Some(GattCommunicationStatus::Success) {
        return Err("BLE Heart Rate device did not respond to GATT discovery.".into());
    }
    let ch_list = chars
        .Characteristics()
        .map_err(|e| format!("0x2A37 list: {e}"))?;
    if ch_list.Size().unwrap_or(0) == 0 {
        return Err("Device exposes 0x180D without 0x2A37 Heart Rate Measurement.".into());
    }
    let hr_char = ch_list
        .GetAt(0)
        .map_err(|e| format!("0x2A37 char: {e}"))?;

    let cb = Arc::clone(on_sample);
    let handler = TypedEventHandler::<GattCharacteristic, GattValueChangedEventArgs>::new(
        move |_sender, args| {
            if let Some(a) = args.as_ref()
                && let Ok(buf) = a.CharacteristicValue()
                && let Ok(len) = buf.Length()
                && len > 0
                && len <= 64
                && let Ok(reader) = DataReader::FromBuffer(&buf)
            {
                let mut raw = vec![0u8; len as usize];
                if reader.ReadBytes(&mut raw).is_ok()
                    && let Some(sample) = parse_hr_measurement(&raw)
                {
                    let lost = sample.contact_supported && !sample.contact_detected;
                    update_snap(|s| {
                        s.last_bpm = sample.bpm;
                        s.contact_lost = lost;
                    });
                    cb(sample);
                }
            }
            Ok(())
        },
    );
    let token = hr_char
        .ValueChanged(&handler)
        .map_err(|e| format!("Attach BLE HR callback: {e}"))?;

    let status = hr_char
        .WriteClientCharacteristicConfigurationDescriptorAsync(
            GattClientCharacteristicConfigurationDescriptorValue::Notify,
        )
        .map_err(|e| format!("Enable BLE HR notifications: {e}"))?
        .join()
        .map_err(|e| format!("Subscribe BLE HR: {e}"))?;
    if status != GattCommunicationStatus::Success {
        let _ = hr_char.RemoveValueChanged(token);
        return Err(format!(
            "BLE device rejected HR notifications (GATT status {}).",
            status.0
        ));
    }

    // Best-effort battery read (0x180F / 0x2A19)
    let battery = read_ble_battery(&device);

    Ok((
        ActiveBleConn {
            _device: device,
            _hr_service: hr_service,
            hr_char,
            token,
        },
        chosen.id.clone(),
        dev_name,
        battery,
    ))
}

#[cfg(not(feature = "study"))]
fn read_ble_battery(device: &windows::Devices::Bluetooth::BluetoothLEDevice) -> Option<u8> {
    use windows::Devices::Bluetooth::GenericAttributeProfile::GattCommunicationStatus;
    use windows::Storage::Streams::DataReader;
    let svcs = device
        .GetGattServicesForUuidAsync(UUID_BATTERY_SERVICE)
        .ok()?
        .join()
        .ok()?;
    if svcs.Status().ok() != Some(GattCommunicationStatus::Success) {
        return None;
    }
    let list = svcs.Services().ok()?;
    if list.Size().unwrap_or(0) == 0 {
        return None;
    }
    let bat_svc = list.GetAt(0).ok()?;
    let chars = bat_svc
        .GetCharacteristicsForUuidAsync(UUID_BATTERY_LEVEL)
        .ok()?
        .join()
        .ok()?;
    let ch = chars.Characteristics().ok()?.GetAt(0).ok()?;
    let val = ch.ReadValueAsync().ok()?.join().ok()?;
    if val.Status().ok() != Some(GattCommunicationStatus::Success) {
        return None;
    }
    let buf = val.Value().ok()?;
    if buf.Length().ok().unwrap_or(0) == 0 {
        return None;
    }
    let reader = DataReader::FromBuffer(&buf).ok()?;
    let pct = reader.ReadByte().ok()?;
    (pct <= 100).then_some(pct)
}

#[cfg(not(feature = "study"))]
fn ble_worker_loop(
    rx: std::sync::mpsc::Receiver<BleCmd>,
    stop: Arc<AtomicBool>,
    on_sample: Arc<dyn Fn(BleHrSample) + Send + Sync>,
) {
    let mut active: Option<ActiveBleConn> = None;
    while !stop.load(Ordering::Acquire) {
        let Ok(cmd) = rx.recv() else {
            break;
        };
        if stop.load(Ordering::Acquire) {
            break;
        }
        match cmd {
            BleCmd::Disconnect => {
                active = None;
                update_snap(|s| {
                    s.active = false;
                    s.scanning = false;
                    s.connected = false;
                    s.last_bpm = 0;
                    s.battery = None;
                    s.contact_lost = false;
                    s.status = "BLE Heart Rate monitor disconnected.".into();
                });
            }
            BleCmd::Scan => {
                update_snap(|s| {
                    s.scanning = true;
                    s.status = "Scanning paired BLE Heart Rate (0x180D) devices…".into();
                });
                match scan_ble_hr_devices() {
                    Ok(devs) => {
                        let count = devs.len();
                        update_snap(|s| {
                            s.scanning = false;
                            s.devices = devs;
                            s.status = if count == 0 {
                                "No paired BLE 0x180D monitors found. Pair in Windows Bluetooth first.".into()
                            } else {
                                format!("Found {count} paired BLE Heart Rate monitor(s). Click Connect.")
                            };
                        });
                    }
                    Err(e) => update_snap(|s| {
                        s.scanning = false;
                        s.status = e;
                    }),
                }
            }
            BleCmd::Connect(preferred) => {
                active = None;
                update_snap(|s| {
                    s.active = true;
                    s.scanning = true;
                    s.connected = false;
                    s.last_bpm = 0;
                    s.contact_lost = false;
                    s.status = "Connecting to BLE Heart Rate (0x180D) monitor…".into();
                });
                match connect_ble_hr(preferred.as_deref(), &on_sample) {
                    Ok((conn, id, name, bat)) => {
                        active = Some(conn);
                        update_snap(|s| {
                            s.active = true;
                            s.scanning = false;
                            s.connected = true;
                            s.device_id = id;
                            s.device_name = name.clone();
                            s.battery = bat;
                            s.status = format!("Streaming live BLE 0x180D heart rate from {name}.");
                        });
                    }
                    Err(e) => update_snap(|s| {
                        s.active = false;
                        s.scanning = false;
                        s.connected = false;
                        s.status = e;
                    }),
                }
            }
        }
    }
    drop(active);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_8bit_bpm_with_contact_and_rr_intervals() {
        // Flags: 8-bit BPM (0), contact supported & detected (0b11 << 1 = 0x06), RR present (0x10) => 0x16
        // BPM = 72; RR1 = 853 ticks (~833 ms), RR2 = 870 ticks (~850 ms)
        let pkt = [
            0x16,
            72,
            (853u16 & 0xFF) as u8,
            (853u16 >> 8) as u8,
            (870u16 & 0xFF) as u8,
            (870u16 >> 8) as u8,
        ];
        let s = parse_hr_measurement(&pkt);
        assert_eq!(
            s,
            Some(BleHrSample {
                bpm: 72,
                rr_ms: vec![833, 850],
                contact_supported: true,
                contact_detected: true,
            })
        );
    }

    #[test]
    fn parses_16bit_bpm_with_energy_and_off_wrist_contact() {
        // Flags: 16-bit BPM (0x01), contact supported & NOT detected (0b10 << 1 = 0x04), energy (0x08), RR (0x10) => 0x1D
        // BPM = 164 (0xA4, 0x00), Energy = 500 kJ (0xF4, 0x01), RR = 374 ticks (~365 ms)
        let pkt = [0x1D, 0xA4, 0x00, 0xF4, 0x01, 0x76, 0x01];
        let s = parse_hr_measurement(&pkt);
        assert_eq!(
            s,
            Some(BleHrSample {
                bpm: 164,
                rr_ms: vec![365],
                contact_supported: true,
                contact_detected: false,
            })
        );
    }

    #[test]
    fn rejects_truncated_packets() {
        assert_eq!(parse_hr_measurement(&[]), None);
        assert_eq!(parse_hr_measurement(&[0x01, 72]), None); // 16-bit flag with only 1 byte
        assert_eq!(parse_hr_measurement(&[0x08, 72, 0x01]), None); // energy flag with 1 byte
    }
}
