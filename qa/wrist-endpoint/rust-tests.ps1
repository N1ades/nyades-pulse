# Execute only the synthetic elbow, inbox, camera and virtual input fixtures.
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\..')).Path
Push-Location -LiteralPath $root
try {
    $key=(Get-FileHash -LiteralPath 'qa\pulse-dashboard\native\source-sha256.txt').Hash.Substring(0,16)
    $src=Join-Path $root "target\dashboard-native-from-source\$key\out\embed\pulse_dashboard_02.lib"
    if(!(Test-Path -LiteralPath $src)) {& .\qa\pulse-dashboard\build-native.ps1}
    $sha=(Get-FileHash -LiteralPath $src).Hash
    $dst=Join-Path $root "target\wrist-qa\linked\$key"
    $profile=Join-Path $root 'target\arm-fixtures'
    New-Item -ItemType Directory -Force -Path $dst,$profile | Out-Null
    $lib=Join-Path $dst "pulse_dashboard.lib"
    if(!(Test-Path -LiteralPath $lib)){[IO.File]::Copy($src,$lib,$false)}
    if((Get-FileHash -LiteralPath $lib).Hash -ne $sha){throw 'Stale archive'}
    foreach($n in 'left.bin','right.bin'){
        $p=Join-Path $dst $n
        $clip=Resolve-Path "qa\pulse-dashboard\native\fixtures\$n"
        if(!(Test-Path -LiteralPath $p)){[IO.File]::Copy($clip,$p,$false)}
        if((Get-FileHash $p).Hash -ne (Get-FileHash $clip).Hash){throw 'Stale replay'}
    }
    $env:NYADES_DASHBOARD_NATIVE_DIR=$dst
    $env:CARGO_NET_OFFLINE='true'
    $env:CARGO_TARGET_DIR=Join-Path $root 'target\qa-tests'
    $env:CARGO_BUILD_JOBS=6
    $json=cargo test --locked --offline --bin nyades-pulse --features vr-dashboard --no-run --message-format=json
    if($LASTEXITCODE){throw 'Test compilation failed'}
    $bins=@($json|ConvertFrom-Json|Where-Object {$_.reason -eq 'compiler-artifact' -and $_.target.name -eq 'nyades-pulse' -and $_.profile.test -and $_.executable})
    if($bins.Count -ne 1){throw "Unexpected test executable count: $($bins.Count)"}
    $pi=[Diagnostics.ProcessStartInfo]::new()
    $pi.FileName=$bins[0].executable
    $pi.Arguments='elbow::tests:: elbow::temporal:: vr_source::tests:: ui::production_tests::motion:: app::frame::tests:: ui::focus::tests:: explicit_keyboard_actions_and_shortcuts_never_repeat app::native::measure::auto_fixture:: --include-ignored --test-threads=1'
    $pi.WorkingDirectory=$root
    $pi.UseShellExecute=$false
    $pi.CreateNoWindow=$true
    $pi.RedirectStandardOutput=$true
    $pi.RedirectStandardError=$true
    foreach($n in 'LOCALAPPDATA','APPDATA','USERPROFILE','TEMP','TMP'){$pi.Environment[$n]=$profile}
    $p=[Diagnostics.Process]::Start($pi)
    try{
        $o=$p.StandardOutput.ReadToEndAsync()
        $e=$p.StandardError.ReadToEndAsync()
        if(!$p.WaitForExit(360000)){throw "Timeout"}
        $s=$o.Result
        $s
        if($p.ExitCode -ne 0 -or $s -notmatch 'test result: ok\. (\d+) passed' -or [int]$Matches[1] -lt 55){
            $e.Result
            throw 'Rust fixture failure'
        }
    }finally{$p.Dispose()}
}finally{Pop-Location}
