[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$DriverFolder,
    [Parameter(Mandatory)][ValidatePattern('^[0-9A-Fa-f]{64}$')][string]$ExpectedSha,
    [Parameter(Mandatory)][ValidateSet('left','right')][string]$Side
)
$ErrorActionPreference='Stop'
$DriverDll=Join-Path $DriverFolder 'bin\win64\driver_nyades_pulse_forearm.dll'
$root=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../..')).Path
if((Get-FileHash -LiteralPath $DriverDll -Algorithm SHA256).Hash -ine $ExpectedSha){throw 'DLL checksum differs'}
$source=(Resolve-Path -LiteralPath $DriverFolder).Path
$out=Join-Path $root ("target\discovery-stage-"+[Guid]::NewGuid().ToString('N'))
$driver=Join-Path $out 'nyades_pulse_forearm'
$native=Join-Path $driver 'bin\win64'
[IO.Directory]::CreateDirectory($native)|Out-Null
Copy-Item -LiteralPath (Join-Path $source 'resources') -Destination $driver -Recurse
$dll=Join-Path $native 'driver_nyades_pulse_forearm.dll'
Copy-Item -LiteralPath $DriverDll -Destination $dll
if((Get-FileHash -LiteralPath $dll -Algorithm SHA256).Hash -ine $ExpectedSha){throw 'Copy checksum differs'}
$manifest=Get-Content -LiteralPath (Join-Path $source 'driver.vrdrivermanifest') -Raw | ConvertFrom-Json
if($manifest.name -cne 'nyades_pulse_forearm'){throw 'Unexpected driver identity'}
# Only this candidate's activation; no global SteamVR setting.
$manifest.alwaysActivate=$true
$manifest | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $driver 'driver.vrdrivermanifest') -Encoding utf8NoBOM
$defaults=Get-Content -LiteralPath (Join-Path $source 'resources\settings\default.vrsettings') -Raw | ConvertFrom-Json
$defaults.driver_nyades_pulse_forearm.enable=$true
$defaults.driver_nyades_pulse_forearm.allow_registration=$true
$defaults.driver_nyades_pulse_forearm.side=$Side
$defaults | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath (Join-Path $driver 'resources\settings\default.vrsettings') -Encoding utf8NoBOM
$serial=if($Side -eq 'left'){'NYADES-PULSE-FOREARM-L'}else{'NYADES-PULSE-FOREARM-R'}
[ordered]@{
  schema='nyades-pulse-discovery-only-stage/v1'; directory=$driver; serial=$serial; dll_sha256=$ExpectedSha
  registered=$false; config_edited=$false; valid_game_pose=$false
  # Plans only, never executed. Remove exactly the same add-on path.
  registry_add_arguments=@('adddriver',$driver); registry_rollback_arguments=@('removedriver',$driver)
} | ConvertTo-Json -Depth 4 | Tee-Object -FilePath (Join-Path $out 'registration-plan.json')
