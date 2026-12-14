[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$NativeArchive,
    [Parameter(Mandatory)][ValidatePattern('^[0-9A-Fa-f]{64}$')][string]$NativeSha256,
    [Parameter(Mandatory)][string]$ClipsDirectory,
    [switch]$VerifyOffline
)
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\..')).Path
Push-Location -LiteralPath $root
try {
    if ((Get-Content -LiteralPath 'Cargo.toml' -Raw) -notmatch 'version = "0\.3\.0-rc\.30"') { throw 'Wrong Pulse candidate tree.' }
    $archive=(Resolve-Path -LiteralPath $NativeArchive).Path
    if ((Get-FileHash -LiteralPath $archive).Hash -ne $NativeSha256) { throw 'Native bridge SHA mismatch.' }
    function VRCount { @(Get-Process vrserver,vrmonitor,vrcompositor,vrstartup,vrdashboard,VRChat -ErrorAction SilentlyContinue).Count }
    $target=Join-Path $root 'target\integrated-dashboard-release'
    $key=$NativeSha256.Substring(0,16).ToUpperInvariant()
    $bound=Join-Path $target "linked-native\$key"
    $profile=Join-Path $target 'offline-proof-profile'
    $ship=Join-Path $root "dist\rc.30\$key"
    $final=Join-Path $ship 'Nyades Pulse.exe'
    if (Test-Path -LiteralPath $final) { throw 'Candidate already exists; preserve the verified copy.' }
    New-Item -ItemType Directory -Force -Path $target,$bound,$profile | Out-Null
    $dest=Join-Path $bound 'pulse_dashboard.lib'
    if (-not (Test-Path -LiteralPath $dest)) { [IO.File]::Copy($archive,$dest,$false) }
    if ((Get-FileHash -LiteralPath $dest).Hash -ne $NativeSha256) { throw 'Staged native bridge SHA mismatch.' }
    $pins=@{
        'left.bin'='26B8EE9043DC46BE6F3F6468332A22FCA22715D2287B646C950FFB40D73F1E40';
        'right.bin'='DE33AF1E29CE298387C9EEF5D96582441147876517376F0D1F722432E721FEC5'
    }
    foreach ($n in $pins.Keys) {
        $clip=Join-Path $ClipsDirectory $n
        $to=Join-Path $bound $n
        if ((Get-FileHash -LiteralPath $clip).Hash -ne $pins[$n]) { throw "Unverified synthetic clip: $n" }
        if (-not (Test-Path -LiteralPath $to)) { [IO.File]::Copy($clip,$to,$false) }
        if ((Get-FileHash -LiteralPath $to).Hash -ne $pins[$n]) { throw "Staged clip mismatch: $n" }
    }
    $env:NYADES_DASHBOARD_NATIVE_DIR=$bound
    $env:CARGO_TARGET_DIR=$target
    $env:CARGO_NET_OFFLINE='true'
    cargo build --release --locked --offline --features vr-dashboard --bin nyades-pulse
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    $built=Join-Path $target 'release\nyades-pulse.exe'
    $raw=[IO.File]::ReadAllBytes($built)
    $pe=[BitConverter]::ToInt32($raw,60)
    if ([BitConverter]::ToUInt32($raw,$pe) -ne 0x4550 -or
        [BitConverter]::ToUInt16($raw,$pe+4) -ne 0x8664 -or
        [BitConverter]::ToUInt16($raw,$pe+92) -ne 2) { throw 'Expected an x64 GUI PE.' }
    $strings=[Text.Encoding]::ASCII.GetString($raw)
    foreach ($marker in '0.3.0-rc.30','SteamVR dashboard') {
        if (-not $strings.Contains($marker)) { throw "Missing integrated entry: $marker" }
    }
    $wide=[Text.Encoding]::Unicode.GetString($raw)
    if (-not $wide.Contains('Nyades.Pulse.Elbow.Preview.02.Proof.Stop')) { throw 'Missing linked native 0.2 renderer.' }
    if ($VerifyOffline) {
        if ((VRCount) -ne 0) { throw 'Real VR present. No test or stop request was sent.' }
        function RunProof([string]$Arguments,[int]$Exit) {
            $info=[Diagnostics.ProcessStartInfo]::new()
            $info.FileName=$built
            $info.Arguments=$Arguments
            $info.WorkingDirectory=$root
            $info.UseShellExecute=$false
            $info.CreateNoWindow=$true
            foreach ($n in 'LOCALAPPDATA','APPDATA','USERPROFILE','TEMP','TMP') { $info.Environment[$n]=$profile }
            $proc=[Diagnostics.Process]::Start($info)
            try {
                if (!$proc.WaitForExit(15000)) { $proc.Kill(); throw 'Offline proof failed to finish.' }
                if ($proc.ExitCode -ne $Exit) { throw "Offline proof ($Arguments) exit: $($proc.ExitCode)" }
            } finally { $proc.Dispose() }
        }
        # Malformed wait/stop must exit before normal Pulse startup.
        # No valid real wait/stop action is used in this proof.
        RunProof '--elbow-dashboard-wait --proof-invalid' 64
        RunProof '--elbow-dashboard-stop --proof-invalid' 64
        RunProof '--pulse-dashboard-proof' 0
        if ((VRCount) -ne 0) { throw 'A VR process appeared; it was not closed.' }
        if (@(Get-ChildItem -LiteralPath $profile -Force -File -Recurse).Count -ne 0) { throw 'Offline proof wrote profile data.' }
        'OFFLINE PROOF: same image, forced no runtime, duplicate, wrong parent, partial EOF, WARP render, 0 VR processes before/after, no profile writes.'
    }
    New-Item -ItemType Directory -Force -Path $ship | Out-Null
    [IO.File]::Copy($built,$final,$false)
    if ((Get-FileHash -LiteralPath $built).Hash -ne (Get-FileHash -LiteralPath $final).Hash) { throw 'Dist copy mismatch.' }
    '{0} bytes' -f (Get-Item -LiteralPath $final).Length
    Get-FileHash -LiteralPath $final | Format-List
} finally { Pop-Location }
