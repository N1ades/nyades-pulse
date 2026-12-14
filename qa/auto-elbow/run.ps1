# Explicit test-only C/rustc runner. Never builds Cargo or loads OpenVR.
[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\..')).Path
Push-Location -LiteralPath $root
try {
    $out = Join-Path $root 'target\arm-fixtures\abi'
    [IO.Directory]::CreateDirectory($out) | Out-Null
    $vswhere = Join-Path ([Environment]::GetEnvironmentVariable('ProgramFiles(x86)')) 'Microsoft Visual Studio\Installer\vswhere.exe'
    if (!(Test-Path -LiteralPath $vswhere)) { throw 'MSVC Build Tools required (vswhere missing).' }
    $msvc = (& $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath | Select-Object -First 1)
    if (!$msvc) { throw 'MSVC x64 compiler not found.' }
    $dev = Join-Path $msvc 'Common7\Tools\VsDevCmd.bat'
    if (!(Test-Path -LiteralPath $dev)) { throw 'VS developer shell not found.' }

    $common = 'cl /nologo /std:c11 /W4 /WX /O2 /MD '
    $prep = 'call "' + $dev + '" -no_logo -arch=x64 -host_arch=x64 && '
    $native = $common + '/DABI_FAKE_STANDALONE qa\auto-elbow\fake_openvr.c /Fotarget\arm-fixtures\abi\fake_native.obj /Fetarget\arm-fixtures\abi\fake_native.exe'
    & $env:ComSpec /d /c ($prep + $native)
    if ($LASTEXITCODE -ne 0) { throw 'C ABI executable build failed.' }
    & (Join-Path $out 'fake_native.exe')
    if ($LASTEXITCODE -ne 0) { throw 'Standalone C ABI tests failed.' }

    $linkable = $common + '/c qa\auto-elbow\fake_openvr.c /Fotarget\arm-fixtures\abi\fake_openvr.obj'
    & $env:ComSpec /d /c ($prep + $linkable)
    if ($LASTEXITCODE -ne 0) { throw 'C object build failed.' }
    $exe = Join-Path $out 'c_to_rust_abi.exe'
    & rustc --edition 2024 --test qa\auto-elbow\abi.rs -C debuginfo=0 -C 'link-arg=target\arm-fixtures\abi\fake_openvr.obj' -o $exe
    if ($LASTEXITCODE -ne 0) { throw 'C-to-Rust ABI test build failed.' }

    # Inspect before running. The OpenVR loader is compiled out with --test;
    # named runtime entry points and libraries must not appear in imports.
    $imports = & $env:ComSpec /d /c ($prep + 'dumpbin /nologo /imports target\arm-fixtures\abi\c_to_rust_abi.exe')
    if ($LASTEXITCODE -ne 0) { throw 'PE import inspection failed.' }
    if (($imports -join [Environment]::NewLine) -match '(?i)openvr_api\.dll|VR_InitInternal|VR_GetGenericInterface|CoCreateInstance') {
        throw 'Unexpected OpenVR/COM import in fake test executable.'
    }
    'PE fake harness imports: no OpenVR/COM entry points.'
    & $exe --test-threads=1 c_abi::
    if ($LASTEXITCODE -ne 0) { throw 'C-to-Rust ABI tests failed.' }
} finally {
    Pop-Location
}
