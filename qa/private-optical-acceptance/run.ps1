[CmdletBinding()]
param([Parameter(Mandatory)][string]$OpenVrCapi)
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\..')).Path
$header=(Resolve-Path -LiteralPath $OpenVrCapi).Path
if((Get-FileHash -LiteralPath $header).Hash -cne '024B12D2AE4FCDC96474120D1EBE4CB80C67E3419F9C3EB45EEA3DF873865922'){
    throw 'Expected exact Valve OpenVR v2.18.4 openvr_capi.h'
}
Push-Location -LiteralPath $root
try {
    $out='target\optical-acceptance-abi-'+[Guid]::NewGuid().ToString('N')
    [IO.Directory]::CreateDirectory((Join-Path $root $out))|Out-Null
    [IO.File]::Copy($header,(Join-Path $root "$out\openvr_capi.h"),$false)
    $vswhere=Join-Path ([Environment]::GetEnvironmentVariable('ProgramFiles(x86)')) 'Microsoft Visual Studio\Installer\vswhere.exe'
    $vs=(& $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath | Select-Object -First 1)
    if(!$vs){throw 'MSVC Build Tools required'}
    $dev=Join-Path $vs 'Common7\Tools\VsDevCmd.bat'
    $prep='call "'+$dev+'" -no_logo -arch=x64 -host_arch=x64 && '
    $object="$out\fake-optical-ref.obj"
    $exe="$out\optical-abi.exe"
    & $env:ComSpec /d /c ($prep+'cl /nologo /std:c11 /W4 /WX /O2 /MD /external:W0 /external:I'+$out+' /c qa\private-optical-acceptance\fake.c /Fo'+$object)
    if($LASTEXITCODE){throw 'C fixture build failed'}
    & rustc --edition 2024 --test --cfg 'feature="private-optical-acceptance"' qa/private-optical-acceptance/abi.rs -C ("link-arg="+$object) -o $exe
    if($LASTEXITCODE){throw 'Rust ABI proof build failed'}
    $imports=& $env:ComSpec /d /c ($prep+'dumpbin /nologo /imports '+$exe)
    if($LASTEXITCODE -or ($imports -join [Environment]::NewLine) -match '(?i)openvr_api\.dll|VR_InitInternal|VR_GetGenericInterface|CoCreateInstance'){
        throw 'Unexpected live OpenVR or COM imports'
    }
    & (Join-Path $root $exe)
    if($LASTEXITCODE){throw 'ABI/optical-source tests failed'}
    "ABI proof: $out"
} finally { Pop-Location }
