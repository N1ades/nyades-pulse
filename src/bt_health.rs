//! Read-only Windows Bluetooth power-saving health check + explicit UAC optimizer.
//!
//! Checks the two exact Windows 11 issues that cause Watch D3 RFCOMM drops:
//! 1. `bthserv` (Bluetooth Support Service) set to Manual (`Start=3`) instead of Automatic (`Start=2`).
//! 2. USB Bluetooth adapter (`Service=BTHUSB`) allowing USB Selective Suspend / WDF idle power-down.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BtHealth {
    pub optimal: bool,
    pub service_auto: bool,
    pub adapters_checked: usize,
    pub adapters_power_saving: usize,
    pub summary: String,
    pub detail: String,
}

impl Default for BtHealth {
    fn default() -> Self {
        Self {
            optimal: true,
            service_auto: true,
            adapters_checked: 0,
            adapters_power_saving: 0,
            summary: "Bluetooth health OK".into(),
            detail: "Bluetooth service and USB power settings look healthy.".into(),
        }
    }
}

#[cfg(feature = "study")]
pub fn check() -> BtHealth {
    BtHealth {
        optimal: true,
        service_auto: true,
        adapters_checked: 1,
        adapters_power_saving: 0,
        summary: "BT Optimal (demo)".into(),
        detail: "Simulation mode · Windows Bluetooth adapter registry is not inspected.".into(),
    }
}

#[cfg(feature = "study")]
pub fn optimize_elevated(_hwnd: isize) -> Result<(), String> {
    Err("Simulation · Windows Bluetooth adapter settings are unchanged.".into())
}

#[cfg(not(feature = "study"))]
pub fn check() -> BtHealth {
    use windows::Win32::System::Registry::{
        HKEY, HKEY_LOCAL_MACHINE, KEY_READ, REG_DWORD, REG_SZ, REG_VALUE_TYPE, RegCloseKey,
        RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW,
    };
    use windows::core::PCWSTR;

    struct RegKey(HKEY);
    impl Drop for RegKey {
        fn drop(&mut self) {
            unsafe {
                let _ = RegCloseKey(self.0);
            }
        }
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    fn open(root: HKEY, sub: &str) -> Option<RegKey> {
        let mut h = HKEY::default();
        let w = wide(sub);
        let ok = unsafe { RegOpenKeyExW(root, PCWSTR(w.as_ptr()), Some(0), KEY_READ, &raw mut h) }
            .is_ok();
        ok.then_some(RegKey(h))
    }

    fn read_dword(key: HKEY, name: &str) -> Option<u32> {
        let w = wide(name);
        let mut ty = REG_VALUE_TYPE::default();
        let mut val = 0u32;
        let mut len = size_of::<u32>() as u32;
        let ok = unsafe {
            RegQueryValueExW(
                key,
                PCWSTR(w.as_ptr()),
                None,
                Some(&raw mut ty),
                Some((&raw mut val).cast()),
                Some(&raw mut len),
            )
        }
        .is_ok();
        (ok && ty == REG_DWORD).then_some(val)
    }

    fn read_str(key: HKEY, name: &str) -> Option<String> {
        let w = wide(name);
        let mut ty = REG_VALUE_TYPE::default();
        let mut buf = [0u16; 128];
        let mut len = (buf.len() * 2) as u32;
        let ok = unsafe {
            RegQueryValueExW(
                key,
                PCWSTR(w.as_ptr()),
                None,
                Some(&raw mut ty),
                Some(buf.as_mut_ptr().cast()),
                Some(&raw mut len),
            )
        }
        .is_ok();
        if !ok || ty != REG_SZ {
            return None;
        }
        let words = (len as usize / 2).min(buf.len());
        let end = buf[..words].iter().position(|&c| c == 0).unwrap_or(words);
        Some(String::from_utf16_lossy(&buf[..end]))
    }

    fn enum_subkeys(key: HKEY) -> Vec<String> {
        let mut out = Vec::new();
        let mut buf = [0u16; 256];
        for idx in 0..512u32 {
            let mut len = buf.len() as u32;
            let st = unsafe {
                RegEnumKeyExW(
                    key,
                    idx,
                    Some(windows::core::PWSTR(buf.as_mut_ptr())),
                    &raw mut len,
                    None,
                    None,
                    None,
                    None,
                )
            };
            if st.is_err() {
                break;
            }
            out.push(String::from_utf16_lossy(&buf[..len as usize]));
        }
        out
    }

    let service_auto = open(
        HKEY_LOCAL_MACHINE,
        r"SYSTEM\CurrentControlSet\Services\bthserv",
    )
    .and_then(|k| read_dword(k.0, "Start"))
    .is_none_or(|v| v == 2);

    let mut adapters_checked = 0usize;
    let mut adapters_power_saving = 0usize;
    if let Some(usb) = open(HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Enum\USB") {
        for dev_id in enum_subkeys(usb.0) {
            let Some(dev_key) = open(usb.0, &dev_id) else {
                continue;
            };
            for inst_id in enum_subkeys(dev_key.0) {
                let Some(inst_key) = open(dev_key.0, &inst_id) else {
                    continue;
                };
                if !read_str(inst_key.0, "Service")
                    .is_some_and(|s| s.eq_ignore_ascii_case("BTHUSB"))
                {
                    continue;
                }
                adapters_checked += 1;
                let dp = open(inst_key.0, "Device Parameters");
                let wdf = dp.as_ref().and_then(|d| open(d.0, "WDF"));
                let sel_ok = dp
                    .as_ref()
                    .and_then(|d| read_dword(d.0, "DeviceSelectiveSuspended"))
                    == Some(0)
                    && dp
                        .as_ref()
                        .and_then(|d| read_dword(d.0, "SelectiveSuspendEnabled"))
                        == Some(0);
                let idle_ok = wdf
                    .as_ref()
                    .and_then(|w| read_dword(w.0, "IdleInWorkingState"))
                    == Some(0);
                if !(sel_ok && idle_ok) {
                    adapters_power_saving += 1;
                }
            }
        }
    }

    let optimal = service_auto && adapters_power_saving == 0;
    let summary = if optimal {
        "BT Health: Optimal".into()
    } else if adapters_power_saving > 0 {
        "BT Power-Save Active".into()
    } else {
        "BT Service Manual".into()
    };
    let detail = if optimal {
        format!(
            "bthserv Automatic · {adapters_checked} USB Bluetooth adapter(s) have power-saving disabled."
        )
    } else {
        let mut issues = Vec::new();
        if !service_auto {
            issues.push("bthserv startup is Manual");
        }
        if adapters_power_saving > 0 {
            issues.push("USB Bluetooth Selective Suspend / Idle power-save is enabled");
        }
        format!(
            "{} — click Fix BT (UAC) to prevent random Watch D3 disconnects.",
            issues.join("; ")
        )
    };
    BtHealth {
        optimal,
        service_auto,
        adapters_checked,
        adapters_power_saving,
        summary,
        detail,
    }
}

#[cfg(not(feature = "study"))]
pub fn optimize_elevated(hwnd: isize) -> Result<(), String> {
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn ShellExecuteW(
            parent: isize,
            verb: *const u16,
            file: *const u16,
            args: *const u16,
            dir: *const u16,
            show: i32,
        ) -> isize;
    }
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }
    // Transparent fixed script: sets bthserv Automatic + disables USB selective suspend & WDF idle on BTHUSB adapters.
    let ps = concat!(
        "-NoProfile -ExecutionPolicy Bypass -Command \"",
        "Set-Service -Name bthserv -StartupType Automatic -ErrorAction SilentlyContinue; ",
        "Get-PnpDevice -Class Bluetooth -PresentOnly -ErrorAction SilentlyContinue | ForEach-Object { ",
        "$id = $_.InstanceId; ",
        "if ($id -like 'USB\\*') { ",
        "$dp = 'HKLM:\\SYSTEM\\CurrentControlSet\\Enum\\' + $id + '\\Device Parameters'; ",
        "if (Test-Path $dp) { ",
        "New-ItemProperty -Path $dp -Name DeviceSelectiveSuspended -Value 0 -PropertyType DWord -Force | Out-Null; ",
        "New-ItemProperty -Path $dp -Name SelectiveSuspendEnabled -Value 0 -PropertyType DWord -Force | Out-Null; ",
        "New-ItemProperty -Path $dp -Name EnhancedPowerManagementEnabled -Value 0 -PropertyType DWord -Force | Out-Null; ",
        "$wdf = Join-Path $dp 'WDF'; New-Item -Path $wdf -Force | Out-Null; ",
        "New-ItemProperty -Path $wdf -Name IdleInWorkingState -Value 0 -PropertyType DWord -Force | Out-Null; ",
        "} } }; ",
        "Get-CimInstance -Namespace root\\wmi -ClassName MSPower_DeviceEnable -ErrorAction SilentlyContinue | ",
        "Where-Object { $_.InstanceName -like 'USB\\VID_*' } | ForEach-Object { ",
        "$base = ($_.InstanceName -replace '_\\d+$',''); ",
        "if ((Get-ItemProperty ('HKLM:\\SYSTEM\\CurrentControlSet\\Enum\\' + $base) -ErrorAction SilentlyContinue).Service -eq 'BTHUSB') { ",
        "Set-CimInstance -InputObject $_ -Property @{ Enable = $false } -ErrorAction SilentlyContinue ",
        "} }\""
    );
    let verb = wide("runas");
    let exe = wide("powershell.exe");
    let args = wide(ps);
    let res = unsafe {
        ShellExecuteW(
            hwnd,
            verb.as_ptr(),
            exe.as_ptr(),
            args.as_ptr(),
            std::ptr::null(),
            0,
        )
    };
    if res <= 32 {
        Err("UAC prompt was cancelled or could not start PowerShell.".into())
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn health_check_returns_structured_report() {
        let h = check();
        assert!(!h.summary.is_empty());
        assert!(!h.detail.is_empty());
    }
}
