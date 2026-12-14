[CmdletBinding()]
param(
    [string]$MsvcRoot = (Join-Path ([Environment]::GetEnvironmentVariable('ProgramFiles(x86)')) 'Microsoft Visual Studio\2022\BuildTools\VC\Tools\MSVC\14.44.35207'),
    [string]$WindowsSdk = (Join-Path ([Environment]::GetEnvironmentVariable('ProgramFiles(x86)')) 'Windows Kits\10'),
    [string]$SdkVersion = '10.0.26100.0',
    [switch]$StableBaseline,
    [switch]$StableHealth,
    [string]$RustProof,
    [string]$RustProofSha256
)
$ErrorActionPreference='Stop'
if($StableBaseline -and $StableHealth){throw 'Choose exactly one baseline mode'}
function Check([bool]$Pass,[string]$Failure) { if (!$Pass) { throw $Failure } }
function Run([string]$Exe,[string[]]$Arguments) {
    & $Exe @Arguments
    Check ($LASTEXITCODE -eq 0) "Native command failed: $Exe ($LASTEXITCODE)"
}
function VrAbsent {
    return @(Get-Process vrserver,vrmonitor,vrcompositor,vrstartup,vrdashboard,VRChat -ErrorAction SilentlyContinue).Count -eq 0
}
$repo=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$sourceHead=git -C $repo rev-parse HEAD
Check ($LASTEXITCODE -eq 0 -and $sourceHead -match '^[0-9a-f]{40}$') 'Could not identify source HEAD'
$dirty=@(git -C $repo status --porcelain -- vr-driver)
Check ($LASTEXITCODE -eq 0) 'Could not identify source state'
$sourceInputs=[ordered]@{}
foreach($inputFile in @(Get-ChildItem -LiteralPath $PSScriptRoot -File -Recurse | Sort-Object FullName)){
    $name=$inputFile.FullName.Substring($PSScriptRoot.Length+1).Replace('\','/')
    $sourceInputs[$name]=(Get-FileHash -LiteralPath $inputFile.FullName).Hash.ToLowerInvariant()
}
$drv=Join-Path $PSScriptRoot 'nyades_pulse_elbow'
$clientHeaders=Join-Path $repo 'qa\pulse-dashboard\native\valve'
Check ((Get-FileHash -LiteralPath (Join-Path $clientHeaders 'openvr.h')).Hash -eq '8A60C7FCA0541B5819DA9B0ECDBAEC9CB99A471887B652B62F034B96746B5FA9') 'Valve client header pin mismatch'
if($RustProof){
    $RustProof=(Resolve-Path -LiteralPath $RustProof).Path
    Check ($RustProofSha256 -match '^[0-9A-Fa-f]{64}$' -and (Get-FileHash -LiteralPath $RustProof).Hash -eq $RustProofSha256) 'Independent Rust fixture SHA mismatch'
}
$vendor=Join-Path $PSScriptRoot 'vendor\openvr-2.18.4'
$versionPin='58B08C7E8E6836605C2BDB2B02459D43B6FE5D9DB0C8664AE78D697E8D17A17E'
$licensePin='F56FF606104D4EF18E617921A75C73AD73B5A1A1D70C69590C29DE16919E04AD'
Check ((Get-FileHash -LiteralPath (Join-Path $vendor 'openvr_driver.h')).Hash -ceq $versionPin) 'Valve v2.18.4 header mismatch'
Check ((Get-FileHash -LiteralPath (Join-Path $vendor 'LICENSE')).Hash -ceq $licensePin) 'Valve license mismatch'
Check (VrAbsent) 'Close VR yourself before offline proof. This script never starts or stops another process.'
$build=Join-Path $repo "target\elbow-transport\proof-$([guid]::NewGuid().ToString('N'))"
$null=New-Item -ItemType Directory -Path $build
$bin=Join-Path $MsvcRoot 'bin\Hostx64\x64'
$cl=Join-Path $bin 'cl.exe'
$dump=Join-Path $bin 'dumpbin.exe'
$inc=Join-Path $WindowsSdk "Include\$SdkVersion"
$lib=Join-Path $WindowsSdk "Lib\$SdkVersion"
$orig=@($env:PATH,$env:INCLUDE,$env:LIB,$env:CL,$env:_CL_,$env:LINK,$env:_LINK_)
try {
    $env:PATH="$bin;$env:WINDIR\system32"
    $env:INCLUDE="$MsvcRoot\include;$inc\ucrt;$inc\shared;$inc\um"
    $env:LIB="$MsvcRoot\lib\x64;$lib\um\x64;$lib\ucrt\x64"
    $env:CL=$env:_CL_=$env:LINK=$env:_LINK_=''
    $flags=@('/nologo','/std:c++20','/utf-8','/EHsc','/permissive-','/sdl','/W4','/WX','/MT','/O2','/fp:precise','/guard:cf',"/external:I$vendor",'/external:W0')
    $link=@('/link','/INCREMENTAL:NO','/DYNAMICBASE','/HIGHENTROPYVA','/NXCOMPAT','/guard:cf','/Brepro')
    foreach($name in 'gate','provider','entry','trace','diagnostic_wire','diagnostic_pipe','signed_peer') {
        $defines=@()
        if($name -eq 'entry' -and !$StableBaseline){
            if($StableHealth){$defines+=@('/DNYADES_ELBOW_STABLE_HEALTH')}
            else {$defines+=@('/DNYADES_ELBOW_QA_TRACE')}
        }
        Run $cl ($flags+$defines+@('/c',"/Fo:$build\$name.obj","$drv\$name.cpp"))
    }
    if(!$StableBaseline) { Run $cl ($flags+@('/c',"/Fo:$build\sidecar.obj","$drv\sidecar.cpp")) }
    Push-Location -LiteralPath $build
    try {
        $dll='driver_nyades_pulse_elbow.dll'
        $shipLib=@('gate.obj','provider.obj','entry.obj','trace.obj','bcrypt.lib')
        $testDefines=@('/DELBOW_DLL_TEST')
        if(!$StableBaseline) {
            $shipLib+=@('sidecar.obj','shell32.lib','ole32.lib','uuid.lib')
            if($StableHealth){$testDefines+=@('/DEXPECT_STABLE_HEALTH')}
            else {$testDefines+=@('/DEXPECT_QA_TRACE')}
        }
        Run $cl ($flags+@('/LD',"/Fe:$dll")+$shipLib+$link)
        Run $cl ($flags+@('/Fo:gate-test.obj','/Fe:gate-test.exe',"$drv\tests\gate.cpp",'gate.obj')+$link)
        Run $cl ($flags+@('/Fo:host-test.obj','/Fe:host-test.exe',"$drv\tests\host.cpp",'provider.obj','gate.obj','trace.obj','bcrypt.lib')+$link)
        Run $cl ($flags+$testDefines+@('/Fo:factory-test.obj','/Fe:factory-test.exe',"$drv\tests\host.cpp",'provider.obj','gate.obj','trace.obj','bcrypt.lib')+$link)
        Run $cl ($flags+@('/Fo:wire-test.obj','/Fe:wire-test.exe',"$drv\tests\diagnostic_wire.cpp",'diagnostic_wire.obj','bcrypt.lib')+$link)
        Run $cl ($flags+@('/Fo:pipe-test.obj','/Fe:pipe-test.exe',"$drv\tests\diagnostic_pipe.cpp",'diagnostic_pipe.obj','diagnostic_wire.obj','bcrypt.lib','advapi32.lib')+$link)
        Run $cl ($flags+@('/Fo:trace-test.obj','/Fe:trace-test.exe',"$drv\tests\trace.cpp",'trace.obj','bcrypt.lib')+$link)
        Run $cl ($flags+@('/Fo:health-test.obj','/Fe:health-test.exe',"$drv\tests\health_trace.cpp",'trace.obj','bcrypt.lib')+$link)
        Run $cl ($flags+@('/Fo:peer-test.obj','/Fe:peer-test.exe',"$drv\tests\signed_peer.cpp",'signed_peer.obj','bcrypt.lib','wintrust.lib','crypt32.lib')+$link)
        Run $cl ($flags+@("/external:I$clientHeaders",'/Fo:trace-reader.obj','/Fe:trace-reader.exe',"$PSScriptRoot\client\read_trace_test.cpp")+$link)
        if(!$StableBaseline) {
            Run $cl ($flags+@('/Fo:sidecar-test.obj','/Fe:sidecar-test.exe',"$drv\tests\sidecar.cpp",'sidecar.obj','trace.obj','diagnostic_wire.obj','bcrypt.lib','shell32.lib','ole32.lib','uuid.lib')+$link)
        }
        if($RustProof) {
            Run $cl ($flags+@('/Fo:cross-test.obj','/Fe:cross-test.exe',"$drv\tests\diagnostic_cross.cpp",'diagnostic_pipe.obj','diagnostic_wire.obj','trace.obj','bcrypt.lib','advapi32.lib')+$link)
        }
        $exports=(& $dump /nologo /exports $dll) | Out-String
        Check ($LASTEXITCODE -eq 0 -and $exports -match '(?m)^\s+1\s+0\s+[A-Fa-f0-9]+\s+HmdDriverFactory\s*$') 'Missing OpenVR server driver factory'
        $imports=(& $dump /nologo /dependents $dll) | Out-String
        Check ($LASTEXITCODE -eq 0 -and $imports -notmatch 'openvr|vrclient|steam|ws2_32') 'Unexpected runtime, network or launcher dependency'
        $headers=(& $dump /nologo /headers $dll) | Out-String
        Check ($LASTEXITCODE -eq 0 -and $headers -match '8664 machine \(x64\)' -and $headers -match '\bDLL\b') 'Expected Win64 DLL'
        Run "$build\gate-test.exe" @()
        Run "$build\host-test.exe" @()
        Run "$build\wire-test.exe" @()
        Run "$build\pipe-test.exe" @()
        Run "$build\trace-test.exe" @()
        Run "$build\health-test.exe" @()
        Run "$build\peer-test.exe" @((Get-FileHash -LiteralPath "$build\peer-test.exe").Hash)
        Run "$build\trace-reader.exe" @()
        if(!$StableBaseline) {
            $private=Join-Path $build 'isolated-sidecar'
            New-Item -ItemType Directory -Path $private | Out-Null
            Run "$build\sidecar-test.exe" @($private)
        } else {
            Check ($imports -notmatch 'shell32|ole32') 'Default-off driver unexpectedly links the QA file writer'
        }
        if($RustProof){ Run "$build\cross-test.exe" @($RustProof) }
        # Compile and link the selected diagnostic protocol path with an empty
        # trust policy. It proves feature/ABI wiring but cannot open a live pipe.
        $policy=Join-Path $build 'empty-compiled-policy.hpp'
        [IO.File]::WriteAllText($policy,'inline auto nyades_elbow_diagnostic_policy() noexcept -> nyades::elbow::diag::PipePolicy { return {}; }')
        $entryFixture=Join-Path $build 'optional-entry.cpp'
        [IO.File]::WriteAllLines($entryFixture, [string[]]@('#define NYADES_ELBOW_DIAGNOSTIC_POLICY_HEADER "empty-compiled-policy.hpp"','#include "entry.cpp"'))
        Run $cl ($flags+@("/I$build","/I$drv",'/c','/Fo:entry-optional.obj',$entryFixture))
        Run $cl ($flags+@('/LD','/Fe:offline-diagnostic-abi.dll','entry-optional.obj','gate.obj','provider.obj',
                         'trace.obj','diagnostic_pipe.obj','diagnostic_wire.obj','bcrypt.lib','advapi32.lib')+$link)

        $bundle=Join-Path $build 'bundle'
        $driver=Join-Path $bundle 'nyades_pulse_elbow'
        $binDir=Join-Path $driver 'bin\win64'
        $null=New-Item -ItemType Directory -Path $binDir
        Copy-Item -LiteralPath (Join-Path $build $dll) -Destination (Join-Path $binDir $dll)
        Copy-Item -LiteralPath (Join-Path $drv 'driver.vrdrivermanifest') -Destination $driver
        Copy-Item -LiteralPath (Join-Path $drv 'resources') -Destination $driver -Recurse
        Copy-Item -LiteralPath (Join-Path $vendor 'LICENSE') -Destination (Join-Path $bundle 'LICENSE-OpenVR.txt')
        Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'README.md') -Destination (Join-Path $bundle 'README.txt')
        $mode=if($StableBaseline){'default-OFF'}elseif($StableHealth){'stable-health'}else{'QA-journal'}
        $metadata=[ordered]@{
            format=1
            edition='developer transport proof only'
            platform='windows-x64'; sdk='OpenVR v2.18.4'
            source_head=$sourceHead; source_dirty=($dirty.Count -gt 0); source_inputs=$sourceInputs
            valve_header_sha256=$versionPin.ToLowerInvariant()
            producer='not linked'; ready_for_game=$false; journal_mode=$mode; qa_trace_and_sidecar=(!$StableBaseline -and !$StableHealth)
            rust_cross_proof_sha256=$RustProofSha256
            signature=(Get-AuthenticodeSignature -LiteralPath (Join-Path $binDir $dll)).Status.ToString()
        }
        $metadata | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $bundle 'build.json') -Encoding utf8
        $expected=@{}
        foreach($file in @(Get-ChildItem -LiteralPath $bundle -File -Recurse)) {
            $name=$file.FullName.Substring($bundle.Length+1).Replace('\','/')
            $expected[$name]=(Get-FileHash -LiteralPath $file.FullName).Hash.ToLowerInvariant()
        }
        $checksum=Join-Path $bundle 'SHA256SUMS.txt'
        [IO.File]::WriteAllLines($checksum,[string[]]@($expected.Keys | Sort-Object | ForEach-Object {"$($expected[$_])  $_"}))
        $expected['SHA256SUMS.txt']=(Get-FileHash -LiteralPath $checksum).Hash.ToLowerInvariant()
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        $zip=Join-Path $build "nyades-elbow-transport-$mode-UNSIGNED-NOT-FOR-INSTALL.zip"
        [IO.Compression.ZipFile]::CreateFromDirectory($bundle,$zip)
        $archive=[IO.Compression.ZipFile]::OpenRead($zip)
        try {
            Check ($archive.Entries.Count -eq $expected.Count) 'ZIP has unexpected number of entries'
            $seen=@{}
            foreach($item in $archive.Entries) {
                $name=$item.FullName.Replace('\','/')
                Check ($expected.ContainsKey($name) -and !$seen.ContainsKey($name)) "Unexpected or duplicate entry: $name"
                $seen[$name]=$true
                $stream=$item.Open()
                try { Check ((Get-FileHash -InputStream $stream).Hash.ToLowerInvariant() -ceq $expected[$name]) "ZIP entry mismatch: $name" }
                finally { $stream.Dispose() }
            }
        } finally { $archive.Dispose() }
        $unzip=Join-Path $build 'unzip - чистая QA'
        [IO.Compression.ZipFile]::ExtractToDirectory($zip,$unzip)
        $copy=Join-Path $unzip "nyades_pulse_elbow\bin\win64\$dll"
        Check ((Get-FileHash -LiteralPath $copy).Hash -eq (Get-FileHash -LiteralPath (Join-Path $build $dll)).Hash) 'Clean extraction changed DLL'
        $manifest=Get-Content -LiteralPath (Join-Path $unzip 'nyades_pulse_elbow\driver.vrdrivermanifest') -Raw | ConvertFrom-Json
        $settings=Get-Content -LiteralPath (Join-Path $unzip 'nyades_pulse_elbow\resources\settings\default.vrsettings') -Raw | ConvertFrom-Json
        $defaults=$settings.driver_nyades_pulse_elbow
        $profile=Get-Content -LiteralPath (Join-Path $unzip 'nyades_pulse_elbow\resources\input\nyades_pulse_elbow_profile.json') -Raw | ConvertFrom-Json
        Check ($manifest.name -ceq 'nyades_pulse_elbow' -and !$manifest.alwaysActivate -and !$manifest.resourceOnly -and !$manifest.redirectsDisplay) 'Wrong or automatically active driver manifest'
        Check ($defaults.enable -eq $false -and $defaults.allow_registration -eq $false -and $defaults.side -ceq '' -and $null -eq $settings.trackers) 'Unsafe defaults or role writes in package'
        Check ($profile.jsonid -ceq 'input_profile' -and $profile.input_source.'/pose/raw'.type -ceq 'pose') 'Raw tracker profile missing'
        Check (VrAbsent) 'VR is running; skip offline proof'
        Run "$build\factory-test.exe" @($copy)
        Check (VrAbsent) 'A VR process appeared; no stop request sent'
        foreach($file in $copy,$zip){
            'SHA256 {0} {1} bytes {2}' -f (Get-FileHash -LiteralPath $file).Hash,(Get-Item -LiteralPath $file).Length,$file
        }
        "Artifact: $zip"
        "Authenticode: $($metadata.signature), not for installation"
    } finally { Pop-Location }
} finally {
    $env:PATH,$env:INCLUDE,$env:LIB,$env:CL,$env:_CL_,$env:LINK,$env:_LINK_=$orig
}
