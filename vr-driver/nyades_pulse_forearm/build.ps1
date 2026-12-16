$ErrorActionPreference = "Stop"
$driverDir = $PSScriptRoot
$outBin = Join-Path $driverDir "bin\win64"
New-Item -ItemType Directory -Force -Path $outBin | Out-Null

$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
$vsPath = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
if (-not $vsPath) { throw "Visual Studio C++ build tools not found." }
$vcvars = Join-Path $vsPath "VC\Auxiliary\Build\vcvars64.bat"

$src = Join-Path $driverDir "driver.cpp"
$dll = Join-Path $outBin "driver_nyades_pulse_forearm.dll"
$obj = Join-Path $outBin "driver.obj"

$cmd = "`"$vcvars`" && cl.exe /nologo /std:c++20 /O2 /EHsc /W4 /MT /Brepro /LD `"$src`" /Fo:`"$obj`" /Fe:`"$dll`" /link /BREPRO /DEBUG:NONE"
cmd.exe /c $cmd
if ($LASTEXITCODE -ne 0) { throw "MSVC driver build failed with exit code $LASTEXITCODE" }

Remove-Item -Force -ErrorAction SilentlyContinue $obj, (Join-Path $outBin "driver_nyades_pulse_forearm.lib"), (Join-Path $outBin "driver_nyades_pulse_forearm.exp")
Write-Host "Built SteamVR driver: $dll"
