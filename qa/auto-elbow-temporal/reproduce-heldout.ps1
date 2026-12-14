[CmdletBinding()]
param(
    [switch]$Full,
    [string]$Python = 'python',
    [string]$Runner = ''
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\..')).Path
$work = Join-Path $root 'target\temporal-fixtures'
if (-not $Runner) { $Runner = Join-Path $work 'temporal-replay.exe' }
$freeze = '4CBAD7465B27305D18947C6E2CF2A022CC539E580C1FB83280B6608E529D8E7E'
$record = Join-Path $PSScriptRoot 'heldout\aggregate-heldout.json'
if ((Get-FileHash -LiteralPath $record).Hash -ne '09755E0157F0AD9E7E83C7B1058F6FA3B7353444B97835E3D4E90CED94A0C97C') {
    throw 'Original signed-off aggregate does not match the recorded bytes.'
}
$source = Join-Path $PSScriptRoot 'heldout'
if (-not $Full) {
    & $Python -B (Join-Path $source 'temporal_qa.py') smoke
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    & $Python -B (Join-Path $source 'run_with_archive_alias.py') --self-test
    exit $LASTEXITCODE
}
if ((Get-FileHash -LiteralPath $Runner).Hash -ne $freeze) {
    throw 'Use the exact frozen replay executable; do not score a different build.'
}
$scratch = Join-Path $work ('heldout-' + [Guid]::NewGuid().ToString('N'))
$cohort = Join-Path $scratch 'heldout'
$helpers = 'Nyades Pulse - Elbow Real Motion QA'
$helperOut = Join-Path $scratch $helpers
New-Item -ItemType Directory -Force -Path $cohort,$helperOut | Out-Null
foreach ($name in 'temporal_qa.py','README.md','preregistration.json','run_with_archive_alias.py') {
    [IO.File]::Copy((Join-Path $source $name),(Join-Path $cohort $name),$false)
}
foreach ($name in 'fetch_study.py','mat_v5.py','score.py') {
    [IO.File]::Copy((Join-Path (Join-Path $PSScriptRoot $helpers) $name),(Join-Path $helperOut $name),$false)
}
# Opt-in public-data HTTP reading. No download of two full archives, testing of
# this computer's hardware, or change to the original aggregate.
& $Python -B (Join-Path $cohort 'run_with_archive_alias.py') run --runner $Runner --runner-sha256 $freeze
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
Get-FileHash -LiteralPath (Join-Path $cohort 'aggregate-heldout.json')
