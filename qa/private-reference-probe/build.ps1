
param([ValidateSet('Gate','All')][string]$Mode='All',[switch]$Forearm,[switch]$ForearmBootstrap)
$ErrorActionPreference='Stop'
function Check([bool]$Pass,[string]$Why){ if(!$Pass){throw $Why} }
function Run([string]$Exe,[string[]]$Arguments){ & $Exe @Arguments; Check ($LASTEXITCODE -eq 0) "Native command failed: $Exe ($LASTEXITCODE)" }
function NoVR {
    $q="Name='vrserver.exe' OR Name='vrmonitor.exe' OR Name='vrcompositor.exe' OR Name='vrstartup.exe' OR Name='vrdashboard.exe' OR Name='VRChat.exe'"
    Check (@(Get-CimInstance Win32_Process -Filter $q).Count -eq 0) 'Offline-only proof refuses a running VR process; no process was stopped'
}
NoVR
$repo=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../..')).Path
$v=Join-Path $repo 'vr-driver\vendor\openvr-2.18.4'
$drv=Join-Path $repo 'vr-driver\private_reference'
$base=Join-Path $repo 'vr-driver\nyades_pulse_elbow'
Check ((Get-FileHash -LiteralPath (Join-Path $v 'openvr_driver.h')).Hash -ceq '58B08C7E8E6836605C2BDB2B02459D43B6FE5D9DB0C8664AE78D697E8D17A17E') 'Valve SDK pin mismatch'
$build=Join-Path $repo ("target\optical-reference-proof-"+[guid]::NewGuid().ToString('N'))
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
    $testName=if($Forearm){ $flags+=@('/DNYADES_FOREARM_OUTPUT'); 'forearm_probe_test.cpp'}elseif($ForearmBootstrap){
      $flags+=@('/DNYADES_FOREARM_BOOTSTRAP'); 'forearm_bootstrap_test.cpp'
    }else{'probe_test.cpp'}
    $link=@('/link','/INCREMENTAL:NO','/DYNAMICBASE','/HIGHENTROPYVA','/NXCOMPAT','/guard:cf','/Brepro')
    Run $cl ($flags+@('/Fo:gate-test.obj','/Fe:gate-test.exe',"$PSScriptRoot\gate_test.cpp")+$link)
    Run (Join-Path $build 'gate-test.exe') @()
    if($Mode -eq 'All'){
        Run $cl ($flags+@('/c','/Fo:diag.obj',"$base\diagnostic_wire.cpp"))
        foreach($n in 'wire','provider','pipe'){
            Run $cl ($flags+@('/DNYADES_REF_OFFLINE_FIXTURE','/c',"/Fo:$build\$n.obj","$drv\$n.cpp"))
        }
        Run $cl ($flags+@('/Fo:probe-test.obj','/Fe:probe-test.exe',(Join-Path $PSScriptRoot $testName),'provider.obj','wire.obj','pipe.obj','diag.obj','bcrypt.lib','advapi32.lib')+$link)
        Run (Join-Path $build 'probe-test.exe') @()
        if($Forearm){
            Run $cl ($flags+@('/LD','/Fo:forearm_lab.obj','/Fe:forearm_lab.dll',"$PSScriptRoot\forearm_rust_lab.cpp",
              'provider.obj','wire.obj','pipe.obj','diag.obj','bcrypt.lib','advapi32.lib')+$link)
            $rust=Join-Path $env:USERPROFILE '.cargo\bin\rustc.exe'
            # rustup is in the caller's profile, no install or dependency download.
            Run $rust @('--edition','2024','--cfg','forearm_sender_lab','--cfg','feature="steamvr-forearm"',
              '-C',"link-arg=$build\forearm_lab.lib",'-o',"$build\forearm-sender.exe","$PSScriptRoot\forearm_sender_lab.rs")
            Run (Join-Path $build 'forearm-sender.exe') @()
        }
    }
    Write-Output "build=$build"
} finally {
    Pop-Location
    $env:PATH,$env:INCLUDE,$env:LIB,$env:CL,$env:_CL_,$env:LINK,$env:_LINK_=$old
}
NoVR
