
param(
  [Parameter(Mandatory)][string]$App,
  [Parameter(Mandatory)][ValidatePattern('^[0-9A-Fa-f]{64}$')][string]$AppSha256,
  [Parameter(Mandatory)][ValidateSet('left','right')][string]$Hand,
  [Parameter(Mandatory)][ValidatePattern('^[A-Za-z0-9_.:-]{1,64}$')][string]$PhysicalReference,
  [switch]$OfflinePlaceholder,[switch]$ForearmBootstrap
)
$ErrorActionPreference='Stop'
function Check([bool]$Pass,[string]$Why){ if(!$Pass){throw $Why} }
function Run([string]$Exe,[string[]]$Arguments){ & $Exe @Arguments; Check ($LASTEXITCODE -eq 0) "Native command failed: $Exe ($LASTEXITCODE)" }
function NoVR {
    $q="Name='vrserver.exe' OR Name='vrmonitor.exe' OR Name='vrcompositor.exe' OR Name='vrstartup.exe' OR Name='vrdashboard.exe' OR Name='VRChat.exe'"
    Check (@(Get-CimInstance Win32_Process -Filter $q).Count -eq 0) 'Offline-only proof refuses a running VR process; no process was stopped'
}
NoVR
Check ($PhysicalReference -notmatch '^NYADES-PULSE-') 'Reference cannot be a virtual Nyades tracker'
Check (!$OfflinePlaceholder -or $PhysicalReference -ceq 'OFFLINE-PROOF-NOT-AN-OPTICAL-DEVICE') 'Use the explicit nonphysical placeholder for build-only evidence'
Check ($OfflinePlaceholder -or $PhysicalReference -cne 'OFFLINE-PROOF-NOT-AN-OPTICAL-DEVICE') 'Placeholder requires private non-install proof mode'
$repo=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../..')).Path
$app=(Resolve-Path -LiteralPath $App).Path
Check ((Get-FileHash -LiteralPath $app).Hash -ieq $AppSha256) 'App pin mismatch'
$v=Join-Path $repo 'vr-driver\vendor\openvr-2.18.4'
$drv=Join-Path $repo 'vr-driver\private_reference'
$base=Join-Path $repo 'vr-driver\nyades_pulse_elbow'
Check ((Get-FileHash -LiteralPath (Join-Path $v 'openvr_driver.h')).Hash -ceq '58B08C7E8E6836605C2BDB2B02459D43B6FE5D9DB0C8664AE78D697E8D17A17E') 'Valve SDK pin mismatch'
$id=[guid]::NewGuid().ToString('N')
$build=Join-Path $repo ("target\private-reference-NON-INSTALL-"+$id)
$private=Join-Path $build 'owner-only'
$driverId=if($ForearmBootstrap){'nyades_pulse_forearm'}else{'nyades_pulse_ref_acceptance'}
$driver=Join-Path $build $driverId
$binOut=Join-Path $driver 'bin\win64'
$resources=Join-Path $driver 'resources\settings'
foreach($dir in $private,$binOut,$resources){[IO.Directory]::CreateDirectory($dir)|Out-Null}
$sender=Join-Path $build 'Nyades Pulse Optical Trial.exe'
Copy-Item -LiteralPath $app -Destination $sender
Check ((Get-FileHash -LiteralPath $sender).Hash -ieq $AppSha256) 'Final EXE bytes differ'
$prep=(& $sender --prepare-local-reference-trial $Hand $PhysicalReference $private | Out-String)
Check ($LASTEXITCODE -eq 0) 'Private preparation failed'
$data=$prep|ConvertFrom-Json
Check ($data.state -ceq 'EnrolledPrivateGeometryOnly' -and !$data.ready_for_game -and !$data.installed -and !$data.d3) 'Bad preparation result'
Check ($data.producer_sha256 -ieq $AppSha256) 'Embedded client digest mismatch'
$credential=Join-Path $private 'private-reference.credential'
$policy=Join-Path $private 'local-policy.hpp'
Check ((Get-Item -LiteralPath $credential).Length -in 100..8192 -and (Test-Path -LiteralPath $policy -PathType Leaf)) 'Missing credential or generated policy'
$reopened=& $sender --check-local-reference-credential $Hand $PhysicalReference $credential | ConvertFrom-Json
Check ($LASTEXITCODE -eq 0 -and $reopened.status -eq 'LocalCredentialVerifiedNoMotion') 'Exact credential did not decrypt and reimport'
$wrong=& $sender --check-local-reference-credential $Hand 'DIFFERENT-REFERENCE-ALIAS' $credential | ConvertFrom-Json
Check ($LASTEXITCODE -eq 65 -and $wrong.status -eq 'PrivateCredentialInvalid') 'Wrong reference accepted'
if($ForearmBootstrap){
  '{"name":"nyades_pulse_forearm","directory":"","alwaysActivate":false,"resourceOnly":false,"redirectsDisplay":false,"prefersUpperDeviceIndices":true}' | Set-Content -LiteralPath (Join-Path $driver 'driver.vrdrivermanifest') -Encoding utf8NoBOM
}else{ Copy-Item -LiteralPath (Join-Path $drv 'driver.vrdrivermanifest') -Destination $driver }
if($ForearmBootstrap){
  '{"driver_nyades_pulse_forearm":{"enable":false,"allow_registration":false,"side":""}}' | Set-Content -LiteralPath (Join-Path $resources 'default.vrsettings') -Encoding utf8NoBOM
}else{ Copy-Item -LiteralPath (Join-Path $drv 'resources\settings\default.vrsettings') -Destination $resources }
$dll=Join-Path $binOut ("driver_"+$driverId+".dll")
$factory=Join-Path $build 'ExactPrivateFactoryProof.exe'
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
    if($ForearmBootstrap){$flags+=@('/DNYADES_FOREARM_BOOTSTRAP')}
    $link=@('/link','/INCREMENTAL:NO','/DYNAMICBASE','/HIGHENTROPYVA','/NXCOMPAT','/guard:cf','/Brepro')
    Run $cl ($flags+@('/c','/Fo:diag.obj',"$base\diagnostic_wire.cpp"))
    foreach($n in 'wire','provider','pipe','authority') {
        Run $cl ($flags+@('/c',"/Fo:$build\$n.obj","$drv\$n.cpp"))
    }
    Run $cl ($flags+@('/DNYADES_REF_ENROLLED_POLICY',"/I$private",'/c','/Fo:entry.obj',"$drv\entry.cpp"))
    Run $cl (@('/nologo','/LD',"/Fe:$dll",'provider.obj','wire.obj','pipe.obj','authority.obj','entry.obj','diag.obj','bcrypt.lib','advapi32.lib')+$link)
    Run $cl ($flags+@('/Fo:factory-proof.obj',"/Fe:$factory","$PSScriptRoot\native_factory_test.cpp")+$link)
    Run $factory @($dll)
} finally {
    Pop-Location
    $env:PATH,$env:INCLUDE,$env:LIB,$env:CL,$env:_CL_,$env:LINK,$env:_LINK_=$old
}
$hash=(Get-FileHash -LiteralPath $dll).Hash
$blocked=& $sender --run-steamvr-only-optical-probe $Hand $PhysicalReference $credential $dll $hash | ConvertFrom-Json
Check ($LASTEXITCODE -eq 69 -and $blocked.status -ceq 'RuntimeNotRunningInSupportedSession') 'Exact full path ran without supported runtime'
$preflight=& $sender --preflight | ConvertFrom-Json
Check ($LASTEXITCODE -eq 0 -and $preflight.status -ceq 'RuntimeNotRunningInSupportedSession' -and !$preflight.loaded_openvr) 'Preflight unexpectedly loaded OpenVR'
NoVR
$summary=[ordered]@{
  schema='nyades-private-optical-reference-candidate/v1'; status='PrivateOfflineProofOnly'; ready_for_game=$false
  registered=$false; steamvr_launched=$false; role_writes=0; d3=$false; placeholder=[bool]$OfflinePlaceholder
  exact_probe_dll_declined_other_host=$true; exact_sender_preflight_without_openvr=$true
  exact_dpapi_private_credential_reopened=$true; wrong_reference_declined=$true
  app='Nyades Pulse Optical Trial.exe'; app_bytes=(Get-Item -LiteralPath $sender).Length; app_sha256=$AppSha256.ToUpperInvariant()
  driver=($driverId+'/bin/win64/driver_'+$driverId+'.dll'); bootstrap_only=[bool]$ForearmBootstrap
  dll_bytes=(Get-Item -LiteralPath $dll).Length; dll_sha256=$hash
  enrolled_pubkey_sha256=$data.public_key_sha256; source=(git -C $repo rev-parse HEAD)
  candidate_directory=$build; manual_live_install_not_authorized=$true
}
[IO.File]::WriteAllText((Join-Path $build 'build-proof.json'),($summary|ConvertTo-Json -Depth 4)+[char]10,[Text.UTF8Encoding]::new($false))
Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'README.md') -Destination (Join-Path $build 'README-NO-INSTALL.md')
$summary|ConvertTo-Json -Depth 4
