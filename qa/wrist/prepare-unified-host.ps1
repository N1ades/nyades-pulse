
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$App,
    [Parameter(Mandatory)][ValidatePattern('^[0-9A-Fa-f]{64}$')][string]$AppSha256,
    [Parameter(Mandatory)][ValidateSet('left','right')][string]$Side,
    [Parameter(Mandatory)][ValidatePattern('^[A-Za-z0-9_.:-]{1,64}$')][string]$Controller,[switch]$StageActivation
)
$ErrorActionPreference='Stop'
function Check([bool]$Pass,[string]$Reason){if(!$Pass){throw $Reason}}
function Run([string]$Exe,[string[]]$Arguments){& $Exe @Arguments; Check ($LASTEXITCODE -eq 0) "Native command failed: $Exe ($LASTEXITCODE)"}
function NoVR {
 $q="Name='vrserver.exe' OR Name='vrmonitor.exe' OR Name='vrcompositor.exe' OR Name='vrstartup.exe' OR Name='vrdashboard.exe' OR Name='VRChat.exe'"
 Check (@(Get-CimInstance Win32_Process -Filter $q).Count -eq 0) 'No live VR processes allowed during private preparation'
}
NoVR
$repo=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../..')).Path
$app=(Resolve-Path -LiteralPath $App).Path
Check ((Get-FileHash -LiteralPath $app).Hash -ieq $AppSha256) 'App pin mismatch'
$v=Join-Path $repo 'vr-driver\vendor\openvr-2.18.4'
$drv=Join-Path $repo 'vr-driver\private_reference'
$base=Join-Path $repo 'vr-driver\nyades_pulse_elbow'
Check ((Get-FileHash -LiteralPath (Join-Path $v 'openvr_driver.h')).Hash -ceq '58B08C7E8E6836605C2BDB2B02459D43B6FE5D9DB0C8664AE78D697E8D17A17E') 'Valve header pin mismatch'
$runtime='C:\Program Files (x86)\Steam\steamapps\common\SteamVR\bin\win64\vrserver.exe'
$vrHash='509DBEA26305C9803A0D60F569A6CBD19794DC6304284623FCB3C128C59079FF'
Check ((Get-FileHash -LiteralPath $runtime).Hash -ceq $vrHash) 'Valve process pin mismatch'
$build=Join-Path $repo ("target\forearm-unified-NON-INSTALL-"+[guid]::NewGuid().ToString('N'))
$private=Join-Path $build 'private-policy'
$boot=Join-Path $private 'geometry-key'
$game=Join-Path $private 'forearm-key'
$driver=Join-Path $build 'nyades_pulse_forearm'
$binOut=Join-Path $driver 'bin\win64'
$resources=Join-Path $driver 'resources\settings'
foreach($dir in $boot,$game,$binOut,$resources){[IO.Directory]::CreateDirectory($dir)|Out-Null}
$sender=Join-Path $build 'Nyades Pulse Forearm QA.exe'
Copy-Item -LiteralPath $app -Destination $sender
Check ((Get-FileHash -LiteralPath $sender).Hash -ieq $AppSha256) 'Copied app pin mismatch'
function ProcessLocal([int]$exit,[string[]]$a){
    $p=Start-Process -FilePath $sender -ArgumentList $a -WindowStyle Hidden -Wait -PassThru
    Check ($p.ExitCode -eq $exit) "Private app exit $($p.ExitCode), expected $exit"
}
function Arg([string]$s){return '"' + $s + '"'}
ProcessLocal 0 @('--prepare-local-reference-trial',$Side,$Controller,(Arg $boot))
ProcessLocal 0 @('--prepare-forearm-host',(Arg $game))
$bc=Join-Path $boot 'private-reference.credential'
$gc=Join-Path $game 'forearm-host.credential'
ProcessLocal 0 @('--check-local-reference-credential',$Side,$Controller,(Arg $bc))
ProcessLocal 0 @('--check-forearm-host',(Arg $gc))
$bp=Get-Content -LiteralPath (Join-Path $boot 'preparation-proof.json') -Raw | ConvertFrom-Json
$gp=Get-Content -LiteralPath (Join-Path $game 'identity-proof.json') -Raw | ConvertFrom-Json
Check ($bp.producer_sha256 -ieq $AppSha256 -and $gp.app_sha256 -ieq $AppSha256 -and
       $bp.public_key_sha256 -cne $gp.public_key_sha256 -and !$gp.authorized_for_poses) 'Per-host key isolation failed'
# Only clear metadata read; sealed private blob is not printed or extracted.
$b=[IO.File]::ReadAllBytes($bc);$g=[IO.File]::ReadAllBytes($gc)
$session=[BitConverter]::ToUInt32($b,9)
$sideCode=if($Side -eq 'left'){1}else{2}
Check ($b.Length -ge 133 -and $g.Length -ge 128 -and $b[8] -eq $sideCode -and $session -ne 0) 'Credential binding shape'
function ByteArray([byte[]]$x){return '{'+($x -join ',')+'}'}
function Wide([string]$x){return 'std::wstring{'+(([int[]][char[]]$x | ForEach-Object {"wchar_t($_)"}) -join ',')+'}'}
function Hex([byte[]]$x){return [Convert]::ToHexString($x).ToLowerInvariant()}
$ref=ByteArray ([byte[]]$b[29..60])
$bootKey=ByteArray ([byte[]]$b[61..132])
$gameKey=ByteArray ([byte[]]$g[56..127])
$bootPipe='\\.\pipe\Nyades.Pulse.ForearmBootstrap.v3.Local.'+$session+'.'+(Hex ([byte[]]$b[13..28]))
$gamePipe='\\.\pipe\Nyades.Pulse.Forearm.v3.Local.'+$session+'.'+(Hex ([byte[]]$g[8..23]))
$publisher='{'+(Wide $sender)+','+(ByteArray ([Convert]::FromHexString($AppSha256)))+'}'
$valve='{'+(Wide $runtime)+','+(ByteArray ([Convert]::FromHexString($vrHash)))+'}'
$h=@(
 '// Generated locally; public keys, exact binary pins and opaque source digest only.'
 'static auto nyades_forearm_bootstrap_enrollment()->nyades::reference::authority::Enrollment {'
 '  using namespace nyades::reference;'
 ('  return {'+$publisher+','+$valve+','+(Wide $bootPipe)+','+$bootKey+',static_cast<Hand>('+$sideCode+'),'+$ref+',{{0.,0.,0.},{0.,0.,0.,1.}}};')
 '}'
 'static auto nyades_forearm_output_enrollment()->nyades::reference::authority::Enrollment {'
 '  using namespace nyades::reference;'
 ('  return {'+$publisher+','+$valve+','+(Wide $gamePipe)+','+$gameKey+',static_cast<Hand>('+$sideCode+'),'+$ref+',{{0.,0.,0.},{0.,0.,0.,1.}}};')
 '}'
)
$h | Set-Content -LiteralPath (Join-Path $private 'forearm-local-policy.hpp') -Encoding utf8NoBOM
'{"name":"nyades_pulse_forearm","directory":"","alwaysActivate":false,"resourceOnly":false,"redirectsDisplay":false,"prefersUpperDeviceIndices":true}' | Set-Content -LiteralPath (Join-Path $driver 'driver.vrdrivermanifest') -Encoding utf8NoBOM
'{"driver_nyades_pulse_forearm":{"enable":false,"allow_registration":false,"side":""}}' | Set-Content -LiteralPath (Join-Path $resources 'default.vrsettings') -Encoding utf8NoBOM
$dll=Join-Path $binOut 'driver_nyades_pulse_forearm.dll'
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
    $flags+=@('/DNYADES_FOREARM_OUTPUT','/DNYADES_FOREARM_DUAL')
    $link=@('/link','/INCREMENTAL:NO','/DYNAMICBASE','/HIGHENTROPYVA','/NXCOMPAT','/guard:cf','/Brepro')
    Run $cl ($flags+@('/c','/Fo:diag.obj',"$base\diagnostic_wire.cpp"))
    foreach($n in 'wire','provider','pipe','authority') {
        Run $cl ($flags+@('/c',"/Fo:$build\$n.obj","$drv\$n.cpp"))
    }
    Run $cl ($flags+@('/DNYADES_FOREARM_ENROLLED_POLICY',"/I$private",'/c','/Fo:entry.obj',"$drv\entry.cpp"))
    Run $cl (@('/nologo','/LD',"/Fe:$dll",'provider.obj','wire.obj','pipe.obj','authority.obj','entry.obj','diag.obj','bcrypt.lib','advapi32.lib')+$link)
    Run $cl ($flags+@('/Fo:factory-proof.obj',"/Fe:$factory","$repo\qa\private-reference-probe\native_factory_test.cpp")+$link)
    Run $factory @($dll)
} finally {
    Pop-Location
    $env:PATH,$env:INCLUDE,$env:LIB,$env:CL,$env:_CL_,$env:LINK,$env:_LINK_=$old
}

$hash=(Get-FileHash -LiteralPath $dll).Hash
ProcessLocal 0 @('--stage-unified-forearm-host',$Side,$Controller)
Check (Test-Path -LiteralPath (Join-Path $private 'unified.forearm-host') -PathType Leaf) 'Scoped per-PC capsule missing'
ProcessLocal 69 @('--run-steamvr-only-optical-probe',$Side,$Controller,(Arg $bc),(Arg $dll),$hash)
NoVR
if($StageActivation){
    # Sibling opt-in copies only. Never edit the inactive installed media
    # or call vrpathreg; whoever is authorized applies the selected side.
    $plan=Join-Path $build 'activation-plan'
    [IO.Directory]::CreateDirectory($plan)|Out-Null
    $manifest=Join-Path $driver 'driver.vrdrivermanifest'
    $settings=Join-Path $resources 'default.vrsettings'
    $m=Get-Content -LiteralPath $manifest -Raw|ConvertFrom-Json
    $s=Get-Content -LiteralPath $settings -Raw|ConvertFrom-Json
    Check ($m.name -ceq 'nyades_pulse_forearm' -and !$m.alwaysActivate -and !$s.driver_nyades_pulse_forearm.enable) 'Unexpected default driver state'
    $planData=[ordered]@{schema='nyades-forearm-activation-plan/v1'; side=$Side; registered=$false;
      add=@('adddriver',$driver); remove=@('removedriver',$driver); app_sha256=$AppSha256.ToUpperInvariant(); dll_sha256=$hash
      default_config_sha256=@((Get-FileHash -LiteralPath $manifest).Hash,(Get-FileHash -LiteralPath $settings).Hash)}
    Copy-Item -LiteralPath $manifest -Destination (Join-Path $plan 'driver.vrdrivermanifest.off')
    Copy-Item -LiteralPath $settings -Destination (Join-Path $plan 'default.vrsettings.off')
    $m.alwaysActivate=$true; $m|ConvertTo-Json|Set-Content -LiteralPath (Join-Path $plan 'driver.vrdrivermanifest.opt-in') -Encoding utf8NoBOM
    $s.driver_nyades_pulse_forearm.enable=$true
    $s.driver_nyades_pulse_forearm.allow_registration=$true
    $s.driver_nyades_pulse_forearm.side=$Side
    $s|ConvertTo-Json -Depth 4|Set-Content -LiteralPath (Join-Path $plan 'default.vrsettings.opt-in') -Encoding utf8NoBOM
    $planData|ConvertTo-Json -Depth 4|Set-Content -LiteralPath (Join-Path $plan 'plan.json') -Encoding utf8NoBOM
    Check ($planData.default_config_sha256[0] -ceq (Get-FileHash -LiteralPath $manifest).Hash -and
           $planData.default_config_sha256[1] -ceq (Get-FileHash -LiteralPath $settings).Hash) 'Default media changed'
}
Check ((Get-FileHash -LiteralPath $dll).Hash -ceq $hash) 'The staged addon DLL changed'
$record=[ordered]@{
  schema='nyades-forearm-unified-host/v1'; source=(git -C $repo rev-parse HEAD); directory=$build
  app_sha256=$AppSha256.ToUpperInvariant(); dll_sha256=$hash; app_bytes=(Get-Item -LiteralPath $sender).Length; dll_bytes=(Get-Item -LiteralPath $dll).Length
  side=$Side; protected_distinct_keys=$true; hardware_identity_live_verified=$false; exact_foreign_host_refused=$true
  installed=$false; registered=$false; game_ready=$false; live_mapping=$false; activation_plan=[bool]$StageActivation
  planned_add=@('adddriver',$driver); planned_remove=@('removedriver',$driver)
}
$record | ConvertTo-Json -Depth 4 | Tee-Object -FilePath (Join-Path $build 'unified-proof.json')
