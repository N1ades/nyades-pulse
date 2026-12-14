[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$NativeDirectory,
    [switch]$Test
)
$ErrorActionPreference='Stop'
function Check([bool]$Pass,[string]$Why){ if(!$Pass){throw $Why} }
function Native([string]$Program,[string[]]$Arguments){
    & $Program @Arguments
    Check ($LASTEXITCODE -eq 0) "$Program failed ($LASTEXITCODE)"
}
$root=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
Push-Location -LiteralPath $root
$old=@($env:CARGO_TARGET_DIR,$env:CARGO_ENCODED_RUSTFLAGS,$env:CARGO_NET_OFFLINE,$env:NYADES_DASHBOARD_NATIVE_DIR,$env:CARGO_INCREMENTAL,$env:RUSTFLAGS,$env:LOCALAPPDATA)
try {
    $source=git rev-parse HEAD
    Check ($LASTEXITCODE -eq 0 -and $source -match '^[0-9a-f]{40}$') 'Source commit unavailable'
    $status=@(git status --porcelain)
    Check ($LASTEXITCODE -eq 0 -and $status.Count -eq 0) 'QA build requires a clean source snapshot'
    Check ((Get-Content 'Cargo.toml' -Raw) -match 'version = "0\.3\.0-rc\.32"') 'Unexpected Pulse version'
    $features='vr-dashboard,vr-diagnostic-capture,elbow-diagnostic-transport'
    $native=(Resolve-Path -LiteralPath $NativeDirectory).Path
    $pins=[ordered]@{
        'pulse_dashboard.lib'='4CD6DAE96B3F5F9B76D9C04321E036DDC379799375D56DCE40876D28DDEA203C'
        'left.bin'='26B8EE9043DC46BE6F3F6468332A22FCA22715D2287B646C950FFB40D73F1E40'
        'right.bin'='DE33AF1E29CE298387C9EEF5D96582441147876517376F0D1F722432E721FEC5'
    }
    $target=Join-Path $root 'target\private-pulse-vr-qa'
    $stage=Join-Path $target 'linked-4CD6DAE96B3F5F9B'
    $out=Join-Path $root ("dist\private-qa-"+$source.Substring(0,12))
    Check (!(Test-Path -LiteralPath $out)) 'Do not overwrite a frozen QA artifact'
    New-Item -ItemType Directory -Force -Path $stage | Out-Null
    foreach($name in $pins.Keys){
        $src=Join-Path $native $name
        $dst=Join-Path $stage $name
        Check ((Get-FileHash -LiteralPath $src).Hash -ceq $pins[$name]) "Unexpected native input $name"
        if(!(Test-Path -LiteralPath $dst)){[IO.File]::Copy($src,$dst,$false)}
        Check ((Get-FileHash -LiteralPath $dst).Hash -ceq $pins[$name]) "Native staging mismatch $name"
    }
    $env:NYADES_DASHBOARD_NATIVE_DIR=$stage
    $env:CARGO_NET_OFFLINE='true'
    $env:CARGO_TARGET_DIR=$target
    $env:CARGO_INCREMENTAL='0'
    $env:RUSTFLAGS=''
    $env:CARGO_ENCODED_RUSTFLAGS=("--remap-path-prefix=$root=pulse","--remap-path-prefix=$env:USERPROFILE=workspace") -join [char]31
    Native 'rustc' @('--version')
    Native 'cargo' @('build','--release','--offline','--locked','--bin','nyades-pulse','--features',$features)
    $built=Join-Path $target 'release\nyades-pulse.exe'
    $raw=[IO.File]::ReadAllBytes($built)
    $pe=[BitConverter]::ToInt32($raw,60)
    Check ([BitConverter]::ToUInt32($raw,$pe) -eq 0x4550 -and [BitConverter]::ToUInt16($raw,$pe+4) -eq 0x8664 -and [BitConverter]::ToUInt16($raw,$pe+92) -eq 2) 'Expected a Windows x64 GUI build'
    $ascii=[Text.Encoding]::ASCII.GetString($raw)
    foreach($marker in '0.3.0-rc.32','SteamVR dashboard','vr-replay.jsonl','elbow_diagnostic_transport','preview_start_denied'){
        Check ($ascii.Contains($marker)) "Missing QA feature marker: $marker"
    }
    $wide=[Text.Encoding]::Unicode.GetString($raw)
    Check ($wide.Contains('Nyades.Pulse.Elbow.Preview.02.Proof.Stop')) 'Missing linked native dashboard'
    if($Test){
        $fake=Join-Path $root 'target\arm-fixtures'
        New-Item -ItemType Directory -Force -Path $fake | Out-Null
        $env:LOCALAPPDATA=$fake
        Native 'cargo' @('test','--offline','--locked','--profile','study','--bin','nyades-pulse','--features',$features,'--',
                         'elbow_diagnostic::','diagnostics::forensics','diagnostics::report','auto_elbow::','vr_source::','ui::motion::axis_scale')
        $env:LOCALAPPDATA=$old[6]
    }
    Check ((git rev-parse HEAD) -ceq $source -and @(git status --porcelain).Count -eq 0) 'Changed source during build'
    New-Item -ItemType Directory -Path $out | Out-Null
    $exe=Join-Path $out 'Nyades Pulse QA.exe'
    [IO.File]::Copy($built,$exe,$false)
    $hash=(Get-FileHash -LiteralPath $exe).Hash
    Check ($hash -ceq (Get-FileHash -LiteralPath $built).Hash) 'Candidate copy mismatch'
    [ordered]@{
        source_commit=$source; app_version='0.3.0-rc.32'; edition='private QA only'
        features=$features.Split(','); native_inputs_sha256=$pins; exe_sha256=$hash
        exe_bytes=(Get-Item -LiteralPath $exe).Length; publish=$false; ready_for_game=$false
    } | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath (Join-Path $out 'pulse-qa-build.json') -Encoding utf8
    "Pulse QA: $hash $((Get-Item -LiteralPath $exe).Length) bytes $exe"
} finally {
    $env:CARGO_TARGET_DIR,$env:CARGO_ENCODED_RUSTFLAGS,$env:CARGO_NET_OFFLINE,$env:NYADES_DASHBOARD_NATIVE_DIR,$env:CARGO_INCREMENTAL,$env:RUSTFLAGS,$env:LOCALAPPDATA=$old
    Pop-Location
}
