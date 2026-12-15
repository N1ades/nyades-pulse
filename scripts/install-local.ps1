$ErrorActionPreference = "Stop"
$repoRoot = Split-Path -Parent $PSScriptRoot
$installDir = Join-Path $env:LOCALAPPDATA "Programs\NyadesPulse"
$driverDst = Join-Path $installDir "driver\nyades_pulse_forearm"
$driverSrc = Join-Path $repoRoot "vr-driver\nyades_pulse_forearm"
$exeSrc = Join-Path $repoRoot "target\release\nyades-pulse.exe"
$exeDst = Join-Path $installDir "Nyades Pulse.exe"

if (-not (Test-Path $exeSrc)) { throw "Release exe not found: $exeSrc" }
$dllSrc = Join-Path $driverSrc "bin\win64\driver_nyades_pulse_forearm.dll"
$dllDst = Join-Path $driverDst "bin\win64\driver_nyades_pulse_forearm.dll"
if (-not (Test-Path $dllSrc) -and -not (Test-Path $dllDst)) {
    & (Join-Path $driverSrc "build.ps1")
    if ($LASTEXITCODE -ne 0) { throw "Driver DLL build failed" }
}

# Stop old Nyades Pulse processes only (never SteamVR or VRChat)
Get-Process | Where-Object {
    $_.ProcessName -match '^Nyades Pulse|^nyades-pulse'
} | ForEach-Object {
    Write-Host "Stopping old process: $($_.ProcessName) (PID $($_.Id))"
    Stop-Process -Id $_.Id -Force -ErrorAction SilentlyContinue
}
Start-Sleep -Milliseconds 400

# Stage clean app + driver into %LOCALAPPDATA%\Programs\NyadesPulse
New-Item -ItemType Directory -Force -Path $installDir | Out-Null
Copy-Item -LiteralPath $exeSrc -Destination $exeDst -Force

New-Item -ItemType Directory -Force -Path (Join-Path $driverDst "bin\win64") | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $driverDst "resources\settings") | Out-Null
Copy-Item -LiteralPath (Join-Path $driverSrc "driver.vrdrivermanifest") -Destination (Join-Path $driverDst "driver.vrdrivermanifest") -Force
if (Test-Path $dllSrc) {
    $dllOld = "$dllDst.old"
    if (Test-Path $dllOld) {
        Remove-Item -LiteralPath $dllOld -Force -ErrorAction SilentlyContinue
    }
    try {
        Copy-Item -LiteralPath $dllSrc -Destination $dllDst -Force -ErrorAction Stop
    } catch {
        if (Test-Path $dllDst) {
            # Windows allows renaming an in-use DLL so the next SteamVR start loads the new V2 QPC DLL cleanly.
            Move-Item -LiteralPath $dllDst -Destination $dllOld -Force
            Copy-Item -LiteralPath $dllSrc -Destination $dllDst -Force
            Write-Host "Staged updated V2 QPC driver DLL (will activate automatically on next SteamVR restart)"
        } else {
            throw
        }
    }
}
Copy-Item -LiteralPath (Join-Path $driverSrc "resources\settings\default.vrsettings") -Destination (Join-Path $driverDst "resources\settings\default.vrsettings") -Force

# Update SteamVR openvrpaths.vrpath (replace any stale Nyades Pulse driver path with clean install)
$vrpath = Join-Path $env:LOCALAPPDATA "openvr\openvrpaths.vrpath"
if (Test-Path $vrpath) {
    $json = Get-Content -LiteralPath $vrpath -Raw | ConvertFrom-Json
    $existing = @()
    if ($json.external_drivers) {
        $existing = @($json.external_drivers | Where-Object {
            $_.ToLowerInvariant() -notmatch 'nyades_pulse_forearm|nyades_pulse_elbow'
        })
    }
    $existing += $driverDst
    $json.external_drivers = $existing
    $utf8NoBom = New-Object System.Text.UTF8Encoding($false)
    [System.IO.File]::WriteAllText($vrpath, ($json | ConvertTo-Json -Depth 10), $utf8NoBom)

    # Ensure driver enable + default Left/Right Elbow tracker roles in steamvr.vrsettings
    $cfgDir = if ($json.config -and $json.config.Count -gt 0) { $json.config[0] } else { $null }
    if ($cfgDir) {
        $vrsettings = Join-Path $cfgDir "steamvr.vrsettings"
        if (Test-Path $vrsettings) {
            $vr = Get-Content -LiteralPath $vrsettings -Raw | ConvertFrom-Json
            if (-not ($vr.PSObject.Properties.Name -contains 'driver_nyades_pulse_forearm')) {
                $vr | Add-Member -NotePropertyName 'driver_nyades_pulse_forearm' -NotePropertyValue ([PSCustomObject]@{ enable = $true })
            } else {
                $vr.driver_nyades_pulse_forearm.enable = $true
            }
            if (-not ($vr.PSObject.Properties.Name -contains 'trackers')) {
                $vr | Add-Member -NotePropertyName 'trackers' -NotePropertyValue ([PSCustomObject]@{})
            }
            $lKey = '/devices/nyades_pulse_forearm/NYADES-PULSE-FOREARM-L'
            $rKey = '/devices/nyades_pulse_forearm/NYADES-PULSE-FOREARM-R'
            if (-not ($vr.trackers.PSObject.Properties.Name -contains $lKey)) {
                $vr.trackers | Add-Member -NotePropertyName $lKey -NotePropertyValue 'TrackerRole_LeftElbow'
            }
            if (-not ($vr.trackers.PSObject.Properties.Name -contains $rKey)) {
                $vr.trackers | Add-Member -NotePropertyName $rKey -NotePropertyValue 'TrackerRole_RightElbow'
            }
            [System.IO.File]::WriteAllText($vrsettings, ($vr | ConvertTo-Json -Depth 10), $utf8NoBom)
        }
    }
}

# Update Desktop and Start Menu shortcuts cleanly
$ws = New-Object -ComObject WScript.Shell
$oldLinks = @(
    (Join-Path $env:USERPROFILE "Desktop\Nyades Pulse Forearm.lnk"),
    (Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\Nyades Pulse Forearm.lnk")
)
foreach ($old in $oldLinks) {
    if (Test-Path $old) { Remove-Item -LiteralPath $old -Force }
}
$newLinks = @(
    (Join-Path $env:USERPROFILE "Desktop\Nyades Pulse.lnk"),
    (Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\Nyades Pulse.lnk")
)
foreach ($lnkPath in $newLinks) {
    $sc = $ws.CreateShortcut($lnkPath)
    $sc.TargetPath = $exeDst
    $sc.WorkingDirectory = $installDir
    $sc.IconLocation = "$exeDst,0"
    $sc.Save()
}

Write-Host "Installed clean Nyades Pulse to: $exeDst"
Write-Host "Installed clean SteamVR driver to: $driverDst"
