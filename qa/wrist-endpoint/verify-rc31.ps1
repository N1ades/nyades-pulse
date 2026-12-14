# Check the archived QA candidate, not an installed copy. No launch by default.
[CmdletBinding()]
param([switch]$HeadlessProof)
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\..')).Path
$exe=Join-Path $root 'dist\rc.31\4CD6DAE96B3F5F9B\Nyades Pulse.exe'
$sha='6A79C8CA6C53FC08E05AF214C44D7B2FE5B090FFB55201C0010DE47A7B718618'
if((Get-Item -LiteralPath $exe).Length -ne 7479296 -or (Get-FileHash -LiteralPath $exe).Hash -cne $sha){throw 'Unexpected QA binary'}
$src=Join-Path $root 'qa\pulse-dashboard\native'
$manifest=Join-Path $src 'source-sha256.txt'
if((Get-FileHash -LiteralPath $manifest).Hash -cne '951284C6ED3B53655467EE5218FDEE178333C68CAF180EB3D4F215B2519F1945'){throw 'Unexpected native audit list'}
foreach($line in Get-Content -LiteralPath $manifest) {
    $parts=$line -split '  ',2
    if($parts[1] -notmatch '^(?:valve/)?[a-zA-Z0-9_.-]+$' -or
       (Get-FileHash -LiteralPath (Join-Path $src $parts[1])).Hash -cne $parts[0]){throw "Stale source: $line"}
}
$raw=[IO.File]::ReadAllBytes($exe)
$pe=[BitConverter]::ToInt32($raw,60)
$strings=[Text.Encoding]::ASCII.GetString($raw)
if([BitConverter]::ToUInt32($raw,$pe) -ne 0x4550 -or [BitConverter]::ToUInt16($raw,$pe+4) -ne 0x8664 -or
   [BitConverter]::ToUInt16($raw,$pe+92) -ne 2){throw 'Expected x64 Windows PE'}
foreach($marker in '0.3.0-rc.31','SteamVR dashboard','One controller path, two possible elbows','Demo hand','pulse-dashboard','Waist input unavailable','Your preview is already running'){
    if(-not $strings.Contains($marker)){throw "Missing marker: $marker"}
}
$wide=[Text.Encoding]::Unicode.GetString($raw)
foreach($marker in 'Nyades.Pulse.Elbow.Preview.02.Proof.Stop','Учебный пример','В игру не передаётся','Запястье по скелету'){
    if(-not $wide.Contains($marker)){throw "Missing renderer marker: $marker"}
}
"PASS archived rc.31 x64 GUI + native pins; 7479296 bytes; SHA256 $sha"
if(!$HeadlessProof){return}
function AssertNoVR {
    if(@(Get-Process vrserver,vrmonitor,vrcompositor,vrstartup,vrdashboard,VRChat -ErrorAction SilentlyContinue).Count){
        throw 'Real VR present. Nothing was closed.'
    }
}
AssertNoVR
$profile=Join-Path $root ('target\wrist-qa\proof-'+[Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $profile|Out-Null
function Prove([string]$arg,[int]$expected){
    AssertNoVR
    if((Get-FileHash -LiteralPath $exe).Hash -cne $sha){throw 'QA contents changed'}
    $pi=[Diagnostics.ProcessStartInfo]::new()
    $pi.FileName=$exe
    $pi.Arguments=$arg
    $pi.WorkingDirectory=$root
    $pi.UseShellExecute=$false
    $pi.CreateNoWindow=$true
    $pi.WindowStyle=[Diagnostics.ProcessWindowStyle]::Hidden
    foreach($n in 'LOCALAPPDATA','APPDATA','USERPROFILE','TEMP','TMP'){$pi.Environment[$n]=$profile}
    $p=[Diagnostics.Process]::Start($pi)
    try{
        if(!$p.WaitForExit(30000)){throw "Headless proof timed out, QA PID $($p.Id)"}
        if($p.ExitCode -ne $expected){throw "$arg exit $($p.ExitCode), expected $expected"}
        "PASS: $arg exit $expected"
    }finally{$p.Dispose()}
    AssertNoVR
}
# The two invalid invocations must be rejected before the app can start.
Prove '--elbow-dashboard-wait --proof-invalid' 64
Prove '--elbow-dashboard-stop --proof-invalid' 64
Prove '--pulse-dashboard-proof' 0
if(@(Get-ChildItem -LiteralPath $profile -Force -File -Recurse).Count){throw 'Unexpected profile writes'}
'PASS: no VR process before/after; isolated profile has no files'
