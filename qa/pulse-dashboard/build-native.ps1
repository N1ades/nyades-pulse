[CmdletBinding()]
param()
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\..')).Path
$src=Join-Path $PSScriptRoot 'native'
$manifestKey=(Get-FileHash -LiteralPath (Join-Path $src 'source-sha256.txt')).Hash.Substring(0,16)
$work=Join-Path $root "target\dashboard-native-from-source\$manifestKey"
$out=Join-Path $work 'out\embed'
$pf=[Environment]::GetEnvironmentVariable('ProgramFiles(x86)')
$vc=Join-Path $pf 'Microsoft Visual Studio\2022\BuildTools\VC\Tools\MSVC\14.44.35207'
$bin=Join-Path $vc 'bin\Hostx64\x64'
$sdk=Join-Path $pf 'Windows Kits\10'
$inc=Join-Path $sdk 'Include\10.0.26100.0'
$libs=Join-Path $sdk 'Lib\10.0.26100.0'
if (!(Test-Path -LiteralPath (Join-Path $bin 'cl.exe'))) { throw 'MSVC 14.44.35207 x64 required.' }
New-Item -ItemType Directory -Force -Path $work,$out,(Join-Path $work 'valve') | Out-Null
foreach ($line in (Get-Content -LiteralPath (Join-Path $src 'source-sha256.txt'))) {
    $parts=$line -split '  ',2
    if ($parts.Length -ne 2 -or $parts[0] -notmatch '^[0-9A-F]{64}$' -or
        $parts[1] -notmatch '^(?:valve/)?[a-zA-Z0-9_.-]+$') { throw 'Bad native manifest entry.' }
    $origin=Join-Path $src $parts[1]
    $stage=Join-Path $work $parts[1]
    if ((Get-FileHash -LiteralPath $origin).Hash -ne $parts[0]) {throw "Native source changed: $origin"}
    if (!(Test-Path -LiteralPath $stage)) { [IO.File]::Copy($origin,$stage,$false) }
    if ((Get-FileHash -LiteralPath $stage).Hash -ne $parts[0]) {throw "Staged source mismatch: $stage"}
}
$saved=@($env:PATH,$env:INCLUDE,$env:LIB,$env:CL,$env:_CL_,$env:LINK,$env:_LINK_)
Push-Location -LiteralPath $work
try {
    $env:PATH="$bin;$env:WINDIR\system32"
    $env:INCLUDE="$vc\include;$inc\ucrt;$inc\shared;$inc\um;$inc\winrt"
    $env:LIB="$vc\lib\x64;$libs\um\x64;$libs\ucrt\x64"
    $env:CL='';$env:_CL_='';$env:LINK='';$env:_LINK_=''
    $flags=@('/nologo','/std:c++20','/utf-8','/EHsc','/permissive-','/sdl','/W4','/WX','/MD','/O2','/fp:precise','/guard:cf','/external:anglebrackets','/external:Ivalve','/external:W0','/DWIN32_LEAN_AND_MEAN','/DNOMINMAX','/DUNICODE','/D_UNICODE')
    & "$bin\cl.exe" @flags /c /Foout\embed\worker.obj worker.cpp
    if ($LASTEXITCODE) {throw 'Native implementation failed to compile.'}
    & "$bin\lib.exe" /nologo /Brepro /OUT:out\embed\pulse_dashboard_02.lib out\embed\worker.obj
    if ($LASTEXITCODE) {throw 'Native archive failed.'}
    Get-FileHash -LiteralPath (Join-Path $out 'pulse_dashboard_02.lib')
} finally {
    $env:PATH,$env:INCLUDE,$env:LIB,$env:CL,$env:_CL_,$env:LINK,$env:_LINK_=$saved
    Pop-Location
}
