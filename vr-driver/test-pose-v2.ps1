
param([ValidateSet('Wire','All')][string]$Mode='Wire',[string]$RustFixture='',[string]$RustFixtureSha='')
$ErrorActionPreference='Stop'
function Check([bool]$Pass,[string]$Why){ if(!$Pass){throw $Why} }
function Run([string]$Exe,[string[]]$Arguments){ & $Exe @Arguments; Check ($LASTEXITCODE -eq 0) "Native command failed: $Exe ($LASTEXITCODE)" }
function NoVR {
    $q="Name='vrserver.exe' OR Name='vrmonitor.exe' OR Name='vrcompositor.exe' OR Name='vrstartup.exe' OR Name='vrdashboard.exe' OR Name='VRChat.exe'"
    Check (@(Get-CimInstance Win32_Process -Filter $q).Count -eq 0) 'Offline-only proof refuses a running VR process; no process was stopped'
}
NoVR
$repo=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$v=Join-Path $PSScriptRoot 'vendor\openvr-2.18.4'
$drv=Join-Path $PSScriptRoot 'nyades_pulse_elbow'
Check ((Get-FileHash -LiteralPath (Join-Path $v 'openvr_driver.h')).Hash -ceq '58B08C7E8E6836605C2BDB2B02459D43B6FE5D9DB0C8664AE78D697E8D17A17E') 'Valve SDK pin mismatch'
$build=Join-Path $repo ("target\pose-v2-proof-"+[guid]::NewGuid().ToString('N'))
[IO.Directory]::CreateDirectory($build)|Out-Null
$msvc=Join-Path ([Environment]::GetEnvironmentVariable('ProgramFiles(x86)')) 'Microsoft Visual Studio\2022\BuildTools\VC\Tools\MSVC\14.44.35207'
$sdk=Join-Path ([Environment]::GetEnvironmentVariable('ProgramFiles(x86)')) 'Windows Kits\10'
$bin=Join-Path $msvc 'bin\Hostx64\x64'
$cl=Join-Path $bin 'cl.exe'
$inc=Join-Path $sdk 'Include\10.0.26100.0'
$lib=Join-Path $sdk 'Lib\10.0.26100.0'
$old=@($env:PATH,$env:INCLUDE,$env:LIB,$env:CL,$env:_CL_,$env:LINK,$env:_LINK_)
Push-Location -LiteralPath $build
try {
    $env:PATH="$bin;$env:WINDIR\system32"
    $env:INCLUDE="$msvc\include;$inc\ucrt;$inc\shared;$inc\um"
    $env:LIB="$msvc\lib\x64;$lib\um\x64;$lib\ucrt\x64"
    $env:CL=$env:_CL_=$env:LINK=$env:_LINK_=''
    $flags=@('/nologo','/std:c++20','/utf-8','/EHsc','/permissive-','/sdl','/W4','/WX','/MT','/O2','/fp:precise','/guard:cf',"/external:I$v",'/external:W0')
    $link=@('/link','/INCREMENTAL:NO','/DYNAMICBASE','/HIGHENTROPYVA','/NXCOMPAT','/guard:cf','/Brepro')
    foreach($n in 'pose_wire','diagnostic_wire'){Run $cl ($flags+@('/c',"/Fo:$build\$n.obj","$drv\$n.cpp"))}
    Run $cl ($flags+@('/Fo:pose-wire-test.obj','/Fe:pose-wire-test.exe',"$drv\tests\pose_wire.cpp",'pose_wire.obj','diagnostic_wire.obj','bcrypt.lib')+$link)
    Run (Join-Path $build 'pose-wire-test.exe') @()
    if($Mode -eq 'All'){
        foreach($n in 'gate','provider','trace'){Run $cl ($flags+@('/c',"/Fo:$build\$n.obj","$drv\$n.cpp"))}
        Run $cl ($flags+@('/Fo:pose-host-test.obj','/Fe:pose-host-test.exe',"$drv\tests\host.cpp",'gate.obj','provider.obj','trace.obj','bcrypt.lib')+$link)
        Run (Join-Path $build 'pose-host-test.exe') @()
        Run $cl ($flags+@('/c',"/Fo:$build\pose_feed.obj","$drv\pose_feed.cpp"))
        Run $cl ($flags+@('/DNYADES_ELBOW_V2_OFFLINE_FIXTURE','/c',"/Fo:$build\pose_fixture_feed.obj","$drv\pose_feed.cpp"))
        Run $cl ($flags+@('/c',"/Fo:$build\diagnostic_pipe.obj","$drv\diagnostic_pipe.cpp"))

        # Validate the optional production-shaped factory but provision no key,
        # no peer, no release profile. The fake host must receive no valid pose.
        $src=(Join-Path $drv 'entry.cpp').Replace('\','/')
        [IO.File]::WriteAllText((Join-Path $build 'empty-pose-policy.hpp'),
          'inline auto nyades_elbow_upper_arm_policy() noexcept -> nyades::elbow::posev2::Policy { return {}; }')
        [IO.File]::WriteAllLines((Join-Path $build 'never-enrolled-entry.cpp'),
          @('#define NYADES_ELBOW_POSE_POLICY_HEADER "empty-pose-policy.hpp"',('#include "'+$src+'"')))
        Run $cl ($flags+@("/I$build",'/c','/Fo:never-enrolled-entry.obj','never-enrolled-entry.cpp'))
        Run $cl ($flags+@('/LD','/Fe:never-enrolled-pose-driver.dll','never-enrolled-entry.obj','pose_feed.obj',
             'pose_wire.obj','diagnostic_wire.obj','gate.obj','provider.obj','trace.obj','bcrypt.lib','advapi32.lib')+$link)
        Run $cl ($flags+@('/DELBOW_DLL_TEST','/Fo:never-enrolled-host.obj','/Fe:never-enrolled-host.exe',
             "$drv\tests\host.cpp",'gate.obj','provider.obj','trace.obj','bcrypt.lib')+$link)
        Run (Join-Path $build 'never-enrolled-host.exe') @((Join-Path $build 'never-enrolled-pose-driver.dll'))
        [IO.File]::WriteAllLines((Join-Path $build 'forbidden-mixed-mode.cpp'),
          @('#define NYADES_ELBOW_V2_OFFLINE_FIXTURE','#include "never-enrolled-entry.cpp"'))
        $conflict=(& $cl @flags "/I$build" '/c' '/Fo:forbidden-mixed-mode.obj' 'forbidden-mixed-mode.cpp' 2>&1) | Out-String
        Check ($LASTEXITCODE -ne 0 -and $conflict -match 'No diagnostic or fixture authority') 'Fixture authority compiled inside release-shaped factory'
        'PASS compile-time fixture/production separation; unprovisioned factory emitted no valid pose.'
        if($RustFixture) {
            $RustFixture=(Resolve-Path -LiteralPath $RustFixture).Path
            Check ($RustFixtureSha -match '^[0-9A-Fa-f]{64}$' -and (Get-FileHash -LiteralPath $RustFixture).Hash -eq $RustFixtureSha) 'Rust mock fixture SHA mismatch'
            Run $cl ($flags+@('/DNYADES_ELBOW_V2_OFFLINE_FIXTURE','/Fo:pose-cross-test.obj','/Fe:pose-cross-test.exe',"$drv\tests\pose_cross.cpp",'pose_fixture_feed.obj','pose_wire.obj','diagnostic_wire.obj','gate.obj','provider.obj','trace.obj','bcrypt.lib','advapi32.lib')+$link)
            Run (Join-Path $build 'pose-cross-test.exe') @($RustFixture)
        }
    }
    NoVR
    "Evidence: $build"
} finally {
    $env:PATH,$env:INCLUDE,$env:LIB,$env:CL,$env:_CL_,$env:LINK,$env:_LINK_=$old
    Pop-Location
}
