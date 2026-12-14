# Explicit test binary only. Use -ExpectedSha256 from the independent handoff.
[CmdletBinding()]
param([Parameter(Mandatory)][ValidatePattern('^[0-9A-Fa-f]{64}$')][string]$ExpectedSha256)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\..')).Path
$fixture = Join-Path $root 'target\arm-fixtures'
$test = Join-Path $fixture 'auto-preview-simulation.exe'
if ((Get-FileHash -LiteralPath $test -Algorithm SHA256).Hash -ne $ExpectedSha256) {
    throw 'Unexpected test executable, refusing to start.'
}
$pe = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($test))
foreach ($s in 'VR_InitInternal', 'VR_ShutdownInternal', 'VR_GetGenericInterface', 'openvr_api.dll', 'vrserver.exe') {
    if ($pe.IndexOf($s,[StringComparison]::OrdinalIgnoreCase) -ge 0) { throw 'Real OpenVR marker in test binary.' }
}
$cases = @(
    'vr_source::tests::unavailable_server_defers_attach_without_auto_restart_and_drops_owned_source',
    'ui::production_tests::motion::auto_elbow::auto_elbow_wire_replay_and_event_proof',
    'app::native::measure::auto_fixture::auto_elbow_native_proof'
)
foreach ($s in $cases) {
    if ($pe.IndexOf($s,[StringComparison]::Ordinal) -lt 0) { throw "Missing $s in the simulator." }
}
function ObservedVR { @(Get-Process vrserver,vrmonitor,vrcompositor,VRChat -ErrorAction SilentlyContinue).Count }
if ((ObservedVR) -ne 0) { throw 'Real runtime present. Run this proof offline, never close any processes.' }
$prior = @{}
Push-Location -LiteralPath $root
try {
    foreach ($n in 'LOCALAPPDATA','APPDATA','USERPROFILE','TEMP','TMP') {
        $prior[$n] = [Environment]::GetEnvironmentVariable($n,'Process')
        [Environment]::SetEnvironmentVariable($n,$fixture,'Process')
    }
    foreach ($case in $cases) {
        # The Rust test entry inherits Pulse's GUI PE subsystem. Use an owned
        # process and explicit pipes; plain "& $test" can detach in PowerShell.
        $info = [Diagnostics.ProcessStartInfo]::new()
        $info.FileName = $test
        $info.WorkingDirectory = $root
        $info.Arguments = "--exact --include-ignored --test-threads=1 --nocapture $case"
        $info.UseShellExecute = $false
        $info.CreateNoWindow = $true
        $info.RedirectStandardOutput = $true
        $info.RedirectStandardError = $true
        $proc = [Diagnostics.Process]::Start($info)
        try {
            $stdout = $proc.StandardOutput.ReadToEndAsync()
            $stderr = $proc.StandardError.ReadToEndAsync()
            $proc.WaitForExit()
            $out = $stdout.GetAwaiter().GetResult()
            $err = $stderr.GetAwaiter().GetResult()
            $code = $proc.ExitCode
            $out
            $err
        } finally { $proc.Dispose() }
        if ($code -ne 0 -or ($out -join ' ') -notmatch 'test result: ok\. 1 passed; 0 failed') { throw "Failure or missing test: $case" }
    }
    if ((ObservedVR) -ne 0) { throw 'A VR process appeared during testing. No process has been closed.' }
    'PASS. 3/3 exact. OpenVR production loader excluded. Real VR processes before/after: 0/0.'
} finally {
    foreach ($n in $prior.Keys) { [Environment]::SetEnvironmentVariable($n,$prior[$n],'Process') }
    Pop-Location
}
