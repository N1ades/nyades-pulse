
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
$build=Join-Path $repo ("target\forearm-discovery-proof-"+[guid]::NewGuid().ToString('N'))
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

    foreach($n in 'provider','gate','entry','trace'){
        Run $cl ($flags+@('/DNYADES_FOREARM_DISCOVERY','/c',"/Fo:$build\$n.obj","$drv\$n.cpp"))
    }
    $deps=@('provider.obj','gate.obj','entry.obj','trace.obj','bcrypt.lib')
    Run $cl ($flags+@('/LD','/Fe:driver_nyades_pulse_forearm.dll')+$deps+$link)
    Run $cl ($flags+@('/Fo:wrist-host.obj','/Fe:wrist-host.exe',"$drv\tests\wrist_host.cpp")+$deps+$link)
    Run (Join-Path $build 'wrist-host.exe') @((Join-Path $build 'driver_nyades_pulse_forearm.dll'))
    $null=New-Item -ItemType Directory -Path 'nyades_pulse_forearm\bin\win64','nyades_pulse_forearm\resources\settings'
    Copy-Item -LiteralPath 'driver_nyades_pulse_forearm.dll' -Destination 'nyades_pulse_forearm\bin\win64'
    '{"name":"nyades_pulse_forearm","directory":"","alwaysActivate":false,"resourceOnly":false,"redirectsDisplay":false,"prefersUpperDeviceIndices":true}' | Set-Content -LiteralPath 'nyades_pulse_forearm\driver.vrdrivermanifest' -Encoding utf8NoBOM
    '{"driver_nyades_pulse_forearm":{"enable":false,"allow_registration":false,"side":""}}' | Set-Content -LiteralPath 'nyades_pulse_forearm\resources\settings\default.vrsettings' -Encoding utf8NoBOM
    $digest=(Get-FileHash -LiteralPath 'driver_nyades_pulse_forearm.dll').Hash
    [ordered]@{package=(Join-Path $build 'nyades_pulse_forearm');dll_sha256=$digest;size=(Get-Item 'driver_nyades_pulse_forearm.dll').Length;registered=$false;valid_pose=$false;role_writes=0}|ConvertTo-Json
} finally {
    Pop-Location
    $env:PATH,$env:INCLUDE,$env:LIB,$env:CL,$env:_CL_,$env:LINK,$env:_LINK_=$old
}
NoVR
