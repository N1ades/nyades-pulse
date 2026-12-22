//! Native Windows OS bridges: Classic RFCOMM, `WinRT` Bluetooth pairing, WIC image
//! loader, `.hwt` ZIP extractor, SMTC media remote, file picker, chime, TZ, and Startup registry.

use std::ffi::c_void;
use std::fs;
use std::mem::zeroed;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use windows::Devices::Bluetooth::{BluetoothDevice, BluetoothLEDevice};
use windows::Devices::Enumeration::{
    DeviceInformation, DeviceInformationPairing, DevicePairingKinds,
    DevicePairingProtectionLevel, DevicePairingRequestedEventArgs, DevicePairingResultStatus,
};
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppBGRA, IWICBitmapClipper, IWICBitmapSource,
    IWICFormatConverter, IWICImagingFactory, WICBitmapInterpolationModeFant,
    WICDecodeMetadataCacheOnDemand, WICRect,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
};
use windows::core::{HSTRING, Interface, PCWSTR};

// 82FF3820-8411-400C-B85A-55BDB32CF060
const HUAWEI_RFCOMM_GUID: [u8; 16] = [
    0x20, 0x38, 0xFF, 0x82, 0x11, 0x84, 0x0C, 0x40, 0xB8, 0x5A, 0x55, 0xBD, 0xB3, 0x2C, 0xF0, 0x60,
];

const AF_BTH: u16 = 32;
const SOCK_STREAM: i32 = 1;
const BTHPROTO_RFCOMM: i32 = 3;
const SOL_SOCKET: i32 = 0xFFFF;
const INVALID_SOCKET: usize = usize::MAX;
const WSAETIMEDOUT: i32 = 10060;

#[repr(C)]
struct WsaData {
    version: u16,
    high_version: u16,
    pad: [u8; 404],
}

#[repr(C, packed)]
struct SockAddrBth {
    af: u16,
    bt_addr: u64,
    service_id: [u8; 16],
    port: u32,
}

#[link(name = "ws2_32")]
unsafe extern "system" {
    fn WSAStartup(ver: u16, data: *mut WsaData) -> i32;
    fn WSAGetLastError() -> i32;
    fn WSACleanup() -> i32;
    fn ioctlsocket(s: usize, cmd: i32, arg: *mut u32) -> i32;
    fn getsockopt(s: usize, level: i32, opt: i32, val: *mut c_void, len: *mut i32) -> i32;
    fn select(n: i32, read: *mut SocketSet, write: *mut SocketSet, except: *mut SocketSet, timeout: *const TimeVal) -> i32;
    fn socket(af: i32, ty: i32, proto: i32) -> usize;
    fn connect(s: usize, name: *const c_void, namelen: i32) -> i32;
    fn send(s: usize, buf: *const u8, len: i32, flags: i32) -> i32;
    fn recv(s: usize, buf: *mut u8, len: i32, flags: i32) -> i32;
    fn closesocket(s: usize) -> i32;
}

#[derive(Clone, Copy)]
pub(crate) struct ConnectGate<'a> {
    pub stop: &'a AtomicBool,
    pub cancelled: &'a AtomicBool,
    pub deadline: Instant,
}

impl ConnectGate<'_> {
    pub fn check(&self) -> Result<(), String> {
        if self.stop.load(Ordering::Acquire) || self.cancelled.load(Ordering::Acquire) {
            return Err("Connection cancelled.".into());
        }
        if Instant::now() >= self.deadline {
            return Err("Connection timed out. No pairing was removed.".into());
        }
        Ok(())
    }

    fn wait(&self, budget: Duration, stage: &str, mut ready: impl FnMut() -> Result<bool, String>) -> Result<(), String> {
        let until = Instant::now() + budget;
        loop {
            self.check()?;
            if Instant::now() >= until {
                return Err(format!("{stage}: timed out."));
            }
            if ready()? {
                return self.check();
            }
            std::thread::sleep(Duration::from_millis(40));
        }
    }

    pub(crate) fn sleep(&self, duration: Duration) -> Result<(), String> {
        let until = Instant::now() + duration;
        loop {
            self.check()?;
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(());
            }
            std::thread::sleep(left.min(Duration::from_millis(40)));
        }
    }
}

fn transport_error(code: i32) -> String {
    let detail = match code {
        10013 => "Windows rejected Bluetooth authentication",
        10051 => "Bluetooth radio or link failed before the watch prompt",
        10054 => "the peer closed the connection",
        10060 => "the radio did not respond in time",
        _ => "Windows could not open the watch connection",
    };
    format!("RFCOMM connect failed (WSA {code}): {detail}.")
}

// Winsock fd_set and timeval on Windows. Do not close a socket from another
// thread while connect is in flight: poll it nonblocking and drop the owner once.
#[repr(C)]
struct SocketSet {
    count: u32,
    sockets: [usize; 64],
}
#[repr(C)]
struct TimeVal {
    seconds: i32,
    micros: i32,
}

fn wait_for_socket(s: usize, gate: ConnectGate<'_>, timeout: Duration) -> Result<(), String> {
    gate.wait(timeout, "RFCOMM connection", || {
        let mut writable = SocketSet { count: 1, sockets: [s; 64] };
        let mut failed = SocketSet { count: 1, sockets: [s; 64] };
        let timeout = TimeVal { seconds: 0, micros: 60_000 };
        let n = unsafe { select(0, std::ptr::null_mut(), &raw mut writable, &raw mut failed, &raw const timeout) };
        if n < 0 {
            return Err(transport_error(unsafe { WSAGetLastError() }));
        }
        if n == 0 { return Ok(false); }
        // Winsock reports a completed nonblocking connect in writefds and
        // a failure in exceptfds. Query SO_ERROR only for the latter.
        if failed.count == 0 && writable.count == 1 { return Ok(true); }
        let mut code = 0i32;
        let mut len = size_of::<i32>() as i32;
        if unsafe { getsockopt(s, SOL_SOCKET, 0x1007, (&raw mut code).cast(), &raw mut len) } != 0 {
            return Err(transport_error(unsafe { WSAGetLastError() }));
        }
        Err(transport_error(code))
    })
}

// Keep Bluetooth sockets nonblocking for their lifetime. The RFCOMM provider
// need not implement SOL_SOCKET send/receive timeout options.
fn bounded_io(
    writing: bool,
    mut transfer: impl FnMut() -> Result<usize, i32>,
    mut wait: impl FnMut(Duration) -> Result<bool, String>,
) -> Result<usize, String> {
    let end = Instant::now() + Duration::from_millis(if writing { 1_000 } else { 250 });
    loop {
        match transfer() {
            Ok(0) => return Err("Watch closed RFCOMM link".into()),
            Ok(n) => return Ok(n),
            Err(10035) => {
                let left = end.saturating_duration_since(Instant::now());
                if left.is_zero() || !wait(left)? {
                    return if writing { Err("RFCOMM send timed out".into()) } else { Ok(0) };
                }
            }
            Err(WSAETIMEDOUT) if !writing => return Ok(0),
            Err(code) => {
                let action = if writing { "send" } else { "recv" };
                return Err(format!("RFCOMM {action} failed (WSA {code})"));
            }
        }
    }
}

fn socket_ready(s: usize, writing: bool, budget: Duration) -> Result<bool, String> {
    let mut set = SocketSet { count: 1, sockets: [s; 64] };
    let null = std::ptr::null_mut();
    let (read, write) = if writing { (null, &raw mut set) } else { (&raw mut set, null) };
    let timeout = TimeVal { seconds: budget.as_secs() as i32, micros: budget.subsec_micros() as i32 };
    let n = unsafe { select(0, read, write, null, &raw const timeout) };
    if n < 0 {
        return Err(format!("RFCOMM I/O failed (WSA {})", unsafe { WSAGetLastError() }));
    }
    Ok(n > 0)
}

fn transfer_count(n: i32) -> Result<usize, i32> {
    if n < 0 { Err(unsafe { WSAGetLastError() }) } else { Ok(n as usize) }
}

enum RfcommTransport {
    Local(usize),
    Bridge(crate::phone_bridge::BridgeRfcomm),
}

pub struct RfcommStream {
    transport: RfcommTransport,
}

impl RfcommStream {
    #[cfg(test)]
    pub(crate) fn isolated_wrist_fixture() -> Self {
        Self { transport: RfcommTransport::Local(INVALID_SOCKET) }
    }

    pub fn from_bridge(b: crate::phone_bridge::BridgeRfcomm) -> Self {
        Self { transport: RfcommTransport::Bridge(b) }
    }

    pub fn connect(mac: u64, gate: ConnectGate<'_>) -> Result<Self, String> {
        Self::connect_with_timeout(mac, gate, Duration::from_secs(15))
    }

    /// Post-pairing RFCOMM open with bounded retries.
    ///
    /// Windows often resolves `PairWithProtectionLevelAsync` (`BTHUSB #9`)
    /// 10–16 seconds before the dual-mode link key finishes settling (`BTHUSB #8`)
    /// and the watch accepts RFCOMM. Retrying cleanly for up to 35 seconds avoids
    /// timing out right before Windows completes the handshake.
    pub fn connect_after_repair(
        mac: u64,
        gate: ConnectGate<'_>,
        mut on_attempt: impl FnMut(u8),
    ) -> Result<Self, String> {
        gate.sleep(Duration::from_millis(1000))?;
        let overall_deadline = Instant::now() + Duration::from_secs(35);
        let mut last_err = String::new();
        let mut attempt = 1u8;
        loop {
            gate.check()?;
            let left = overall_deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(if last_err.is_empty() {
                    "RFCOMM connection timed out.".into()
                } else {
                    last_err
                });
            }
            on_attempt(attempt);
            let attempt_timeout = left.min(Duration::from_secs(10));
            match Self::connect_with_timeout(mac, gate, attempt_timeout) {
                Ok(stream) => return Ok(stream),
                Err(err) => {
                    if err == "Connection cancelled." || err == "Shutting down" {
                        return Err(err);
                    }
                    last_err = err;
                    let remain = overall_deadline.saturating_duration_since(Instant::now());
                    if remain <= Duration::from_millis(1500) {
                        return Err(last_err);
                    }
                    attempt = attempt.saturating_add(1);
                    gate.sleep(Duration::from_millis(1200))?;
                }
            }
        }
    }

    fn connect_with_timeout(
        mac: u64,
        gate: ConnectGate<'_>,
        timeout: Duration,
    ) -> Result<Self, String> {
        gate.check()?;
        unsafe {
            let mut wsa: WsaData = zeroed();
            let init = WSAStartup(0x0202, &raw mut wsa);
            if init != 0 { return Err(transport_error(init)); }
            let s = socket(i32::from(AF_BTH), SOCK_STREAM, BTHPROTO_RFCOMM);
            let stream = Self { transport: RfcommTransport::Local(s) };
            if s == INVALID_SOCKET { return Err(transport_error(WSAGetLastError())); }

            const FIONBIO: i32 = 0x8004_667e_u32 as i32;
            let mut nonblocking = 1u32;
            if ioctlsocket(s, FIONBIO, &raw mut nonblocking) != 0 {
                return Err(transport_error(WSAGetLastError()));
            }
            let addr = SockAddrBth { af: AF_BTH, bt_addr: mac, service_id: HUAWEI_RFCOMM_GUID, port: 0 };
            if connect(s, (&raw const addr).cast(), size_of::<SockAddrBth>() as i32) != 0 {
                let code = WSAGetLastError();
                if code != 10035 { return Err(transport_error(code)); } // WSAEWOULDBLOCK
                wait_for_socket(s, gate, timeout)?;
            }
            gate.check()?;
            Ok(stream)
        }
    }

    pub fn write_all(&self, mut data: &[u8]) -> Result<(), String> {
        match &self.transport {
            RfcommTransport::Bridge(b) => b.write_all(data),
            RfcommTransport::Local(sock) => {
                let s = *sock;
                while !data.is_empty() {
                    let n = bounded_io(
                        true,
                        || transfer_count(unsafe { send(s, data.as_ptr(), data.len().min(4096) as i32, 0) }),
                        |budget| socket_ready(s, true, budget),
                    )?;
                    data = data.get(n..).unwrap_or(&[]);
                }
                Ok(())
            }
        }
    }

    // The stream is nonblocking. Zero here is WSAEWOULDBLOCK, not a
    // successful zero-length write. The caller owns one absolute deadline.
    pub(crate) fn try_call_write(&self, data: &[u8]) -> Result<usize, ()> {
        match &self.transport {
            RfcommTransport::Bridge(b) => b.try_call_write(data),
            RfcommTransport::Local(sock) => {
                match transfer_count(unsafe { send(*sock, data.as_ptr(), data.len().min(4096) as i32, 0) }) {
                    Ok(0) => Err(()),
                    Ok(n) => Ok(n),
                    Err(10035) => Ok(0),
                    Err(_) => Err(()),
                }
            }
        }
    }
    pub(crate) fn call_writable(&self, budget: Duration) -> Result<(), ()> {
        match &self.transport {
            RfcommTransport::Bridge(b) => b.call_writable(budget),
            RfcommTransport::Local(sock) => socket_ready(*sock, true, budget).map(|_| ()).map_err(|_| ()),
        }
    }
    pub(crate) fn read_call(&self, buf: &mut [u8], budget: Duration) -> Result<usize, ()> {
        match &self.transport {
            RfcommTransport::Bridge(b) => b.read_call(buf, budget),
            RfcommTransport::Local(sock) => {
                if !socket_ready(*sock, false, budget).map_err(|_| ())? {
                    return Ok(0);
                }
                match transfer_count(unsafe { recv(*sock, buf.as_mut_ptr(), buf.len() as i32, 0) }) {
                    Ok(0) => Err(()),
                    Ok(n) => Ok(n),
                    Err(10035 | WSAETIMEDOUT) => Ok(0),
                    Err(_) => Err(()),
                }
            }
        }
    }

    pub fn read_chunk(&self, buf: &mut [u8]) -> Result<usize, String> {
        match &self.transport {
            RfcommTransport::Bridge(b) => b.read_chunk(buf),
            RfcommTransport::Local(sock) => {
                let s = *sock;
                bounded_io(
                    false,
                    || transfer_count(unsafe { recv(s, buf.as_mut_ptr(), buf.len() as i32, 0) }),
                    |budget| socket_ready(s, false, budget),
                )
            }
        }
    }

    pub fn close_now(self) {
        drop(self);
    }
}

impl Drop for RfcommStream {
    fn drop(&mut self) {
        if let RfcommTransport::Local(sock) = self.transport {
            unsafe {
                if sock != INVALID_SOCKET { let _ = closesocket(sock); }
                let _ = WSACleanup();
            }
        }
    }
}

fn windows_error(e: windows::core::Error) -> String {
    // Don't put arbitrary device names, identities or keys into logs.
    format!("Windows pairing failed: Bluetooth operation 0x{:08X}.", e.code().0)
}

// windows-future is transitive. All generated IAsyncOperation<T> handles
// expose Status, Cancel and GetResults, without a blocking join or helpers.
macro_rules! windows_result {
    ($gate:expr, $operation:expr, $seconds:expr) => {{
        $gate.check()?;
        let op = $operation.map_err(windows_error)?;
        let wait = $gate.wait(Duration::from_secs($seconds), "Windows pairing failed", || {
            // Windows.Foundation.AsyncStatus.Started == 0.
            op.Status().map(|status| status.0 != 0).map_err(windows_error)
        });
        if let Err(e) = wait {
            let _ = op.Cancel();
            return Err(e);
        }
        op.GetResults().map_err(windows_error)?
    }};
}

pub(crate) fn is_watch_d3(name: &str) -> bool {
    let normalized = name.to_ascii_lowercase();
    normalized.split_once("watch d3").is_some_and(|(vendor, rest)| {
        matches!(vendor.trim(),""|"huawei") && !rest.starts_with(|c: char| c.is_alphanumeric())
    })
}

pub(crate) fn is_huawei_watch(name: &str) -> bool {
    if is_watch_d3(name) {
        return true;
    }
    let low = name.to_ascii_lowercase();
    low.contains("huawei watch")
        || low.contains("huawei band")
        || low.contains("watch gt")
        || low.contains("watch fit")
        || low.contains("watch ultimate")
}

/// Lists all paired Huawei watches/bands in Windows Classic Bluetooth (Watch D3 prioritized first).
pub fn list_paired_huawei_watches() -> Vec<(u64, String)> {
    let mut out = Vec::new();
    let Ok(selector) = BluetoothDevice::GetDeviceSelectorFromPairingState(true) else {
        return out;
    };
    let Ok(op) = DeviceInformation::FindAllAsyncAqsFilter(&selector) else {
        return out;
    };
    let Ok(list) = op.join() else {
        return out;
    };
    let count = list.Size().unwrap_or(0);
    for i in 0..count {
        let Ok(info) = list.GetAt(i) else { continue };
        let Ok(name_h) = info.Name() else { continue };
        let name = name_h.to_string();
        if !is_huawei_watch(&name) {
            continue;
        }
        let Ok(id) = info.Id() else { continue };
        let Ok(dev_op) = BluetoothDevice::FromIdAsync(&id) else { continue };
        let Ok(device) = dev_op.join() else { continue };
        let mac = device.BluetoothAddress().unwrap_or(0);
        if mac != 0 && !out.iter().any(|(m, _)| *m == mac) {
            out.push((mac, name));
        }
    }
    // Prioritize Watch D3 first, then alphabetical for stable picker order.
    out.sort_by(|a, b| {
        let a_d3 = is_watch_d3(&a.1);
        let b_d3 = is_watch_d3(&b.1);
        b_d3.cmp(&a_d3).then_with(|| a.1.cmp(&b.1))
    });
    out
}

pub fn find_paired_d3(gate: ConnectGate<'_>) -> Result<(u64, String), String> {
    let selector = BluetoothDevice::GetDeviceSelectorFromPairingState(true).map_err(windows_error)?;
    let list = windows_result!(gate, DeviceInformation::FindAllAsyncAqsFilter(&selector), 6);
    let mut d3_target: Option<(u64, String)> = None;
    let mut huawei_other: Option<(u64, String)> = None;
    for i in 0..list.Size().map_err(windows_error)? {
        let info = list.GetAt(i).map_err(windows_error)?;
        let name = info.Name().map_err(windows_error)?.to_string();
        if !is_huawei_watch(&name) { continue; }
        let id = info.Id().map_err(windows_error)?;
        let device = windows_result!(gate, BluetoothDevice::FromIdAsync(&id), 6);
        let mac = device.BluetoothAddress().map_err(windows_error)?;
        if mac == 0 { continue; }
        if is_watch_d3(&name) {
            if let Some((other, _)) = &d3_target && *other != mac {
                return Err("Windows pairing failed: more than one Watch D3. Select the intended watch on Connection.".into());
            }
            d3_target = Some((mac, name));
        } else if huawei_other.is_none() {
            huawei_other = Some((mac, name));
        }
    }
    d3_target
        .or(huawei_other)
        .ok_or_else(|| "Windows pairing failed: no paired Huawei Watch found. Add it in Windows Bluetooth first.".into())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum BondRoute { Reuse, AskWindows, NeedsUser, Unavailable }

fn bond_route(paired: bool, can_pair: bool, explicit: bool) -> BondRoute {
    match (paired, can_pair, explicit) {
        (true, _, _) => BondRoute::Reuse,
        (false, _, false) => BondRoute::NeedsUser,
        (false, true, true) => BondRoute::AskWindows,
        (false, false, true) => BondRoute::Unavailable,
    }
}

fn pair_error(status: DevicePairingResultStatus) -> String {
    use DevicePairingResultStatus as S;
    let hint = match status {
        S::AuthenticationFailure => "authentication failed",
        S::AuthenticationTimeout => "confirmation timed out",
        S::PairingCanceled => "cancelled in Windows",
        S::TooManyConnections | S::RemoteDeviceHasAssociation => "another connection is active; check the watch or phone",
        S::OperationAlreadyInProgress => "another request is already in progress",
        S::AccessDenied => "Bluetooth access was denied",
        S::ConnectionRejected => "the watch rejected the connection",
        S::NotReadyToPair => "the watch is not ready",
        _ => "check the watch in Windows Bluetooth settings",
    };
    format!("Windows pairing failed: {hint} ({}).", status.0)
}

#[link(name = "bthprops")]
unsafe extern "system" {
    fn BluetoothRemoveDevice(address: *const u64) -> u32;
    fn BluetoothGetDeviceInfo(radio: isize, info: *mut BluetoothDeviceInfo) -> u32;
    fn BluetoothFindFirstDevice(
        params: *const BluetoothDeviceSearchParams,
        info: *mut BluetoothDeviceInfo,
    ) -> isize;
    fn BluetoothFindDeviceClose(handle: isize) -> i32;
}

#[repr(C)]
struct BluetoothDeviceSearchParams {
    size: u32,
    return_authenticated: i32,
    return_remembered: i32,
    return_unknown: i32,
    return_connected: i32,
    issue_inquiry: i32,
    timeout_multiplier: u8,
    radio: isize,
}

#[repr(C)]
struct BluetoothDeviceInfo {
    size: u32,
    address: u64,
    class_of_device: u32,
    connected: i32,
    remembered: i32,
    authenticated: i32,
    last_seen: [u16; 8],
    last_used: [u16; 8],
    name: [u16; 248],
}

fn remove_bluetooth_device_win32(mac: u64) -> bool {
    let addr = mac;
    // ERROR_SUCCESS (0) means BTHPORT flushed the stored Classic + CTKD link keys.
    unsafe { BluetoothRemoveDevice(&raw const addr) == 0 }
}

/// Checks `bthport.sys` directly for a real Classic link key (`fAuthenticated != 0`),
/// distinguishing a full link-key bond (`BTHUSB #8`) from a keyless personal entry (`BTHUSB #9`).
fn is_classic_authenticated(mac: u64) -> bool {
    let mut info: BluetoothDeviceInfo = unsafe { zeroed() };
    info.size = size_of::<BluetoothDeviceInfo>() as u32;
    info.address = mac;
    unsafe { BluetoothGetDeviceInfo(0, &raw mut info) == 0 && info.authenticated != 0 }
}

/// Runs a short Classic BR/EDR Bluetooth inquiry (~2.5s) so Windows refreshes
/// nearby radio presence instead of trying to pair against a stale cached MAC.
fn refresh_classic_inquiry() {
    let params = BluetoothDeviceSearchParams {
        size: size_of::<BluetoothDeviceSearchParams>() as u32,
        return_authenticated: 1,
        return_remembered: 1,
        return_unknown: 1,
        return_connected: 1,
        issue_inquiry: 1,
        timeout_multiplier: 2,
        radio: 0,
    };
    let mut info: BluetoothDeviceInfo = unsafe { zeroed() };
    info.size = size_of::<BluetoothDeviceInfo>() as u32;
    let handle = unsafe { BluetoothFindFirstDevice(&raw const params, &raw mut info) };
    if handle != 0 {
        unsafe {
            let _ = BluetoothFindDeviceClose(handle);
        }
    }
}

fn pair_custom_level(
    pairing: &DeviceInformationPairing,
    level: DevicePairingProtectionLevel,
    gate: ConnectGate<'_>,
    notified: &mut Option<impl FnOnce()>,
) -> Result<DevicePairingResultStatus, String> {
    gate.check()?;
    let custom = pairing.Custom().map_err(windows_error)?;
    let handler = TypedEventHandler::new(
        |_, args: windows::core::Ref<DevicePairingRequestedEventArgs>| {
            if let Some(a) = args.as_ref() {
                let kind = a.PairingKind().unwrap_or(DevicePairingKinds::None);
                if matches!(
                    kind,
                    DevicePairingKinds::ConfirmPinMatch | DevicePairingKinds::ConfirmOnly
                ) {
                    let _ = a.Accept();
                }
            }
            Ok(())
        },
    );
    let token = custom.PairingRequested(&handler).map_err(windows_error)?;
    let custom_res = (|| {
        let pending = custom.PairWithProtectionLevelAsync(
            DevicePairingKinds::ConfirmPinMatch | DevicePairingKinds::ConfirmOnly,
            level,
        );
        if pending.is_ok()
            && let Some(cb) = notified.take()
        {
            cb();
        }
        let op = pending.map_err(windows_error)?;
        let wait = gate.wait(Duration::from_secs(35), "Windows pairing failed", || {
            op.Status().map(|s| s.0 != 0).map_err(windows_error)
        });
        if let Err(e) = wait {
            let _ = op.Cancel();
            return Err(e);
        }
        op.GetResults()
            .map_err(windows_error)?
            .Status()
            .map_err(windows_error)
    })();
    let _ = custom.RemovePairingRequested(token);
    custom_res
}

fn pair_classic_windows(
    mac: u64,
    pairing: &DeviceInformationPairing,
    gate: ConnectGate<'_>,
    on_windows_pair: impl FnOnce(),
) -> Result<DevicePairingResultStatus, String> {
    // Request Encryption protection FIRST (not Default): on Windows 11, Default
    // can silently add Watch D3 as a keyless personal device (BTHUSB #9) with
    // no link key, which fails RFCOMM with BTHUSB #16. Encryption forces real
    // SSP link-key negotiation (BTHUSB #8) matching Windows Settings.
    let mut notified = Some(on_windows_pair);
    let status = pair_custom_level(
        pairing,
        DevicePairingProtectionLevel::Encryption,
        gate,
        &mut notified,
    )?;
    let status = if status == DevicePairingResultStatus::ProtectionLevelCouldNotBeMet {
        pair_custom_level(
            pairing,
            DevicePairingProtectionLevel::EncryptionAndAuthentication,
            gate,
            &mut notified,
        )?
    } else {
        status
    };
    if status == DevicePairingResultStatus::Paired
        || status == DevicePairingResultStatus::AlreadyPaired
    {
        // Wait up to 18s for BTHPORT to finish recording the Classic link key
        // (BTHUSB #8) rather than immediately failing against a BTHUSB #9 entry.
        let key_deadline = Instant::now() + Duration::from_secs(18);
        while !is_classic_authenticated(mac) {
            gate.check()?;
            if Instant::now() >= key_deadline {
                return Err(
                    "Windows pairing failed: Watch D3 was added without a link key. Pair Watch D3 in Windows Bluetooth first."
                        .into(),
                );
            }
            gate.sleep(Duration::from_millis(300))?;
        }
    }
    Ok(status)
}

/// Classic is required for RFCOMM. A BLE bond is neither proof of Classic
/// pairing nor a reason to remove a working Classic bond. Never invoke a BLE
/// companion unpair on dual-mode CTKD watches: Windows 11 `bthport.sys`
/// deletes the shared link key (`BTHUSB Event 10`) while leaving `BTHENUM`
/// paired, which causes `BTHUSB Event 16` on the next reconnect.
pub fn ensure_os_paired(
    mac: u64, explicit: bool, gate: ConnectGate<'_>, on_windows_pair: impl FnOnce(),
) -> Result<String, String> {
    let device = windows_result!(gate, BluetoothDevice::FromBluetoothAddressAsync(mac), 8);
    if device.BluetoothAddress().map_err(windows_error)? != mac {
        return Err("Windows pairing failed: the selected D3 is unavailable.".into());
    }
    let info = device.DeviceInformation().map_err(windows_error)?;
    let paired_name = info.Name().map_err(windows_error)?.to_string();
    if !is_watch_d3(&paired_name) {
        return Err("Windows pairing failed: select Watch D3 in Windows Bluetooth first.".into());
    }
    let pairing = info.Pairing().map_err(windows_error)?;
    let paired = pairing.IsPaired().map_err(windows_error)?;
    let can_pair = !paired && explicit && pairing.CanPair().map_err(windows_error)?;
    match bond_route(paired, can_pair, explicit) {
        BondRoute::Reuse => return Ok(paired_name),
        BondRoute::NeedsUser => return Err("Windows pairing failed: D3 is not paired. Choose Pair watch.".into()),
        BondRoute::Unavailable => return Err("Windows pairing failed: add Watch D3 in Windows Bluetooth first.".into()),
        BondRoute::AskWindows => {}
    }
    gate.check()?;
    let status = pair_classic_windows(mac, &pairing, gate, on_windows_pair)?;
    if status != DevicePairingResultStatus::Paired && status != DevicePairingResultStatus::AlreadyPaired {
        return Err(pair_error(status));
    }
    Ok(paired_name)
}

/// Explicit user-triggered Windows Bluetooth repair for a broken Classic link key
/// (`BTHUSB Event 16` / `WSA 10051`). Atomically removes the stale Windows bond
/// for this verified Watch D3 MAC only, refreshes nearby Classic discovery, and
/// re-pairs Classic BR/EDR while keeping the saved Pulse HiChain token and the
/// healthy CTKD pair intact.
pub fn repair_os_pairing(
    mac: u64,
    gate: ConnectGate<'_>,
    mut on_stage: impl FnMut(&str, bool),
) -> Result<String, String> {
    gate.check()?;
    let device = windows_result!(gate, BluetoothDevice::FromBluetoothAddressAsync(mac), 8);
    if device.BluetoothAddress().map_err(windows_error)? != mac {
        return Err("Windows pairing failed: the selected D3 is unavailable.".into());
    }
    let info = device.DeviceInformation().map_err(windows_error)?;
    let paired_name = info.Name().map_err(windows_error)?.to_string();
    if !is_watch_d3(&paired_name) {
        return Err("Windows pairing failed: select Watch D3 in Windows Bluetooth first.".into());
    }

    on_stage("Resetting old Windows Bluetooth pairing…", false);
    let mut did_unpair = false;
    // Purge any stale BLE companion bond STRICTLY BEFORE removing Classic and
    // re-pairing so an older BTHLE LTK cannot collide with the fresh Classic
    // CTKD key. Never unpair BLE *after* pairing Classic (causes BTHUSB #10).
    if let Ok(le_dev) = (|| -> Result<BluetoothLEDevice, String> {
        Ok(windows_result!(gate, BluetoothLEDevice::FromBluetoothAddressAsync(mac), 5))
    })() && le_dev.BluetoothAddress().unwrap_or(0) == mac
        && let Ok(le_info) = le_dev.DeviceInformation()
        && let Ok(le_pair) = le_info.Pairing()
        && le_pair.IsPaired().unwrap_or(false)
    {
        let _ = (|| -> Result<(), String> {
            let _ = windows_result!(gate, le_pair.UnpairAsync(), 6);
            Ok(())
        })();
        did_unpair = true;
    }

    let pairing = info.Pairing().map_err(windows_error)?;
    if pairing.IsPaired().map_err(windows_error)? {
        let _ = windows_result!(gate, pairing.UnpairAsync(), 8);
        did_unpair = true;
    }
    drop(pairing);
    drop(info);
    drop(device);

    if remove_bluetooth_device_win32(mac) {
        did_unpair = true;
    }
    if did_unpair {
        gate.sleep(Duration::from_millis(1500))?;
    }

    gate.check()?;
    on_stage("Scanning nearby Bluetooth for Watch D3…", false);
    refresh_classic_inquiry();
    gate.check()?;

    // Re-query the Classic device until BTHPORT exposes a fresh pairable endpoint.
    let mut ready_pairing = None;
    let mut final_name = paired_name;
    for attempt in 0..8u8 {
        gate.check()?;
        if attempt == 4 {
            refresh_classic_inquiry();
            gate.check()?;
        }
        if let Ok(dev) = (|| -> Result<BluetoothDevice, String> {
            Ok(windows_result!(gate, BluetoothDevice::FromBluetoothAddressAsync(mac), 6))
        })() && dev.BluetoothAddress().unwrap_or(0) == mac
            && let Ok(di) = dev.DeviceInformation()
            && let Ok(name) = di.Name().map(|n| n.to_string())
            && is_watch_d3(&name)
            && let Ok(p) = di.Pairing()
        {
            final_name = name;
            if p.IsPaired().unwrap_or(false) && is_classic_authenticated(mac) {
                return Ok(final_name);
            }
            if p.CanPair().unwrap_or(false) {
                ready_pairing = Some(p);
                break;
            }
        }
        if attempt < 7 {
            gate.sleep(Duration::from_millis(700))?;
        }
    }

    let Some(pairing) = ready_pairing else {
        return Err("Windows pairing failed: add Watch D3 in Windows Bluetooth first.".into());
    };
    let status = pair_classic_windows(mac, &pairing, gate, || on_stage("", true))?;
    if status != DevicePairingResultStatus::Paired && status != DevicePairingResultStatus::AlreadyPaired {
        return Err(pair_error(status));
    }
    Ok(final_name)
}

// ---------------------------------------------------------------------------
// Native File Picker (`comdlg32.dll`)
// ---------------------------------------------------------------------------

#[repr(C)]
struct OpenFileNameW {
    struct_size: u32,
    owner: isize,
    instance: isize,
    filter: *const u16,
    custom_filter: *mut u16,
    max_custom: u32,
    filter_idx: u32,
    file: *mut u16,
    max_file: u32,
    file_title: *mut u16,
    max_title: u32,
    init_dir: *const u16,
    title: *const u16,
    flags: u32,
    file_off: u16,
    ext_off: u16,
    def_ext: *const u16,
    cust_data: isize,
    hook: usize,
    template: *const u16,
    pv_res: *mut c_void,
    dw_res: u32,
    flags_ex: u32,
}

#[link(name = "comdlg32")]
unsafe extern "system" {
    fn GetOpenFileNameW(ofn: *mut OpenFileNameW) -> i32;
    #[cfg(not(feature="study"))]
    fn GetSaveFileNameW(ofn: *mut OpenFileNameW) -> i32;
}

#[cfg(not(feature="study"))]
pub(crate) fn pick_bug_report_destination(owner: isize) -> Option<std::path::PathBuf> {
    let title: Vec<u16> = "Save Pulse bug report (nothing will be sent)\0".encode_utf16().collect();
    let filter: Vec<u16> = "JSON bug report\0*.json\0\0".encode_utf16().collect();
    let ext: Vec<u16> = "json\0".encode_utf16().collect();
    let mut buffer = vec![0u16; 4096];
    for (out, ch) in buffer.iter_mut().zip("Nyades Pulse Bug Report.json".encode_utf16()) { *out = ch; }
    let mut info: OpenFileNameW = unsafe { zeroed() };
    info.struct_size = size_of::<OpenFileNameW>() as u32;
    info.owner = owner;
    info.title = title.as_ptr();
    info.filter = filter.as_ptr();
    info.filter_idx = 1;
    info.def_ext = ext.as_ptr();
    info.file = buffer.as_mut_ptr();
    info.max_file = buffer.len() as u32;
    info.flags = 0x0008_0000 | 0x0000_0800 | 0x0000_0008 | 0x0010_0000;
    if unsafe { GetSaveFileNameW(&raw mut info) } == 0 { return None; }
    let n=buffer.iter().position(|&x| x == 0)?;
    let wide = buffer.get(..n)?;
    use std::os::windows::ffi::OsStringExt;
    let path=std::path::PathBuf::from(std::ffi::OsString::from_wide(wide));
    path.is_absolute().then_some(path)
}

pub fn pick_file(owner: isize, title: &str, filters: &[(&str, &str)]) -> Option<String> {
    let mut fbuf: Vec<u16> = Vec::new();
    for (desc, pat) in filters {
        fbuf.extend(desc.encode_utf16());
        fbuf.push(0);
        fbuf.extend(pat.encode_utf16());
        fbuf.push(0);
    }
    fbuf.push(0);
    let tbuf: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
    let mut out = vec![0u16; 4096];
    let mut ofn: OpenFileNameW = unsafe { zeroed() };
    ofn.struct_size = size_of::<OpenFileNameW>() as u32;
    ofn.owner = owner;
    ofn.filter = fbuf.as_ptr();
    ofn.file = out.as_mut_ptr();
    ofn.max_file = out.len() as u32;
    ofn.title = tbuf.as_ptr();
    ofn.flags = 0x0008_0000 | 0x0000_1000 | 0x0000_0008;
    let ok = unsafe { GetOpenFileNameW(&raw mut ofn) != 0 };
    if !ok {
        return None;
    }
    let end = out.iter().position(|&c| c == 0).unwrap_or(out.len());
    out.get(..end).map(String::from_utf16_lossy)
}

#[cfg(not(feature = "study"))]
pub fn save_file(
    owner: isize,
    title: &str,
    default_name: &str,
    filters: &[(&str, &str)],
    def_ext: &str,
) -> Option<String> {
    let mut fbuf: Vec<u16> = Vec::new();
    for (desc, pat) in filters {
        fbuf.extend(desc.encode_utf16());
        fbuf.push(0);
        fbuf.extend(pat.encode_utf16());
        fbuf.push(0);
    }
    fbuf.push(0);
    let tbuf: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
    let ebuf: Vec<u16> = def_ext.encode_utf16().chain(Some(0)).collect();
    let mut out = vec![0u16; 4096];
    for (dst, ch) in out.iter_mut().zip(default_name.encode_utf16()) {
        *dst = ch;
    }
    let mut ofn: OpenFileNameW = unsafe { zeroed() };
    ofn.struct_size = size_of::<OpenFileNameW>() as u32;
    ofn.owner = owner;
    ofn.filter = fbuf.as_ptr();
    ofn.filter_idx = 1;
    ofn.def_ext = ebuf.as_ptr();
    ofn.file = out.as_mut_ptr();
    ofn.max_file = out.len() as u32;
    ofn.title = tbuf.as_ptr();
    ofn.flags = 0x0008_0000 | 0x0000_0800 | 0x0000_0008 | 0x0000_0002;
    if unsafe { GetSaveFileNameW(&raw mut ofn) } == 0 {
        return None;
    }
    let end = out.iter().position(|&c| c == 0).unwrap_or(out.len());
    out.get(..end).map(String::from_utf16_lossy)
}

pub(crate) fn find_newest_image_in_roots(roots: &[std::path::PathBuf]) -> Option<String> {
    let mut best: Option<(std::time::SystemTime, std::path::PathBuf)> = None;
    let is_img = |p: &Path| {
        p.extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "png" | "jpg" | "jpeg" | "webp"))
    };
    let visit_dir = |dir: &Path, depth: u8, best: &mut Option<(std::time::SystemTime, std::path::PathBuf)>| {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        let mut subdirs = Vec::new();
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file() && is_img(&p) {
                if let Ok(m) = entry.metadata().and_then(|md| md.modified()) {
                    if best.as_ref().is_none_or(|(t, _)| m > *t) {
                        *best = Some((m, p));
                    }
                }
            } else if depth == 0 && p.is_dir() {
                subdirs.push(p);
            }
        }
        if depth == 0 {
            for sub in subdirs {
                let Ok(sub_entries) = std::fs::read_dir(&sub) else { continue };
                for entry in sub_entries.flatten() {
                    let p = entry.path();
                    if p.is_file() && is_img(&p) {
                        if let Ok(m) = entry.metadata().and_then(|md| md.modified()) {
                            if best.as_ref().is_none_or(|(t, _)| m > *t) {
                                *best = Some((m, p));
                            }
                        }
                    }
                }
            }
        }
    };
    for root in roots {
        if root.is_dir() {
            visit_dir(root, 0, &mut best);
        }
    }
    best.map(|(_, p)| p.to_string_lossy().into_owned())
}

/// Scans standard VRChat screenshot folders (`Pictures\VRChat` and `OneDrive\Pictures\VRChat`,
/// including `YYYY-MM` subfolders) and returns the newest `.png`/`.jpg`/`.webp` screenshot path.
pub fn latest_vrchat_photo() -> Option<String> {
    let mut roots = Vec::new();
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let base = std::path::PathBuf::from(profile);
        roots.push(base.join("Pictures").join("VRChat"));
        roots.push(base.join("OneDrive").join("Pictures").join("VRChat"));
    }
    if let Ok(od) = std::env::var("OneDrive") {
        roots.push(std::path::PathBuf::from(od).join("Pictures").join("VRChat"));
    }
    find_newest_image_in_roots(&roots)
}

// ---------------------------------------------------------------------------
// WIC Image Loader + Crop/Zoom + Built-In Nyades + `.hwt` Preview + Video (`ffmpeg`)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CropSpec {
    pub zoom: f32,
    pub pan_x: f32,
    pub pan_y: f32,
}

impl Default for CropSpec {
    fn default() -> Self {
        Self { zoom: 1.0, pan_x: 0.0, pan_y: 0.0 }
    }
}

pub fn compute_crop_box(sw: u32, sh: u32, tw: u32, th: u32, crop: CropSpec) -> (u32, u32, u32, u32) {
    let target_ar = f64::from(tw.max(1)) / f64::from(th.max(1));
    let src_ar = f64::from(sw.max(1)) / f64::from(sh.max(1));
    let (base_w, base_h) = if src_ar > target_ar {
        ((f64::from(sh) * target_ar).round().max(1.0), f64::from(sh))
    } else {
        (f64::from(sw), (f64::from(sw) / target_ar).round().max(1.0))
    };
    let z = f64::from(crop.zoom.clamp(1.0, 4.0));
    let cw = ((base_w / z).round() as u32).clamp(1, sw.max(1));
    let ch = ((base_h / z).round() as u32).clamp(1, sh.max(1));
    let max_x = sw.saturating_sub(cw);
    let max_y = sh.saturating_sub(ch);
    let fx = f64::from(f32::midpoint(crop.pan_x.clamp(-1.0, 1.0), 1.0));
    let fy = f64::from(f32::midpoint(crop.pan_y.clamp(-1.0, 1.0), 1.0));
    let cx = ((f64::from(max_x) * fx).round() as u32).min(max_x);
    let cy = ((f64::from(max_y) * fy).round() as u32).min(max_y);
    (cx, cy, cw, ch)
}

pub fn load_image_bgra_crop(path: &Path, tw: u32, th: u32, crop: CropSpec) -> Result<Vec<u8>, String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| format!("WIC init: {e}"))?;
        let wide = HSTRING::from(path.to_string_lossy().as_ref());
        let dec = factory
            .CreateDecoderFromFilename(PCWSTR(wide.as_ptr()), None, windows::Win32::Foundation::GENERIC_READ, WICDecodeMetadataCacheOnDemand)
            .map_err(|e| format!("Open image: {e}"))?;
        let frame = dec.GetFrame(0).map_err(|e| format!("Decode frame: {e}"))?;
        let (mut sw, mut sh) = (0u32, 0u32);
        frame.GetSize(&raw mut sw, &raw mut sh).map_err(|e| format!("Image size: {e}"))?;
        if sw == 0 || sh == 0 {
            return Err("Image has zero size".into());
        }
        let (cx, cy, cw, ch) = compute_crop_box(sw, sh, tw, th, crop);
        let clipper: IWICBitmapClipper = factory.CreateBitmapClipper().map_err(|e| e.to_string())?;
        let rect = WICRect { X: cx as i32, Y: cy as i32, Width: cw as i32, Height: ch as i32 };
        clipper.Initialize(&frame, &raw const rect).map_err(|e| e.to_string())?;
        let scaler = factory.CreateBitmapScaler().map_err(|e| e.to_string())?;
        scaler.Initialize(&clipper, tw, th, WICBitmapInterpolationModeFant).map_err(|e| e.to_string())?;
        let conv: IWICFormatConverter = factory.CreateFormatConverter().map_err(|e| e.to_string())?;
        let src: IWICBitmapSource = scaler.cast().map_err(|e| e.to_string())?;
        conv.Initialize(&src, &GUID_WICPixelFormat32bppBGRA, windows::Win32::Graphics::Imaging::WICBitmapDitherTypeNone, None, 0.0, windows::Win32::Graphics::Imaging::WICBitmapPaletteTypeCustom)
            .map_err(|e| e.to_string())?;
        let stride = tw * 4;
        let mut buf = vec![0u8; (stride * th) as usize];
        conv.CopyPixels(std::ptr::null(), stride, &mut buf).map_err(|e| e.to_string())?;
        Ok(buf)
    }
}

/// Decodes a source image once (downscaled to max 1024px side) for instant 60 FPS live crop/pan preview.
pub fn load_image_bgra_source(path: &Path) -> Result<(u32, u32, Vec<u8>), String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| format!("WIC init: {e}"))?;
        let wide = HSTRING::from(path.to_string_lossy().as_ref());
        let dec = factory
            .CreateDecoderFromFilename(PCWSTR(wide.as_ptr()), None, windows::Win32::Foundation::GENERIC_READ, WICDecodeMetadataCacheOnDemand)
            .map_err(|e| format!("Open image: {e}"))?;
        let frame = dec.GetFrame(0).map_err(|e| format!("Decode frame: {e}"))?;
        let (mut sw, mut sh) = (0u32, 0u32);
        frame.GetSize(&raw mut sw, &raw mut sh).map_err(|e| format!("Image size: {e}"))?;
        if sw == 0 || sh == 0 {
            return Err("Image has zero size".into());
        }
        let max_side = sw.max(sh);
        let (dw, dh) = if max_side > 1024 {
            let s = 1024.0 / f64::from(max_side);
            (((f64::from(sw) * s).round() as u32).max(1), ((f64::from(sh) * s).round() as u32).max(1))
        } else {
            (sw, sh)
        };
        let scaler = factory.CreateBitmapScaler().map_err(|e| e.to_string())?;
        scaler.Initialize(&frame, dw, dh, WICBitmapInterpolationModeFant).map_err(|e| e.to_string())?;
        let conv: IWICFormatConverter = factory.CreateFormatConverter().map_err(|e| e.to_string())?;
        let src: IWICBitmapSource = scaler.cast().map_err(|e| e.to_string())?;
        conv.Initialize(&src, &GUID_WICPixelFormat32bppBGRA, windows::Win32::Graphics::Imaging::WICBitmapDitherTypeNone, None, 0.0, windows::Win32::Graphics::Imaging::WICBitmapPaletteTypeCustom)
            .map_err(|e| e.to_string())?;
        let stride = dw * 4;
        let mut buf = vec![0u8; (stride * dh) as usize];
        conv.CopyPixels(std::ptr::null(), stride, &mut buf).map_err(|e| e.to_string())?;
        Ok((dw, dh, buf))
    }
}

/// Fast crop+resample from an in-memory BGRA source buffer for live interactive pan/zoom preview.
pub fn crop_resample_bgra(sw: u32, sh: u32, src: &[u8], tw: u32, th: u32, crop: CropSpec) -> Vec<u8> {
    let mut out = vec![0u8; (tw as usize) * (th as usize) * 4];
    if sw == 0 || sh == 0 || tw == 0 || th == 0 || src.len() < (sw as usize) * (sh as usize) * 4 {
        return out;
    }
    let (cx, cy, cw, ch) = compute_crop_box(sw, sh, tw, th, crop);
    let sw_u = sw as usize;
    let tw_u = tw as usize;
    for dy in 0..th {
        let sy = (cy + ((u64::from(dy) * u64::from(ch)) / u64::from(th)) as u32).min(sh - 1) as usize;
        for dx in 0..tw {
            let sx = (cx + ((u64::from(dx) * u64::from(cw)) / u64::from(tw)) as u32).min(sw - 1) as usize;
            let si = (sy * sw_u + sx) * 4;
            let di = (dy as usize * tw_u + dx as usize) * 4;
            if let (Some(sp), Some(dp)) = (src.get(si..si + 4), out.get_mut(di..di + 4)) {
                dp.copy_from_slice(sp);
            }
        }
    }
    out
}

pub fn generate_nyades_bgra(width: u32, height: u32) -> Vec<u8> {
    let mut out = vec![0u8; (width * height * 4) as usize];
    let (cx, cy) = (width as f32 * 0.5, height as f32 * 0.52);
    for y in 0..height {
        let fy = y as f32 / height.max(1) as f32;
        for x in 0..width {
            let fx = x as f32 / width.max(1) as f32;
            let dx = (x as f32 - cx) / (width as f32 * 0.5);
            let dy = (y as f32 - cy) / (height as f32 * 0.5);
            let glow = (1.0 - (dx * dx + dy * dy).sqrt().min(1.0)).powf(2.0);
            let red = (14.0 + 46.0 * fy + 165.0 * glow).min(255.0) as u8;
            let green = (10.0 + 18.0 * fx + 85.0 * glow).min(255.0) as u8;
            let blue = (28.0 + 54.0 * (1.0 - fy) + 195.0 * glow).min(255.0) as u8;
            let off = ((y * width + x) * 4) as usize;
            if let Some(px) = out.get_mut(off..off + 4) {
                px.copy_from_slice(&[blue, green, red, 255]);
            }
        }
    }
    out
}

fn read_zip_entries(bytes: &[u8]) -> Vec<(String, u16, usize, usize)> {
    let mut entries = Vec::new();
    let mut i = 0usize;
    while i + 30 <= bytes.len() {
        if bytes.get(i..i + 4) != Some(b"PK\x03\x04") {
            break;
        }
        let u16_at = |o: usize| -> u16 {
            bytes.get(o..o + 2).and_then(|s| <[u8; 2]>::try_from(s).ok()).map_or(0, u16::from_le_bytes)
        };
        let u32_at = |o: usize| -> u32 {
            bytes.get(o..o + 4).and_then(|s| <[u8; 4]>::try_from(s).ok()).map_or(0, u32::from_le_bytes)
        };
        let method = u16_at(i + 8);
        let csize = u32_at(i + 18) as usize;
        let nlen = usize::from(u16_at(i + 26));
        let xlen = usize::from(u16_at(i + 28));
        let start = i + 30 + nlen + xlen;
        let end = start.saturating_add(csize);
        let name = bytes.get(i + 30..i + 30 + nlen).map(|s| String::from_utf8_lossy(s).into_owned()).unwrap_or_default();
        if end <= bytes.len() {
            entries.push((name, method, start, end));
        }
        if end <= i {
            break;
        }
        i = end;
    }
    entries
}

fn inflate_zip_entry(bytes: &[u8], method: u16, start: usize, end: usize) -> Result<Vec<u8>, String> {
    let payload = bytes.get(start..end).ok_or("Truncated ZIP entry")?;
    match method {
        0 => Ok(payload.to_vec()),
        8 => miniz_oxide::inflate::decompress_to_vec(payload).map_err(|e| format!("Deflate: {e:?}")),
        m => Err(format!("Unsupported ZIP method {m}")),
    }
}

pub fn extract_watchface_bin(path: &Path) -> Result<Vec<u8>, String> {
    let bytes = fs::read(path).map_err(|e| format!("Read {}: {e}", path.display()))?;
    if !bytes.starts_with(b"PK\x03\x04") {
        return Ok(bytes);
    }
    for (name, method, start, end) in read_zip_entries(&bytes) {
        let low = name.to_ascii_lowercase();
        if low.ends_with("watchface.bin") || low == "com.huawei.watchface" {
            let inner = inflate_zip_entry(&bytes, method, start, end)?;
            if inner.starts_with(b"PK\x03\x04") {
                for (iname, imethod, istart, iend) in read_zip_entries(&inner) {
                    if iname.to_ascii_lowercase().ends_with("watchface.bin") {
                        return inflate_zip_entry(&inner, imethod, istart, iend);
                    }
                }
            } else {
                return Ok(inner);
            }
        }
    }
    Err("No watchface.bin found inside .hwt archive".into())
}

#[derive(Clone, Debug, Default)]
pub struct HwtPreview {
    pub title: String,
    pub screen: String,
    pub bgra: Vec<u8>,
}

fn xml_tag_text(xml: &str, tag: &str) -> String {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    xml.find(&open)
        .and_then(|s| xml.get(s + open.len()..))
        .and_then(|rest| rest.find(&close).and_then(|e| rest.get(..e)))
        .map(|v| v.trim().to_owned())
        .unwrap_or_default()
}

pub fn extract_hwt_preview(path: &Path) -> Option<HwtPreview> {
    let bytes = fs::read(path).ok()?;
    if !bytes.starts_with(b"PK\x03\x04") {
        return None;
    }
    let entries = read_zip_entries(&bytes);
    let mut title = String::new();
    let mut screen = String::new();
    let mut best_img: Option<(u8, u16, usize, usize)> = None;
    for (name, method, start, end) in &entries {
        let low = name.to_ascii_lowercase();
        if low.ends_with("description.xml")
            && let Ok(raw) = inflate_zip_entry(&bytes, *method, *start, *end)
        {
            let xml = String::from_utf8_lossy(&raw);
            let t = xml_tag_text(&xml, "title");
            if !t.is_empty() { title = t; }
            let sc = xml_tag_text(&xml, "screen");
            if !sc.is_empty() { screen = sc; }
        } else if Path::new(name)
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("png") || e.eq_ignore_ascii_case("jpg") || e.eq_ignore_ascii_case("jpeg"))
        {
            let rank = if low.contains("cover") || low.contains("preview") {
                0
            } else if low.contains("icon") {
                1
            } else {
                2
            };
            if best_img.is_none_or(|(r, _, _, _)| rank < r) {
                best_img = Some((rank, *method, *start, *end));
            }
        }
    }
    if title.is_empty() {
        title = path.file_stem().map_or_else(|| "Watch Face".into(), |s| s.to_string_lossy().into_owned());
    }
    let bgra = best_img
        .and_then(|(_, m, s, e)| inflate_zip_entry(&bytes, m, s, e).ok())
        .and_then(|img_bytes| {
            let tmp = std::env::temp_dir().join("nyades_hwt_preview.img");
            fs::write(&tmp, &img_bytes).ok()?;
            let res = load_image_bgra_crop(&tmp, 68, 80, CropSpec::default()).ok();
            let _ = fs::remove_file(&tmp);
            res
        })
        .unwrap_or_else(|| generate_nyades_bgra(68, 80));
    Some(HwtPreview { title, screen, bgra })
}

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn run_ffmpeg_output(args: &[String]) -> Result<Vec<u8>, String> {
    use std::os::windows::process::CommandExt;
    let bin = crate::ffmpeg_setup::resolve_ffmpeg_bin();
    let out = std::process::Command::new(&bin)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("FFmpeg not found ({e}). Click Install FFmpeg in Screen Studio."))?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        let err = String::from_utf8_lossy(&out.stderr);
        let tail = err.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("ffmpeg failed");
        Err(format!("ffmpeg: {tail}"))
    }
}

fn run_ffmpeg(args: &[String]) -> Result<(), String> {
    let _ = run_ffmpeg_output(args)?;
    Ok(())
}

/// Shared spatial filter. Playback speed is a separate, optional temporal stage.
pub(crate) fn studio_crop_filter(crop:CropSpec,etw:u32,eth:u32)->String{
    let z = crop.zoom.clamp(1.0, 4.0);
    let fx = f32::midpoint(crop.pan_x.clamp(-1.0, 1.0), 1.0);
    let fy = f32::midpoint(crop.pan_y.clamp(-1.0, 1.0), 1.0);
    format!(
        "crop=w='max(2,trunc(min(iw,ih*{etw}/{eth})/{z:.4}/2)*2)':h='max(2,trunc(min(ih,iw*{eth}/{etw})/{z:.4}/2)*2)':x='trunc((iw-out_w)*{fx:.4}/2)*2':y='trunc((ih-out_h)*{fy:.4}/2)*2',scale={etw}:{eth}:flags=lanczos"
    )
}


/// Transcodes any video/GIF into an exact Huawei Watch D3 `408×480` H.264 `.mp4` loop matching
/// Huawei Health `17.0.10.300` `VideoEncoder.init` (`isSupportVideoPreprocessing` capability `261`):
/// `baseline` Level `3.0`, `refs=1`, `bf=0`, `slices=1`, `30 FPS`, `keyint=30`, `CBR 1200 kbps`, `yuv420p`, silent.
/// When `overlay_png` is provided, composites the transparent Screen Studio HUD/text/sticker layer on top!
pub fn transcode_watch_video(
    path: &Path,
    tw: u32,
    th: u32,
    crop: CropSpec,
    max_secs: u8,
    overlay_png: Option<&[u8]>,
) -> Result<Vec<u8>, String> {
    transcode_watch_video_at_speed(path,tw,th,crop,max_secs,overlay_png,100)
}

pub fn transcode_watch_video_at_speed(
    path: &Path,
    tw: u32,
    th: u32,
    crop: CropSpec,
    max_secs: u8,
    overlay_png: Option<&[u8]>,
    speed_pct:u16,
) -> Result<Vec<u8>, String> {
    let etw = (tw & !1).max(2);
    let eth = (th & !1).max(2);
    let base=studio_crop_filter(crop,etw,eth);
    // Keep the entire old path, including ffmpeg's timestamps, for 1x and legacy presets.
    let vf=if speed_pct==100 {base} else {
        format!("{base},settb=AVTB,setpts=(PTS-STARTPTS)*100/{},fps=30",speed_pct.clamp(25,300))
    };
    let pid = std::process::id();
    let tmp_mp4 = std::env::temp_dir().join(format!("nyades_watch_clip_{pid}.mp4"));
    let tmp_ov = std::env::temp_dir().join(format!("nyades_watch_ov_{pid}.png"));
    let secs = max_secs.clamp(2, 10).to_string();
    let mut args = vec!["-y".into(), "-i".into(), path.to_string_lossy().into_owned()];
    let has_ov = if let Some(png) = overlay_png
        && !png.is_empty()
    {
        fs::write(&tmp_ov, png).map_err(|e| format!("Write overlay PNG: {e}"))?;
        args.extend(["-i".into(), tmp_ov.to_string_lossy().into_owned()]);
        true
    } else {
        false
    };
    args.extend(["-t".into(), secs]);
    if has_ov {
        args.extend(["-filter_complex".into(), format!("[0:v]{vf}[bg];[bg][1:v]overlay=0:0:format=auto")]);
    } else {
        args.extend(["-vf".into(), vf]);
    }
    args.extend([
        "-an".into(),
        "-c:v".into(),
        "libx264".into(),
        "-profile:v".into(),
        "baseline".into(),
        "-level".into(),
        "3.0".into(),
        "-refs".into(),
        "1".into(),
        "-bf".into(),
        "0".into(),
        "-slices".into(),
        "1".into(),
        "-r".into(),
        "30".into(),
        "-g".into(),
        "30".into(),
        "-pix_fmt".into(),
        "yuv420p".into(),
        "-b:v".into(),
        "1200k".into(),
        "-minrate".into(),
        "1200k".into(),
        "-maxrate".into(),
        "1200k".into(),
        "-bufsize".into(),
        "1200k".into(),
        "-movflags".into(),
        "+faststart".into(),
        tmp_mp4.to_string_lossy().into_owned(),
    ]);
    let res = run_ffmpeg(&args);
    if has_ov {
        let _ = fs::remove_file(&tmp_ov);
    }
    res?;
    let mp4_data = fs::read(&tmp_mp4).map_err(|e| format!("Read transcoded video: {e}"))?;
    let _ = fs::remove_file(&tmp_mp4);
    Ok(mp4_data)
}

/// Ensures an audio track is Watch D3-compatible (`44.1 kHz` stereo MP3 with ID3 tags).
/// Passes standard `.mp3` files through directly; auto-converts `.wav`/`.flac`/`.m4a`/`.ogg`/`.opus` via `ffmpeg`.
pub fn prepare_watch_audio(path: &Path, title: &str, artist: &str) -> Result<(String, Vec<u8>), String> {
    let raw_name = path.file_name().map_or_else(|| "track.mp3".into(), |s| s.to_string_lossy().into_owned());
    let is_mp3 = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("mp3"));
    if is_mp3 {
        let bytes = fs::read(path).map_err(|e| format!("Read audio: {e}"))?;
        let clean: String = raw_name.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') { c } else { '_' }).collect();
        return Ok((clean, bytes));
    }
    let stem = path.file_stem().map_or_else(|| "track".into(), |s| s.to_string_lossy().into_owned());
    let clean_stem: String = stem.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '_' | '-') { c } else { '_' }).collect();
    let out_name = format!("{}.mp3", if clean_stem.is_empty() { "track" } else { &clean_stem });
    let tmp = std::env::temp_dir().join(format!("nyades_audio_{}.mp3", std::process::id()));
    let args = vec![
        "-y".into(),
        "-i".into(),
        path.to_string_lossy().into_owned(),
        "-vn".into(),
        "-ac".into(),
        "2".into(),
        "-ar".into(),
        "44100".into(),
        "-c:a".into(),
        "libmp3lame".into(),
        "-b:a".into(),
        "192k".into(),
        "-metadata".into(),
        format!("title={title}"),
        "-metadata".into(),
        format!("artist={artist}"),
        tmp.to_string_lossy().into_owned(),
    ];
    run_ffmpeg(&args)?;
    let bytes = fs::read(&tmp).map_err(|e| format!("Read converted MP3: {e}"))?;
    let _ = fs::remove_file(&tmp);
    Ok((out_name, bytes))
}

// ---------------------------------------------------------------------------
// Windows SMTC Now Playing, Media Remote Keys, Chime, Timezone, Startup Registry
// ---------------------------------------------------------------------------

pub fn query_now_playing() -> Option<(String, String, bool)> {
    let mgr = GlobalSystemMediaTransportControlsSessionManager::RequestAsync().ok()?.join().ok()?;
    let sess = mgr.GetCurrentSession().ok()?;
    let props = sess.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
    let title = props.Title().map(|s| s.to_string()).unwrap_or_default();
    let artist = props.Artist().map(|s| s.to_string()).unwrap_or_default();
    let playing = sess
        .GetPlaybackInfo()
        .ok()
        .and_then(|p| p.PlaybackStatus().ok())
        .is_some_and(|s| s == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing);
    (!title.is_empty()).then_some((artist, title, playing))
}

#[link(name = "user32")]
unsafe extern "system" {
    fn keybd_event(vk: u8, scan: u8, flags: u32, extra: usize);
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn Beep(freq: u32, dur_ms: u32) -> i32;
    fn GetTimeZoneInformation(tzi: *mut TimeZoneInfo) -> u32;
    fn GetLocalTime(st: *mut SystemTimeWin);
    fn LoadLibraryW(name: *const u16) -> isize;
    fn GetProcAddress(module: isize, proc_name: *const u8) -> *const c_void;
}

#[repr(C)]
struct SystemTimeWin {
    year: u16,
    month: u16,
    day_of_week: u16,
    day: u16,
    hour: u16,
    minute: u16,
    second: u16,
    millis: u16,
}

#[repr(C)]
struct TimeZoneInfo {
    bias: i32,
    std_name: [u16; 32],
    std_date: [u16; 8],
    std_bias: i32,
    dst_name: [u16; 32],
    dst_date: [u16; 8],
    dst_bias: i32,
}

pub fn fire_media_button(code: u8) -> &'static str {
    let (vk, label) = match code {
        1 | 2 => (0xB3u8, "Play/Pause"),
        3 => (0xB1u8, "Previous"),
        4 => (0xB0u8, "Next"),
        5 => (0xAFu8, "Vol +"),
        6 => (0xAEu8, "Vol -"),
        _ => return "Unknown",
    };
    unsafe {
        keybd_event(vk, 0, 0, 0);
        keybd_event(vk, 0, 2, 0);
    }
    label
}

pub fn play_find_pc_chime() {
    std::thread::spawn(|| {
        for (f, d) in [(880, 140), (1175, 140), (1568, 200), (1175, 140), (1568, 280)] {
            unsafe {
                let _ = Beep(f, d);
            }
        }
    });
}

pub fn local_tz_offset_secs() -> i32 {
    unsafe {
        let mut tzi: TimeZoneInfo = zeroed();
        let mode = GetTimeZoneInformation(&raw mut tzi);
        let bias = tzi.bias + if mode == 2 { tzi.dst_bias } else { tzi.std_bias };
        -bias * 60
    }
}

/// Formats `YYYYMMDDHHMMSS.mp4` matching Huawei Health `VideoChoosePicUtil.getVideoEditSavePath`.
pub fn format_video_timestamp_mp4() -> String {
    unsafe {
        let mut st: SystemTimeWin = zeroed();
        GetLocalTime(&raw mut st);
        format!(
            "{:04}{:02}{:02}{:02}{:02}{:02}.mp4",
            st.year, st.month, st.day, st.hour, st.minute, st.second
        )
    }
}

// Direct HKCU\...\Run registry startup (replaces 363-LOC startup.rs!)
const HKEY_CURRENT_USER: isize = 0x8000_0001u32 as isize;
const KEY_READ: u32 = 0x20019;
const KEY_WRITE: u32 = 0x20006;
const REG_SZ: u32 = 1;

#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegOpenKeyExW(key: isize, sub: *const u16, opt: u32, sam: u32, out: *mut isize) -> i32;
    fn RegQueryValueExW(key: isize, val: *const u16, res: *mut u32, ty: *mut u32, data: *mut u8, len: *mut u32) -> i32;
    fn RegSetValueExW(key: isize, val: *const u16, res: u32, ty: u32, data: *const u8, len: u32) -> i32;
    fn RegDeleteValueW(key: isize, val: *const u16) -> i32;
    fn RegCloseKey(key: isize) -> i32;
}

fn wide_z(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

pub fn startup_enabled() -> bool {
    let sub = wide_z(r"Software\Microsoft\Windows\CurrentVersion\Run");
    let val = wide_z("NyadesPulse");
    let mut hk: isize = 0;
    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, sub.as_ptr(), 0, KEY_READ, &raw mut hk) != 0 {
            return false;
        }
        let mut ty = 0u32;
        let mut len = 0u32;
        let ok = RegQueryValueExW(hk, val.as_ptr(), std::ptr::null_mut(), &raw mut ty, std::ptr::null_mut(), &raw mut len) == 0;
        let _ = RegCloseKey(hk);
        ok
    }
}

pub fn set_startup(enable: bool) -> Result<(), String> {
    let sub = wide_z(r"Software\Microsoft\Windows\CurrentVersion\Run");
    let val = wide_z("NyadesPulse");
    let mut hk: isize = 0;
    unsafe {
        let rc = RegOpenKeyExW(HKEY_CURRENT_USER, sub.as_ptr(), 0, KEY_WRITE, &raw mut hk);
        if rc != 0 {
            return Err(format!("RegOpenKeyExW failed ({rc})"));
        }
        let res = if enable {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let cmd = wide_z(&format!("\"{}\" --background", exe.display()));
            RegSetValueExW(hk, val.as_ptr(), 0, REG_SZ, cmd.as_ptr().cast(), (cmd.len() * 2) as u32)
        } else {
            let r = RegDeleteValueW(hk, val.as_ptr());
            if r == 2 { 0 } else { r }
        };
        let _ = RegCloseKey(hk);
        if res == 0 {
            Ok(())
        } else {
            Err(format!("Startup registry update failed ({res})"))
        }
    }
}

// ---------------------------------------------------------------------------
// Native WinHTTP Open-Meteo Live Weather Client (zero extra crates, Cyrillic OK)
// ---------------------------------------------------------------------------

#[link(name = "winhttp")]
unsafe extern "system" {
    fn WinHttpOpen(agent: *const u16, access: u32, proxy: *const u16, bypass: *const u16, flags: u32) -> isize;
    fn WinHttpSetTimeouts(h: isize, resolve: i32, connect: i32, send: i32, recv: i32) -> i32;
    fn WinHttpConnect(session: isize, server: *const u16, port: u16, reserved: u32) -> isize;
    fn WinHttpOpenRequest(
        conn: isize,
        verb: *const u16,
        obj: *const u16,
        ver: *const u16,
        referer: *const u16,
        accept: *const *const u16,
        flags: u32,
    ) -> isize;
    fn WinHttpSendRequest(
        req: isize,
        hdrs: *const u16,
        hdr_len: u32,
        opt: *const std::ffi::c_void,
        opt_len: u32,
        total_len: u32,
        ctx: usize,
    ) -> i32;
    fn WinHttpReceiveResponse(req: isize, reserved: *mut std::ffi::c_void) -> i32;
    fn WinHttpReadData(req: isize, buf: *mut std::ffi::c_void, len: u32, read: *mut u32) -> i32;
    fn WinHttpCloseHandle(h: isize) -> i32;
}

struct WinHttpHandle(isize);
impl Drop for WinHttpHandle {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe { let _ = WinHttpCloseHandle(self.0); }
        }
    }
}

fn https_get(host: &str, path: &str) -> Result<String, String> {
    let agent = wide_z("NyadesPulse/1.0");
    let h_host = wide_z(host);
    let h_path = wide_z(path);
    let h_get = wide_z("GET");
    unsafe {
        let sess = WinHttpHandle(WinHttpOpen(agent.as_ptr(), 0, std::ptr::null(), std::ptr::null(), 0));
        if sess.0 == 0 { return Err("WinHttpOpen failed".into()); }
        let _ = WinHttpSetTimeouts(sess.0, 5000, 5000, 5000, 6000);
        let conn = WinHttpHandle(WinHttpConnect(sess.0, h_host.as_ptr(), 443, 0));
        if conn.0 == 0 { return Err(format!("WinHttpConnect {host} failed")); }
        // WINHTTP_FLAG_SECURE = 0x0080_0000
        let req = WinHttpHandle(WinHttpOpenRequest(
            conn.0, h_get.as_ptr(), h_path.as_ptr(), std::ptr::null(), std::ptr::null(), std::ptr::null(), 0x0080_0000,
        ));
        if req.0 == 0 { return Err("WinHttpOpenRequest failed".into()); }
        if WinHttpSendRequest(req.0, std::ptr::null(), 0, std::ptr::null(), 0, 0, 0) == 0 {
            return Err("HTTPS request failed (check internet connection)".into());
        }
        if WinHttpReceiveResponse(req.0, std::ptr::null_mut()) == 0 {
            return Err("HTTPS response timeout".into());
        }
        let mut out = Vec::new();
        let mut buf = [0u8; 4096];
        loop {
            let mut got = 0u32;
            if WinHttpReadData(req.0, buf.as_mut_ptr().cast(), buf.len() as u32, &raw mut got) == 0 {
                break;
            }
            if got == 0 {
                break;
            }
            if let Some(sl) = buf.get(..got as usize) {
                out.extend_from_slice(sl);
            }
            if out.len() > 512_000 {
                break;
            }
        }
        Ok(String::from_utf8_lossy(&out).into_owned())
    }
}

fn url_encode_utf8(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(*b as char);
        } else {
            use std::fmt::Write as _;
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

fn json_f64_after(s: &str, key: &str) -> Option<f64> {
    let needle = format!("\"{key}\":");
    let pos = s.find(&needle)?;
    let rest = s.get(pos + needle.len()..)?.trim_start();
    let end = rest
        .find(|c: char| !c.is_ascii_digit() && !matches!(c, '-' | '.' | 'e' | 'E' | '+'))
        .unwrap_or(rest.len());
    rest.get(..end)?.parse().ok()
}

fn json_num_array(section: &str, key: &str) -> Vec<f64> {
    let needle = format!("\"{key}\":[");
    let Some(pos) = section.find(&needle) else { return Vec::new() };
    let Some(rest) = section.get(pos + needle.len()..) else { return Vec::new() };
    let Some(end) = rest.find(']') else { return Vec::new() };
    let Some(inner) = rest.get(..end) else { return Vec::new() };
    inner.split(',').filter_map(|p| p.trim().parse::<f64>().ok()).collect()
}

/// Maps Open-Meteo WMO weather interpretation codes (`0..=99`) to Huawei Watch D3 weather icon IDs.
pub const fn wmo_to_huawei_icon(wmo: u32) -> u8 {
    match wmo {
        0 => 0x00,            // Sunny / Clear
        3 => 0x02,            // Overcast
        45 | 48 => 0x12,      // Fog
        51..=67 | 80..=82 => 0x08, // Rain / Drizzle / Showers
        71..=77 | 85 | 86 => 0x0F, // Snow
        95..=99 => 0x04,      // Thunderstorm
        // 1 | 2 and fallback => Partly cloudy
        _ => 0x01,
    }
}

/// Fetches real live current weather, 24-hour hourly forecast, and 8-day forecast for any city
/// (Cyrillic or Latin) via Open-Meteo (zero API key required).
pub fn fetch_live_weather(city: &str, now_unix: u32) -> Result<crate::proto::LiveWeather, String> {
    let trimmed = city.trim();
    if trimmed.is_empty() {
        return Err("Enter a city name first.".into());
    }
    let q = url_encode_utf8(trimmed);
    let mut geo = String::new();
    for lang in ["ru", "en"] {
        let body = https_get(
            "geocoding-api.open-meteo.com",
            &format!("/v1/search?name={q}&count=1&language={lang}&format=json"),
        )?;
        if body.contains("\"results\"") {
            geo = body;
            break;
        }
    }
    if !geo.contains("\"results\"") {
        return Err(format!("City '{trimmed}' not found on Open-Meteo."));
    }
    let lat = json_f64_after(&geo, "latitude").ok_or("Geocoding missing latitude")?;
    let lon = json_f64_after(&geo, "longitude").ok_or("Geocoding missing longitude")?;
    let resolved_name = crate::proto::json_str(geo.as_bytes(), "name").unwrap_or_else(|| trimmed.to_owned());

    let wx = https_get(
        "api.open-meteo.com",
        &format!(
            "/v1/forecast?latitude={lat:.4}&longitude={lon:.4}&current=temperature_2m,relative_humidity_2m,weather_code,wind_speed_10m&hourly=temperature_2m,weather_code&daily=weather_code,temperature_2m_max,temperature_2m_min&forecast_days=8&timezone=auto"
        ),
    )?;
    let cur_pos = wx.find("\"current\":{").ok_or("Forecast missing current weather")?;
    let cur_sec = wx.get(cur_pos..).unwrap_or("");
    let temp_c = json_f64_after(cur_sec, "temperature_2m").unwrap_or(15.0).round().clamp(-55.0, 60.0) as i8;
    let humidity = json_f64_after(cur_sec, "relative_humidity_2m").unwrap_or(55.0).round().clamp(0.0, 100.0) as u8;
    let wind_kmh = json_f64_after(cur_sec, "wind_speed_10m").unwrap_or(10.0).round().clamp(1.0, 200.0) as u8;
    let wmo_cur = json_f64_after(cur_sec, "weather_code").unwrap_or(0.0).round().max(0.0) as u32;
    let icon = wmo_to_huawei_icon(wmo_cur);

    let hr_sec = wx.find("\"hourly\":{").and_then(|p| wx.get(p..)).unwrap_or("");
    let hr_temps = json_num_array(hr_sec, "temperature_2m");
    let hr_codes = json_num_array(hr_sec, "weather_code");
    let base_hr = (now_unix / 3600) * 3600;
    let mut hourly = Vec::with_capacity(24);
    for i in 0..24usize {
        if let Some(&t) = hr_temps.get(i) {
            let ic = hr_codes.get(i).map_or(icon, |&c| wmo_to_huawei_icon(c.round().max(0.0) as u32));
            hourly.push((base_hr + (i as u32) * 3600, t.round().clamp(-55.0, 60.0) as i8, ic));
        }
    }

    let day_sec = wx.find("\"daily\":{").and_then(|p| wx.get(p..)).unwrap_or("");
    let d_hi = json_num_array(day_sec, "temperature_2m_max");
    let d_lo = json_num_array(day_sec, "temperature_2m_min");
    let d_codes = json_num_array(day_sec, "weather_code");
    let mut daily = Vec::with_capacity(8);
    for i in 0..8usize {
        if let (Some(&hi), Some(&lo)) = (d_hi.get(i), d_lo.get(i)) {
            let ic = d_codes.get(i).map_or(icon, |&c| wmo_to_huawei_icon(c.round().max(0.0) as u32));
            daily.push((
                now_unix + (i as u32) * 86_400,
                hi.round().clamp(-55.0, 60.0) as i8,
                lo.round().clamp(-55.0, 60.0) as i8,
                ic,
            ));
        }
    }

    let low_c = daily.first().map_or_else(|| temp_c.saturating_sub(3), |d| d.2);
    let high_c = daily.first().map_or_else(|| temp_c.saturating_add(3), |d| d.1);
    Ok(crate::proto::LiveWeather {
        city: resolved_name,
        temp_c,
        low_c,
        high_c,
        humidity,
        wind_kmh,
        icon,
        hourly,
        daily,
    })
}

// ---------------------------------------------------------------------------
// Native Windows 10/11 Toast Notification Mirror (`winsqlite3.dll` -> `wpndatabase.db`)
// ---------------------------------------------------------------------------

const SQLITE_OK: i32 = 0;
const SQLITE_ROW: i32 = 100;
const SQLITE_OPEN_READONLY: i32 = 0x0000_0001;
const SQLITE_OPEN_NOMUTEX: i32 = 0x0000_8000;

#[derive(Clone, Copy)]
struct SqliteApi {
    open_v2: unsafe extern "C" fn(*const u8, *mut *mut c_void, i32, *const u8) -> i32,
    close: unsafe extern "C" fn(*mut c_void) -> i32,
    busy_timeout: unsafe extern "C" fn(*mut c_void, i32) -> i32,
    prepare_v2: unsafe extern "C" fn(*mut c_void, *const u8, i32, *mut *mut c_void, *mut *const u8) -> i32,
    step: unsafe extern "C" fn(*mut c_void) -> i32,
    column_int64: unsafe extern "C" fn(*mut c_void, i32) -> i64,
    column_text: unsafe extern "C" fn(*mut c_void, i32) -> *const u8,
    column_bytes: unsafe extern "C" fn(*mut c_void, i32) -> i32,
    finalize: unsafe extern "C" fn(*mut c_void) -> i32,
}

static SQLITE_API: std::sync::OnceLock<Option<SqliteApi>> = std::sync::OnceLock::new();

unsafe fn load_sym(module: isize, name: &'static [u8]) -> Option<*const c_void> {
    let ptr = unsafe { GetProcAddress(module, name.as_ptr()) };
    (!ptr.is_null()).then_some(ptr)
}

fn sqlite_api() -> Option<SqliteApi> {
    *SQLITE_API.get_or_init(|| unsafe {
        let dll = wide_z("winsqlite3.dll");
        let module = LoadLibraryW(dll.as_ptr());
        if module == 0 {
            return None;
        }
        Some(SqliteApi {
            open_v2: std::mem::transmute::<*const c_void, unsafe extern "C" fn(*const u8, *mut *mut c_void, i32, *const u8) -> i32>(load_sym(module, b"sqlite3_open_v2\0")?),
            close: std::mem::transmute::<*const c_void, unsafe extern "C" fn(*mut c_void) -> i32>(load_sym(module, b"sqlite3_close\0")?),
            busy_timeout: std::mem::transmute::<*const c_void, unsafe extern "C" fn(*mut c_void, i32) -> i32>(load_sym(module, b"sqlite3_busy_timeout\0")?),
            prepare_v2: std::mem::transmute::<*const c_void, unsafe extern "C" fn(*mut c_void, *const u8, i32, *mut *mut c_void, *mut *const u8) -> i32>(load_sym(module, b"sqlite3_prepare_v2\0")?),
            step: std::mem::transmute::<*const c_void, unsafe extern "C" fn(*mut c_void) -> i32>(load_sym(module, b"sqlite3_step\0")?),
            column_int64: std::mem::transmute::<*const c_void, unsafe extern "C" fn(*mut c_void, i32) -> i64>(load_sym(module, b"sqlite3_column_int64\0")?),
            column_text: std::mem::transmute::<*const c_void, unsafe extern "C" fn(*mut c_void, i32) -> *const u8>(load_sym(module, b"sqlite3_column_text\0")?),
            column_bytes: std::mem::transmute::<*const c_void, unsafe extern "C" fn(*mut c_void, i32) -> i32>(load_sym(module, b"sqlite3_column_bytes\0")?),
            finalize: std::mem::transmute::<*const c_void, unsafe extern "C" fn(*mut c_void) -> i32>(load_sym(module, b"sqlite3_finalize\0")?),
        })
    })
}

struct SqliteDb {
    api: SqliteApi,
    raw: *mut c_void,
}

impl SqliteDb {
    fn open_readonly(path: &Path) -> Option<Self> {
        let api = sqlite_api()?;
        let mut utf8 = path.to_string_lossy().into_owned().into_bytes();
        utf8.push(0);
        let mut raw: *mut c_void = std::ptr::null_mut();
        let rc = unsafe { (api.open_v2)(utf8.as_ptr(), &raw mut raw, SQLITE_OPEN_READONLY | SQLITE_OPEN_NOMUTEX, std::ptr::null()) };
        if rc != SQLITE_OK || raw.is_null() {
            if !raw.is_null() {
                unsafe { let _ = (api.close)(raw); }
            }
            return None;
        }
        unsafe { let _ = (api.busy_timeout)(raw, 150); }
        Some(Self { api, raw })
    }

    fn prepare(&self, sql: &str) -> Option<SqliteStmt> {
        let mut stmt: *mut c_void = std::ptr::null_mut();
        let rc = unsafe {
            (self.api.prepare_v2)(self.raw, sql.as_ptr(), sql.len() as i32, &raw mut stmt, std::ptr::null_mut())
        };
        if rc != SQLITE_OK || stmt.is_null() {
            return None;
        }
        Some(SqliteStmt { api: self.api, raw: stmt })
    }
}

impl Drop for SqliteDb {
    fn drop(&mut self) {
        if !self.raw.is_null() {
            unsafe { let _ = (self.api.close)(self.raw); }
        }
    }
}

struct SqliteStmt {
    api: SqliteApi,
    raw: *mut c_void,
}

impl SqliteStmt {
    fn step_row(&mut self) -> bool {
        unsafe { (self.api.step)(self.raw) == SQLITE_ROW }
    }

    fn col_i64(&self, col: i32) -> i64 {
        unsafe { (self.api.column_int64)(self.raw, col) }
    }

    fn col_string(&self, col: i32) -> String {
        unsafe {
            let ptr = (self.api.column_text)(self.raw, col);
            if ptr.is_null() {
                return String::new();
            }
            let len = (self.api.column_bytes)(self.raw, col).max(0) as usize;
            if len == 0 {
                return String::new();
            }
            let slice = std::slice::from_raw_parts(ptr, len);
            String::from_utf8_lossy(slice).into_owned()
        }
    }
}

impl Drop for SqliteStmt {
    fn drop(&mut self) {
        if !self.raw.is_null() {
            unsafe { let _ = (self.api.finalize)(self.raw); }
        }
    }
}

pub fn is_fullscreen_app_active() -> bool {
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHQueryUserNotificationState(state: *mut u32) -> i32;
    }
    let mut state: u32 = 0;
    // QUNS_BUSY (2), QUNS_RUNNING_D3D_FULL_SCREEN (3), QUNS_PRESENTATION_MODE (4)
    unsafe { SHQueryUserNotificationState(&raw mut state) == 0 && matches!(state, 2..=4) }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WinToast {
    pub ntype: u8,
    pub pkg: String,
    pub cat: &'static str,
    pub app: String,
    pub primary_id: String,
    pub icon_uri: String,
    pub allow_native_icon: bool,
    pub title: String,
    pub body: String,
}

fn file_stamp(path: &Path) -> (u64, u128) {
    let Ok(meta) = fs::metadata(path) else {
        return (0, 0);
    };
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    (meta.len(), mtime)
}

fn shm_header(path: &Path) -> [u8; 48] {
    use std::io::Read as _;
    let mut buf = [0u8; 48];
    if let Ok(mut f) = fs::File::open(path) {
        let _ = f.read(&mut buf);
    }
    buf
}

fn wpndb_paths() -> Option<(std::path::PathBuf, std::path::PathBuf, std::path::PathBuf)> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    let dir = std::path::PathBuf::from(base).join("Microsoft").join("Windows").join("Notifications");
    Some((dir.join("wpndatabase.db"), dir.join("wpndatabase.db-wal"), dir.join("wpndatabase.db-shm")))
}

fn decode_xml_entity(ent: &str) -> Option<char> {
    match ent {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        _ => {
            let num = ent.strip_prefix('#')?;
            let code = if let Some(hex) = num.strip_prefix('x').or_else(|| num.strip_prefix('X')) {
                u32::from_str_radix(hex, 16).ok()?
            } else {
                num.parse::<u32>().ok()?
            };
            char::from_u32(code)
        }
    }
}

fn decode_xml_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(amp) = rest.find('&') {
        if let Some(head) = rest.get(..amp) {
            out.push_str(head);
        }
        let after_amp = rest.get(amp + 1..).unwrap_or("");
        if let Some(semi) = after_amp.find(';').filter(|&i| i <= 10)
            && let Some(ent) = after_amp.get(..semi)
            && let Some(ch) = decode_xml_entity(ent)
        {
            out.push(ch);
            rest = after_amp.get(semi + 1..).unwrap_or("");
        } else {
            out.push('&');
            rest = after_amp;
        }
    }
    out.push_str(rest);
    out
}

fn clean_toast_text(raw: &str) -> String {
    let decoded = decode_xml_entities(raw);
    let filtered: String = decoded
        .chars()
        .filter(|&c| !matches!(c, '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}'))
        .map(|c| if c == '\r' || c == '\t' { ' ' } else { c })
        .collect();
    filtered.trim().to_owned()
}

/// Extracts visible `<text>` nodes and optional `placement="attribution"` from Windows Toast XML.
pub fn parse_toast_xml(xml: &str) -> (Vec<String>, String) {
    let mut texts = Vec::new();
    let mut attribution = String::new();
    let low = xml.to_ascii_lowercase();
    let mut pos = 0usize;
    while let Some(rel) = low.get(pos..).and_then(|s| s.find("<text")) {
        let start = pos + rel;
        let next_ch = low.as_bytes().get(start + 5).copied().unwrap_or(0);
        if !matches!(next_ch, b'>' | b' ' | b'/' | b'\t' | b'\r' | b'\n') {
            pos = start + 5;
            continue;
        }
        let Some(gt_rel) = low.get(start..).and_then(|s| s.find('>')) else {
            break;
        };
        let open_end = start + gt_rel;
        let open_tag = low.get(start..=open_end).unwrap_or("");
        if open_tag.ends_with("/>") {
            pos = open_end + 1;
            continue;
        }
        let Some(close_rel) = low.get(open_end + 1..).and_then(|s| s.find("</text>")) else {
            break;
        };
        let inner = xml.get(open_end + 1..open_end + 1 + close_rel).unwrap_or("");
        let cleaned = clean_toast_text(inner);
        if !cleaned.is_empty() {
            if open_tag.contains("attribution") {
                attribution = cleaned;
            } else {
                texts.push(cleaned);
            }
        }
        pos = open_end + 1 + close_rel + 7;
    }
    (texts, attribution)
}

fn is_browser_aumid(primary_id: &str) -> bool {
    let low = primary_id.to_ascii_lowercase();
    low == "chrome"
        || low.contains("google.chrome")
        || low.contains("chrome.exe")
        || low.contains("msedge")
        || low.contains("firefox")
        || low.contains("brave")
        || low.contains("opera")
        || low.contains("vivaldi")
        || low.contains("yandex.browser")
        || low.contains("browser.exe")
}

struct BuiltinAppRule {
    needles: &'static [&'static str],
    exact_name: &'static str,
    ntype: u8,
    pkg: &'static str,
    cat: &'static str,
    label: &'static str,
}

const BUILTIN_APP_RULES: &[BuiltinAppRule] = &[
    BuiltinAppRule { needles: &["telegram", "ayugram", "kotatogram", "unigram", "64gram"], exact_name: "", ntype: 0x7F, pkg: "org.telegram.messenger", cat: "msg", label: "Telegram" },
    BuiltinAppRule { needles: &["discord", "vesktop", "vencord", "legcord", "armcord"], exact_name: "", ntype: 0x7F, pkg: "com.discord", cat: "msg", label: "Discord" },
    BuiltinAppRule { needles: &["whatsapp"], exact_name: "", ntype: 0x7F, pkg: "com.whatsapp", cat: "msg", label: "WhatsApp" },
    BuiltinAppRule { needles: &["vk.com", "vkontakte", "vkmessenger"], exact_name: "vk", ntype: 0x7F, pkg: "com.vkontakte.android", cat: "msg", label: "VK" },
    BuiltinAppRule { needles: &["instagram"], exact_name: "", ntype: 0x7F, pkg: "com.instagram.android", cat: "msg", label: "Instagram" },
    BuiltinAppRule { needles: &["youtube", "youtu.be"], exact_name: "", ntype: 0x7F, pkg: "com.google.android.youtube", cat: "msg", label: "YouTube" },
    BuiltinAppRule { needles: &["twitch.tv", "twitch"], exact_name: "", ntype: 0x7F, pkg: "tv.twitch.android.app", cat: "msg", label: "Twitch" },
    BuiltinAppRule { needles: &["twitter", "x.com"], exact_name: "x", ntype: 0x7F, pkg: "com.twitter.android", cat: "msg", label: "X" },
    BuiltinAppRule { needles: &["tiktok"], exact_name: "", ntype: 0x7F, pkg: "com.zhiliaoapp.musically", cat: "msg", label: "TikTok" },
    BuiltinAppRule { needles: &["reddit"], exact_name: "", ntype: 0x7F, pkg: "com.reddit.frontpage", cat: "msg", label: "Reddit" },
    BuiltinAppRule { needles: &["messenger.com", "fbmessenger"], exact_name: "messenger", ntype: 0x7F, pkg: "com.facebook.orca", cat: "msg", label: "Messenger" },
    BuiltinAppRule { needles: &["facebook"], exact_name: "", ntype: 0x7F, pkg: "com.facebook.katana", cat: "msg", label: "Facebook" },
    BuiltinAppRule { needles: &["viber"], exact_name: "", ntype: 0x7F, pkg: "com.viber.voip", cat: "msg", label: "Viber" },
    BuiltinAppRule { needles: &["skype"], exact_name: "", ntype: 0x7F, pkg: "com.skype.raider", cat: "msg", label: "Skype" },
    BuiltinAppRule { needles: &["naver.line", "line.me"], exact_name: "line", ntype: 0x7F, pkg: "jp.naver.line.android", cat: "msg", label: "Line" },
    BuiltinAppRule { needles: &["snapchat"], exact_name: "", ntype: 0x7F, pkg: "com.snapchat.android", cat: "msg", label: "Snapchat" },
    BuiltinAppRule { needles: &["slack"], exact_name: "", ntype: 0x7F, pkg: "com.Slack", cat: "msg", label: "Slack" },
    BuiltinAppRule { needles: &["msteams", "microsoft.teams", "teams.microsoft"], exact_name: "teams", ntype: 0x7F, pkg: "com.microsoft.teams", cat: "msg", label: "Teams" },
    BuiltinAppRule { needles: &["spotify"], exact_name: "", ntype: 0x7F, pkg: "com.spotify.music", cat: "msg", label: "Spotify" },
    BuiltinAppRule { needles: &["wechat", "weixin"], exact_name: "", ntype: 0x03, pkg: "com.tencent.mm", cat: "msg", label: "WeChat" },
    BuiltinAppRule { needles: &["tencent.qq", "mobileqq"], exact_name: "qq", ntype: 0x0B, pkg: "com.tencent.mobileqq", cat: "msg", label: "QQ" },
    BuiltinAppRule { needles: &["outlook"], exact_name: "", ntype: 0x0F, pkg: "com.microsoft.office.outlook", cat: "email", label: "Outlook" },
    BuiltinAppRule { needles: &["gmail", "thunderbird", "protonmail", "mail.", "windowscommunicationsapps"], exact_name: "mail", ntype: 0x0F, pkg: "com.google.android.gm", cat: "email", label: "Email" },
    BuiltinAppRule { needles: &["yourphone", "phonelink", "messaging"], exact_name: "sms", ntype: 0x02, pkg: "com.android.mms", cat: "msg", label: "SMS" },
    BuiltinAppRule { needles: &["calendar"], exact_name: "", ntype: 0x7F, pkg: "com.google.android.calendar", cat: "event", label: "Calendar" },
];

fn match_builtin_app(primary_id: &str, display_name: &str, attribution: &str) -> Option<(u8, &'static str, &'static str, &'static str)> {
    let hay = format!("{primary_id} {display_name} {attribution}").to_ascii_lowercase();
    let dn = display_name.trim();
    for r in BUILTIN_APP_RULES {
        let hit = r.needles.iter().any(|&n| hay.contains(n))
            || (!r.exact_name.is_empty() && dn.eq_ignore_ascii_case(r.exact_name));
        if hit {
            return Some((r.ntype, r.pkg, r.cat, r.label));
        }
    }
    let pid_low = primary_id.to_ascii_lowercase();
    // Match Steam client (but NOT third-party games installed inside Steam/steamapps/common)
    if (hay.contains("steam") && !pid_low.contains("steamapps")) || dn.eq_ignore_ascii_case("steam") {
        return Some((0x7F, "com.valvesoftware.android.steam.community", "msg", "Steam"));
    }
    if pid_low == "chrome"
        || pid_low.contains("google.chrome")
        || pid_low.contains("chrome.exe")
        || dn.to_ascii_lowercase().contains("google chrome")
    {
        return Some((0x7F, "com.android.chrome", "msg", "Chrome"));
    }
    None
}

fn dynamic_win_pkg(app_name: &str, primary_id: &str) -> String {
    let slug: String = app_name
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .take(16)
        .collect();
    if slug.len() >= 2 {
        format!("com.nyades.win.{slug}")
    } else {
        let h = crate::proto::p2p_icon_hash(primary_id, app_name.as_bytes());
        format!("com.nyades.win.a{h}")
    }
}

pub fn friendly_app_name(primary_id: &str, display_name: &str, builtin_label: Option<&str>, web_override: bool) -> String {
    if web_override && let Some(lbl) = builtin_label {
        return lbl.to_owned();
    }
    let dn = display_name.trim();
    if !dn.is_empty() && !dn.starts_with("ms-resource:") && !dn.starts_with("@{") {
        return dn.chars().take(28).collect();
    }
    if let Some(lbl) = builtin_label {
        return lbl.to_owned();
    }
    let low = primary_id.to_ascii_lowercase();
    for (needle, label) in [
        ("msedge", "Edge"),
        ("firefox", "Firefox"),
        ("brave", "Brave"),
        ("opera", "Opera"),
        ("vivaldi", "Vivaldi"),
        ("yandex", "Yandex"),
        ("antigravity", "Antigravity"),
        ("visualstudiocode", "VS Code"),
        ("vscode", "VS Code"),
        ("obs64", "OBS"),
        ("powershell", "PowerShell"),
        ("windowsterminal", "Terminal"),
        ("windows.explorer", "Windows"),
        ("windows.defender", "Windows Security"),
        ("openai.codex", "Codex"),
    ] {
        if low.contains(needle) {
            return label.to_owned();
        }
    }
    let tail = primary_id
        .rsplit(['\\', '/', '!', '.'])
        .find(|seg| !seg.is_empty() && !seg.eq_ignore_ascii_case("exe") && !seg.eq_ignore_ascii_case("app"))
        .unwrap_or("Windows");
    let clean = tail.split('_').next().unwrap_or(tail).trim();
    if clean.is_empty() {
        "Windows".to_owned()
    } else {
        clean.chars().take(28).collect()
    }
}

fn build_win_toast(primary_id: &str, display_name: &str, icon_uri: &str, payload: &str) -> Option<WinToast> {
    let (texts, attribution) = parse_toast_xml(payload);
    if texts.is_empty() {
        return None;
    }
    let builtin = match_builtin_app(primary_id, display_name, &attribution);
    let browser = is_browser_aumid(primary_id);
    let web_override = browser && builtin.is_some_and(|(_, pkg, _, _)| pkg != "com.android.chrome");
    let app = friendly_app_name(primary_id, display_name, builtin.map(|(_, _, _, l)| l), web_override);
    let (ntype, pkg, cat) = match builtin {
        Some((nt, p, c, _)) => (nt, p.to_owned(), c),
        None => (0x7F, dynamic_win_pkg(&app, primary_id), "msg"),
    };
    let (title, body) = match texts.as_slice() {
        [only] => (app.clone(), only.clone()),
        [head, rest @ ..] => (head.clone(), rest.join("\n")),
        [] => return None,
    };
    if primary_id.to_ascii_lowercase().contains("nyades")
        || app.eq_ignore_ascii_case("Nyades Pulse")
        || title.eq_ignore_ascii_case("Nyades Pulse")
    {
        return None;
    }
    Some(WinToast {
        ntype,
        pkg,
        cat,
        app,
        primary_id: primary_id.to_owned(),
        icon_uri: icon_uri.to_owned(),
        allow_native_icon: !web_override,
        title,
        body,
    })
}

// ---------------------------------------------------------------------------
// Native Windows App Icon Extractor (`IShellItemImageFactory` + Alpha Resampler)
// ---------------------------------------------------------------------------

#[repr(C)]
struct Guid {
    d1: u32,
    d2: u16,
    d3: u16,
    d4: [u8; 8],
}

// IID_IShellItemImageFactory = {bcc18b79-ba16-442f-80c4-8a59c30c463b}
static IID_SHELL_ITEM_IMAGE_FACTORY: Guid = Guid {
    d1: 0xBCC1_8B79,
    d2: 0xBA16,
    d3: 0x442F,
    d4: [0x80, 0xC4, 0x8A, 0x59, 0xC3, 0x0C, 0x46, 0x3B],
};

#[repr(C)]
struct ShellSize {
    cx: i32,
    cy: i32,
}

#[repr(C)]
struct ShellItemImageFactoryVtbl {
    query_interface: usize,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    get_image: unsafe extern "system" fn(*mut c_void, ShellSize, u32, *mut isize) -> i32,
}

#[repr(C)]
struct ShellItemImageFactory {
    vtbl: *const ShellItemImageFactoryVtbl,
}

#[repr(C)]
struct GdiBitmap {
    kind: i32,
    width: i32,
    height: i32,
    width_bytes: i32,
    planes: u16,
    bits_pixel: u16,
    bits: *mut c_void,
}

#[repr(C)]
struct BitmapInfoHeader {
    size: u32,
    width: i32,
    height: i32,
    planes: u16,
    bit_count: u16,
    compression: u32,
    size_image: u32,
    x_pels_per_meter: i32,
    y_pels_per_meter: i32,
    clr_used: u32,
    clr_important: u32,
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn SHCreateItemFromParsingName(
        path: *const u16,
        pbc: *mut c_void,
        riid: *const Guid,
        ppv: *mut *mut c_void,
    ) -> i32;
    fn SHGetKnownFolderPath(
        rfid: *const Guid,
        flags: u32,
        token: *mut c_void,
        out_path: *mut *mut u16,
    ) -> i32;
}

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoTaskMemFree(pv: *mut c_void);
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn GetObjectW(h: isize, c: i32, pv: *mut c_void) -> i32;
    fn DeleteObject(h: isize) -> i32;
    fn CreateCompatibleDC(hdc: isize) -> isize;
    fn DeleteDC(hdc: isize) -> i32;
    fn GetDIBits(
        hdc: isize,
        hbm: isize,
        start: u32,
        lines: u32,
        bits: *mut u8,
        bmi: *mut BitmapInfoHeader,
        usage: u32,
    ) -> i32;
}

fn parse_guid_braced(s: &str) -> Option<Guid> {
    let hex: String = s.chars().filter(char::is_ascii_hexdigit).collect();
    if hex.len() != 32 {
        return None;
    }
    let d1 = u32::from_str_radix(hex.get(0..8)?, 16).ok()?;
    let d2 = u16::from_str_radix(hex.get(8..12)?, 16).ok()?;
    let d3 = u16::from_str_radix(hex.get(12..16)?, 16).ok()?;
    let mut d4 = [0u8; 8];
    for (i, slot) in d4.iter_mut().enumerate() {
        let off = 16 + i * 2;
        *slot = u8::from_str_radix(hex.get(off..off + 2)?, 16).ok()?;
    }
    Some(Guid { d1, d2, d3, d4 })
}

fn resolve_known_folder_path(primary_id: &str) -> Option<String> {
    let rest_braced = primary_id.strip_prefix('{')?;
    let close = rest_braced.find('}')?;
    let guid = parse_guid_braced(rest_braced.get(..close)?)?;
    let tail = rest_braced
        .get(close + 1..)?
        .replace('/', "\\")
        .trim_start_matches('\\')
        .to_owned();
    let mut ptr: *mut u16 = std::ptr::null_mut();
    let hr = unsafe { SHGetKnownFolderPath(&raw const guid, 0, std::ptr::null_mut(), &raw mut ptr) };
    if hr != 0 || ptr.is_null() {
        return None;
    }
    let mut len = 0usize;
    unsafe {
        while *ptr.add(len) != 0 && len < 4096 {
            len += 1;
        }
    }
    let base = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(ptr, len) });
    unsafe { CoTaskMemFree(ptr.cast()) };
    Some(format!("{base}\\{tail}"))
}

fn hbitmap_to_bgra(hbm: isize) -> Option<(u32, u32, Vec<u8>)> {
    let mut bm: GdiBitmap = unsafe { zeroed() };
    let got = unsafe { GetObjectW(hbm, size_of::<GdiBitmap>() as i32, (&raw mut bm).cast()) };
    if got == 0 || bm.width <= 0 || bm.height <= 0 || bm.width > 512 || bm.height > 512 {
        return None;
    }
    let (w, h) = (bm.width as u32, bm.height as u32);
    let mut bits = vec![0u8; (w as usize) * (h as usize) * 4];
    let mut bmi: BitmapInfoHeader = unsafe { zeroed() };
    bmi.size = size_of::<BitmapInfoHeader>() as u32;
    bmi.width = bm.width;
    bmi.height = -bm.height; // top-down DIB
    bmi.planes = 1;
    bmi.bit_count = 32;
    bmi.compression = 0; // BI_RGB
    let dc = unsafe { CreateCompatibleDC(0) };
    if dc == 0 {
        return None;
    }
    let lines = unsafe { GetDIBits(dc, hbm, 0, h, bits.as_mut_ptr(), &raw mut bmi, 0) };
    unsafe { let _ = DeleteDC(dc); }
    if lines == 0 {
        return None;
    }
    let (mut has_rgb, mut has_alpha) = (false, false);
    for &[b, g, r, a] in bits.as_chunks::<4>().0 {
        if (b | g | r) != 0 { has_rgb = true; }
        if a != 0 { has_alpha = true; }
    }
    if !has_rgb && !has_alpha {
        return None;
    }
    if !has_alpha {
        for px in bits.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
    }
    Some((w, h, bits))
}

fn extract_shell_icon_path(parsing_name: &str, req_side: i32) -> Option<(u32, u32, Vec<u8>)> {
    let wide = wide_z(parsing_name);
    let mut raw_obj: *mut c_void = std::ptr::null_mut();
    let hr = unsafe {
        SHCreateItemFromParsingName(
            wide.as_ptr(),
            std::ptr::null_mut(),
            &raw const IID_SHELL_ITEM_IMAGE_FACTORY,
            &raw mut raw_obj,
        )
    };
    if hr != 0 || raw_obj.is_null() {
        return None;
    }
    let fac = raw_obj.cast::<ShellItemImageFactory>();
    let vtbl = unsafe { (*fac).vtbl };
    let mut result = None;
    // Try ICONONLY|BIGGERSIZEOK (0x9) first, then BIGGERSIZEOK (0x1) for UWP/MSIX tiles, then default (0x0).
    for flags in [0x0000_0009u32, 0x0000_0001u32, 0u32] {
        let mut hbm: isize = 0;
        let ghr = unsafe {
            ((*vtbl).get_image)(raw_obj, ShellSize { cx: req_side, cy: req_side }, flags, &raw mut hbm)
        };
        if ghr == 0 && hbm != 0 {
            result = hbitmap_to_bgra(hbm);
            unsafe { let _ = DeleteObject(hbm); }
            if result.is_some() {
                break;
            }
        }
    }
    unsafe { let _ = ((*vtbl).release)(raw_obj); }
    result
}

/// Alpha-weighted area resampler for straight BGRA icons (prevents dark transparent fringes).
pub fn resize_bgra_alpha(src: &[u8], sw: u32, sh: u32, tw: u32, th: u32) -> Vec<u8> {
    let want = (tw as usize).saturating_mul(th as usize).saturating_mul(4);
    if sw == 0 || sh == 0 || tw == 0 || th == 0 || src.len() < (sw as usize) * (sh as usize) * 4 {
        return vec![0u8; want];
    }
    if sw == tw && sh == th {
        return src.get(..want).unwrap_or(&[]).to_vec();
    }
    let mut out = vec![0u8; want];
    let scale_w = sw as f32 / tw as f32;
    let scale_h = sh as f32 / th as f32;
    for dy in 0..th {
        let fy0 = dy as f32 * scale_h;
        let fy1 = (dy + 1) as f32 * scale_h;
        let y0 = (fy0.floor() as u32).min(sh - 1);
        let y1 = (fy1.ceil() as u32).clamp(y0 + 1, sh);
        for dx in 0..tw {
            let fx0 = dx as f32 * scale_w;
            let fx1 = (dx + 1) as f32 * scale_w;
            let x0 = (fx0.floor() as u32).min(sw - 1);
            let x1 = (fx1.ceil() as u32).clamp(x0 + 1, sw);
            let (mut bs, mut gs, mut rs, mut as_, mut ws) = (0.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32);
            for sy in y0..y1 {
                let wy = (fy1.min((sy + 1) as f32) - fy0.max(sy as f32)).max(0.0);
                for sx in x0..x1 {
                    let wx = (fx1.min((sx + 1) as f32) - fx0.max(sx as f32)).max(0.0);
                    let w = wx * wy;
                    let off = ((sy * sw + sx) * 4) as usize;
                    if let Some(&[b, g, r, a]) = src.get(off..off + 4).and_then(|s| <[u8; 4]>::try_from(s).ok()).as_ref() {
                        let af = f32::from(a) * w;
                        bs += f32::from(b) * af;
                        gs += f32::from(g) * af;
                        rs += f32::from(r) * af;
                        as_ += af;
                        ws += w;
                    }
                }
            }
            let doff = ((dy * tw + dx) * 4) as usize;
            if let Some(dst) = out.get_mut(doff..doff + 4) {
                if as_ > 1e-4 && ws > 1e-6 {
                    let oa = (as_ / ws).round().clamp(0.0, 255.0) as u8;
                    let ob = (bs / as_).round().clamp(0.0, 255.0) as u8;
                    let og = (gs / as_).round().clamp(0.0, 255.0) as u8;
                    let or = (rs / as_).round().clamp(0.0, 255.0) as u8;
                    dst.copy_from_slice(&[ob, og, or, oa]);
                } else {
                    dst.copy_from_slice(&[0, 0, 0, 0]);
                }
            }
        }
    }
    out
}

/// Extracts the real Windows app icon for any AUMID, `.exe`, Electron/Squirrel, UWP/MSIX, or
/// local `IconUri` asset into exact `tw × th` straight 32-bit BGRA pixels.
pub fn extract_app_icon_bgra(primary_id: &str, icon_uri: &str, tw: u32, th: u32) -> Option<Vec<u8>> {
    if tw == 0 || th == 0 || tw > 256 || th > 256 {
        return None;
    }
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let req_side = tw.max(th).clamp(32, 256) as i32;
    let pid = primary_id.trim();
    if !pid.is_empty() {
        let shell_path = format!("shell:AppsFolder\\{pid}");
        if let Some((w, h, bgra)) = extract_shell_icon_path(&shell_path, req_side) {
            return Some(resize_bgra_alpha(&bgra, w, h, tw, th));
        }
        if let Some(resolved) = resolve_known_folder_path(pid)
            && let Some((w, h, bgra)) = extract_shell_icon_path(&resolved, req_side)
        {
            return Some(resize_bgra_alpha(&bgra, w, h, tw, th));
        }
        let norm = pid.replace('/', "\\");
        if Path::new(&norm).exists()
            && let Some((w, h, bgra)) = extract_shell_icon_path(&norm, req_side)
        {
            return Some(resize_bgra_alpha(&bgra, w, h, tw, th));
        }
    }
    let uri_clean = icon_uri.trim().strip_prefix("file:///").unwrap_or_else(|| icon_uri.trim()).replace('/', "\\");
    if !uri_clean.is_empty() {
        let p = Path::new(&uri_clean);
        if p.exists()
            && let Ok(bgra) = load_image_bgra_crop(p, tw, th, CropSpec::default())
        {
            return Some(bgra);
        }
    }
    None
}

/// Zero-dependency read-only watcher for Windows 10/11 desktop toast notifications (`wpndatabase.db`).
/// Watches DB/WAL metadata plus the 48-byte SQLite WAL-index (`-shm`) commit counter so even
/// post-checkpoint WAL rewrites are detected instantly with zero SQLite queries while idle.
pub struct WindowsNotifWatcher {
    db_path: Option<std::path::PathBuf>,
    wal_path: Option<std::path::PathBuf>,
    shm_path: Option<std::path::PathBuf>,
    last_stamp: (u64, u128, u64, u128, [u8; 48]),
    seeded: bool,
    last_arrival: i64,
    last_id: i64,
}

impl Default for WindowsNotifWatcher {
    fn default() -> Self {
        let (db_path, wal_path, shm_path) = match wpndb_paths() {
            Some((d, w, s)) => (Some(d), Some(w), Some(s)),
            None => (None, None, None),
        };
        Self {
            db_path,
            wal_path,
            shm_path,
            last_stamp: (0, 0, 0, 0, [0u8; 48]),
            seeded: false,
            last_arrival: 0,
            last_id: 0,
        }
    }
}

impl WindowsNotifWatcher {
    pub fn reset_watermark(&mut self) {
        self.seeded = false;
        self.last_stamp = (0, 0, 0, 0, [0u8; 48]);
    }

    pub fn poll(&mut self) -> Vec<WinToast> {
        let (Some(db_path), Some(wal_path), Some(shm_path)) = (&self.db_path, &self.wal_path, &self.shm_path) else {
            return Vec::new();
        };
        let (dl, dm) = file_stamp(db_path);
        let (wl, wm) = file_stamp(wal_path);
        let shm = shm_header(shm_path);
        let stamp = (dl, dm, wl, wm, shm);
        if self.seeded && stamp == self.last_stamp {
            return Vec::new();
        }
        let Some(db) = SqliteDb::open_readonly(db_path) else {
            return Vec::new();
        };
        if !self.seeded {
            if let Some(mut stmt) = db.prepare(
                "SELECT COALESCE(MAX(ArrivalTime), 0), COALESCE(MAX(Id), 0) FROM Notification WHERE Type = 'toast'",
            ) && stmt.step_row()
            {
                self.last_arrival = stmt.col_i64(0);
                self.last_id = stmt.col_i64(1);
                self.seeded = true;
                self.last_stamp = stamp;
            }
            return Vec::new();
        }
        let sql = format!(
            "SELECT n.Id, n.ArrivalTime, COALESCE(h.PrimaryId, ''), \
             COALESCE((SELECT a.AssetValue FROM HandlerAssets a WHERE a.HandlerId = n.HandlerId AND a.AssetKey = 'DisplayName' LIMIT 1), ''), \
             COALESCE((SELECT a.AssetValue FROM HandlerAssets a WHERE a.HandlerId = n.HandlerId AND a.AssetKey = 'IconUri' LIMIT 1), ''), \
             n.Payload \
             FROM Notification n \
             LEFT JOIN NotificationHandler h ON n.HandlerId = h.RecordId \
             WHERE n.Type = 'toast' AND (n.ArrivalTime > {} OR n.Id > {}) \
             ORDER BY n.ArrivalTime DESC, n.Id DESC LIMIT 6",
            self.last_arrival, self.last_id,
        );
        let Some(mut stmt) = db.prepare(&sql) else {
            return Vec::new();
        };
        let mut rows = Vec::new();
        while stmt.step_row() {
            let id = stmt.col_i64(0);
            let arrival = stmt.col_i64(1);
            let primary_id = stmt.col_string(2);
            let display_name = stmt.col_string(3);
            let icon_uri = stmt.col_string(4);
            let payload = stmt.col_string(5);
            self.last_id = self.last_id.max(id);
            self.last_arrival = self.last_arrival.max(arrival);
            rows.push((primary_id, display_name, icon_uri, payload));
        }
        self.last_stamp = stamp;
        rows.reverse();
        rows.into_iter()
            .filter_map(|(pid, dn, iu, xml)| build_win_toast(&pid, &dn, &iu, &xml))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_toast_xml_and_icon_mapping() {
        let discord_xml = "<toast><visual><binding template=\"ToastGeneric\"><text>\u{2068}alice_vrc\u{2069}</text><text>Привет &amp; &lt;3 ^^</text></binding></visual></toast>";
        let t = build_win_toast("com.squirrel.Discord.Discord", "", "", discord_xml);
        assert_eq!(
            t,
            Some(WinToast {
                ntype: 0x7F,
                pkg: "com.discord".into(),
                cat: "msg",
                app: "Discord".into(),
                primary_id: "com.squirrel.Discord.Discord".into(),
                icon_uri: String::new(),
                allow_native_icon: true,
                title: "alice_vrc".into(),
                body: "Привет & <3 ^^".into(),
            })
        );

        // Browser web-notification attribution keeps built-in YouTube icon (does NOT upload Chrome icon)
        let yt_xml = "<toast><visual><binding><text>New Video</text><text>Watch now</text><text placement=\"attribution\">youtube.com</text></binding></visual></toast>";
        let yt = build_win_toast("Chrome", "Google Chrome", "", yt_xml);
        assert_eq!(yt.as_ref().map(|x| (x.pkg.as_str(), x.app.as_str(), x.allow_native_icon)), Some(("com.google.android.youtube", "YouTube", false)));

        // Expanded built-in mappings: Twitch, Steam, X, Spotify, Reddit, Slack, Teams, Outlook, WeChat, Chrome
        let tw = build_win_toast("Chrome", "Google Chrome", "", "<toast><visual><binding><text>Stream live</text><text placement=\"attribution\">twitch.tv</text></binding></visual></toast>");
        assert_eq!(tw.as_ref().map(|x| (x.pkg.as_str(), x.allow_native_icon)), Some(("tv.twitch.android.app", false)));

        let steam = build_win_toast("{7C5A40EF-A0FB-4BFC-874A-C0F2E0B9FA8E}\\Steam\\steam.exe", "", "", "<toast><visual><binding><text>Download complete</text></binding></visual></toast>");
        assert_eq!(steam.as_ref().map(|x| (x.pkg.as_str(), x.app.as_str(), x.title.as_str(), x.body.as_str())), Some(("com.valvesoftware.android.steam.community", "Steam", "Steam", "Download complete")));

        // Third-party game inside Steam/steamapps gets its own dynamic package + real exe icon
        let game = build_win_toast("{7C5A40EF-A0FB-4BFC-874A-C0F2E0B9FA8E}/Steam/steamapps/common/VRApp/VirtualPagerDesktop.exe", "", "", "<toast><visual><binding><text>Ping</text></binding></visual></toast>");
        assert_eq!(game.as_ref().map(|x| x.pkg.as_str()), Some("com.nyades.win.virtualpagerdesk"));

        let ps = build_win_toast("{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\WindowsPowerShell\\v1.0\\powershell.exe", "", "", "<toast><visual><binding><text>Hello</text><text>World</text></binding></visual></toast>");
        assert_eq!(ps.as_ref().map(|x| (x.pkg.as_str(), x.app.as_str(), x.allow_native_icon)), Some(("com.nyades.win.powershell", "PowerShell", true)));

        let chrome_plain = build_win_toast("Chrome", "Google Chrome", "", "<toast><visual><binding><text>Download finished</text></binding></visual></toast>");
        assert_eq!(chrome_plain.as_ref().map(|x| (x.pkg.as_str(), x.allow_native_icon)), Some(("com.android.chrome", true)));

        let codex = build_win_toast("OpenAI.Codex_2p2nqsd0c76g0!CodexChromeNativeHost", "", "", "<toast><visual><binding><text>Done</text></binding></visual></toast>");
        assert_eq!(codex.as_ref().map(|x| x.pkg.as_str()), Some("com.nyades.win.codex"));

        // Self-echo filter
        assert!(build_win_toast("com.nyades.pulse", "Nyades Pulse", "", "<toast><visual><binding><text>Test</text></binding></visual></toast>").is_none());

        // Live Windows icon extraction + alpha resize + Huawei BGRA32 RLE encode smoke test
        let ps_icon = extract_app_icon_bgra(
            "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\WindowsPowerShell\\v1.0\\powershell.exe",
            "",
            64,
            64,
        );
        assert!(ps_icon.is_some());
        if let Some(bgra) = ps_icon {
            assert_eq!(bgra.len(), 64 * 64 * 4);
            assert!(bgra.as_chunks::<4>().0.iter().any(|px| px[3] == 255));
            let bin = crate::proto::encode_photo_bin(64, 64, &bgra, 0);
            assert_eq!(bin.get(..8), Some(&[0x45, 0x23, 0x88, 0x88, 64, 0, 64, 0][..]));
        }

        // Live read-only winsqlite3.dll smoke test (seeds watermark with 0 replayed toasts)
        let mut w = WindowsNotifWatcher::default();
        assert!(w.poll().is_empty());
    }
}

#[cfg(test)]
mod pairing_backend_tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    #[test]
    fn existing_classic_is_preserved_and_ble_is_never_a_substitute() {
        for explicit in [false, true] {
            for can_pair in [false, true] {
                assert_eq!(bond_route(true, can_pair, explicit), BondRoute::Reuse);
            }
        }
        // BLE-only and unpaired devices both lack Classic. Never use BLE as RFCOMM auth.
        assert_eq!(bond_route(false, true, false), BondRoute::NeedsUser);
        assert_eq!(bond_route(false, false, false), BondRoute::NeedsUser);
        assert_eq!(bond_route(false, true, true), BondRoute::AskWindows);
        assert_eq!(bond_route(false, false, true), BondRoute::Unavailable);
    }

    #[test]
    fn exact_target_or_none() {
        assert!(is_watch_d3("HUAWEI WATCH D3-abc"));
        assert!(!is_watch_d3("HUAWEI WATCH D2"));
        assert!(!is_watch_d3("HUAWEI WATCH D30"));
        assert!(!is_watch_d3("Toy Smartwatch D3"));
        assert!(!is_watch_d3("HUAWEI WATCH D3S"));
        assert!(is_watch_d3("Watch D3"));
        assert!(!is_watch_d3("HONOR Watch"));
    }

    #[test]
    fn bounded_windows_wait_handles_cancel_deadline_and_completion() {
        let cancelled = AtomicBool::new(false);
        let stopped = AtomicBool::new(false);
        let gate = ConnectGate { stop: &stopped, cancelled: &cancelled, deadline: Instant::now()+Duration::from_secs(2) };
        let mut polls = 0;
        assert!(gate.wait(Duration::from_secs(1), "OS", || { polls += 1; Ok(true) }).is_ok());
        assert_eq!(polls,1);
        assert!(gate.wait(Duration::ZERO,"OS",|| Ok(false)).is_err());
        cancelled.store(true,Ordering::Release);
        assert!(gate.wait(Duration::from_secs(1),"OS",|| { polls += 1; Ok(true) }).is_err());
        assert_eq!(polls,1);
        cancelled.store(false,Ordering::Release);
        let expired=ConnectGate { deadline: Instant::now(), ..gate };
        assert!(expired.check().is_err());
        stopped.store(true,Ordering::Release);
        assert!(gate.check().is_err());
    }

    #[test]
    fn cancellation_during_windows_operation_prevents_a_late_success() {
        let cancelled = AtomicBool::new(false);
        let stopped = AtomicBool::new(false);
        let gate = ConnectGate { stop: &stopped, cancelled: &cancelled, deadline: Instant::now()+Duration::from_secs(2) };
        let res = gate.wait(Duration::from_secs(1), "OS", || {
            cancelled.store(true,Ordering::Release);
            Ok(true)
        });
        assert_eq!(res,Err("Connection cancelled.".to_owned()));
    }


    #[test]
    fn would_block_is_bounded_even_if_socket_timeout_options_are_unsupported() {
        let mut calls = 0;
        let result = bounded_io(false, || {
            calls += 1;
            if calls == 1 { Err(10035) } else { Ok(7) }
        }, |budget| {
            assert!(budget <= Duration::from_millis(250));
            Ok(true)
        });
        assert_eq!(result, Ok(7));
        assert_eq!(bounded_io(false, || Err(10035), |_| Ok(false)), Ok(0));
        assert!(bounded_io(true, || Err(10035), |_| Ok(false)).is_err());
        assert!(bounded_io(false, || Ok(0), |_| Ok(false)).is_err());
        assert!(bounded_io(true, || Err(10054), |_| Ok(true)).is_err());
    }

    #[test]
    fn transport_and_windows_errors_are_not_interchangeable() {
        assert!(!transport_error(10051).to_ascii_lowercase().contains("auth"));
        assert!(transport_error(10051).contains("10051"));
        assert!(transport_error(10013).to_ascii_lowercase().contains("auth"));
        assert!(pair_error(DevicePairingResultStatus::AuthenticationFailure).contains("(9)"));
        assert!(pair_error(DevicePairingResultStatus::TooManyConnections).contains("phone"));
    }

    #[test]
    fn win32_bluetooth_ffi_layouts_match_windows_x64_abi() {
        assert_eq!(size_of::<BluetoothDeviceSearchParams>(), 40);
        assert_eq!(size_of::<BluetoothDeviceInfo>(), 560);
    }
}

/// Accept a direct, fixed local disk only. Do not follow a mapped share or
/// a SUBST alias while checking the profile path. No directory is opened here.
#[cfg(all(not(test), not(feature = "study")))]
pub(crate) fn is_local_profile_drive(letter: u8) -> bool {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetDriveTypeW(root: *const u16) -> u32;
        fn QueryDosDeviceW(name: *const u16, output: *mut u16, size: u32) -> u32;
    }
    if !letter.is_ascii_alphabetic() {
        return false;
    }
    let disk = [u16::from(letter.to_ascii_uppercase()), 58, 0];
    let mut name = [0u16; 4096];
    // SAFETY: disk is a terminated X: name. name is writable for exactly
    // the supplied number of UTF-16 code units. The first mapping is current.
    let len = unsafe { QueryDosDeviceW(disk.as_ptr(), name.as_mut_ptr(), name.len() as u32) };
    if len == 0 || len as usize > name.len() {
        return false;
    }
    let Some(end) = name.get(..len as usize).and_then(|s| s.iter().position(|&n| n == 0)) else {
        return false;
    };
    let Some(slice) = name.get(..end) else {
        return false;
    };
    let Ok(target) = String::from_utf16(slice) else {
        return false;
    };
    let local = target.strip_prefix(r"\Device\HarddiskVolume")
        .is_some_and(|s| !s.is_empty() && s.bytes().all(|n| n.is_ascii_digit()));
    let root = [disk[0], 58, 92, 0];
    // SAFETY: root is a NUL-terminated drive root, for example C:\.
    local && unsafe { GetDriveTypeW(root.as_ptr()) } == 3 // DRIVE_FIXED
}
