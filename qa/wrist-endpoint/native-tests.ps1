[CmdletBinding()]
param([ValidateSet("ui","wrist","pipeline","host")][string]$Case="ui")
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\..')).Path
$src=Join-Path $root 'qa\pulse-dashboard\native'
$work=Join-Path $root 'target\wrist-qa'
$pf=[Environment]::GetEnvironmentVariable('ProgramFiles(x86)')
$vc=Join-Path $pf 'Microsoft Visual Studio\2022\BuildTools\VC\Tools\MSVC\14.44.35207'
$bin=Join-Path $vc 'bin\Hostx64\x64'
$sdk=Join-Path $pf 'Windows Kits\10'
$inc=Join-Path $sdk 'Include\10.0.26100.0'
$libs=Join-Path $sdk 'Lib\10.0.26100.0'
if ((Get-FileHash -LiteralPath (Join-Path $src 'valve\openvr.h')).Hash -ne '8A60C7FCA0541B5819DA9B0ECDBAEC9CB99A471887B652B62F034B96746B5FA9') { throw 'Wrong Valve SDK' }
$manifest=Get-Content -LiteralPath (Join-Path $PSScriptRoot 'actions.json') -Raw | ConvertFrom-Json
if (@($manifest.action_sets).Count -ne 1 -or $manifest.action_sets[0].name -cne '/actions/pulse' -or
    $manifest.action_sets[0].usage -cne 'single' -or @($manifest.actions).Count -ne 2 -or
    @($manifest.default_bindings).Count -ne 0) {throw 'Expected unbound QA-only action set'}
foreach ($hand in @('left','right')) {
    $items=@($manifest.actions | Where-Object { $_.name -ceq "/actions/pulse/in/wrist_$hand" -and
        $_.type -ceq 'skeleton' -and $_.skeleton -ceq "/skeleton/hand/$hand" -and $_.requirement -ceq 'optional' })
    if ($items.Count -ne 1) {throw "Invalid optional skeletal action for $hand"}
}
New-Item -ItemType Directory -Force -Path $work | Out-Null
$saved=@($env:PATH,$env:INCLUDE,$env:LIB,$env:CL,$env:_CL_,$env:LINK,$env:_LINK_)
Push-Location -LiteralPath $work
try {
    $env:PATH="$bin;$env:WINDIR\system32"
    $env:INCLUDE="$vc\include;$inc\ucrt;$inc\shared;$inc\um;$inc\winrt"
    $env:LIB="$vc\lib\x64;$libs\um\x64;$libs\ucrt\x64"
    $env:CL='';$env:_CL_='';$env:LINK='';$env:_LINK_=''
    $flags=@('/nologo','/std:c++20','/utf-8','/EHsc','/permissive-','/sdl','/W4','/WX','/MD','/O2','/fp:precise','/guard:cf','/external:anglebrackets',"/external:I$src\valve",'/external:W0','/DWIN32_LEAN_AND_MEAN','/DNOMINMAX','/DUNICODE','/D_UNICODE',"/I$src")
    & "$bin\cl.exe" @flags "/Fe$Case-qa.exe" "/Fo$Case-qa.obj" (Join-Path $PSScriptRoot "$Case.cpp") /link /INCREMENTAL:NO gdiplus.lib d3d11.lib dxgi.lib gdi32.lib user32.lib
    if ($LASTEXITCODE) {throw 'Native QA compilation failed'}
    & ".\$Case-qa.exe"
    if ($LASTEXITCODE) {throw "Native QA failed ($Case, exit $LASTEXITCODE)"}
} finally {
    $env:PATH,$env:INCLUDE,$env:LIB,$env:CL,$env:_CL_,$env:LINK,$env:_LINK_=$saved
    Pop-Location
}
