[CmdletBinding()]
param(
    [string]$OutputDirectory = 'dist/windows-x86_64/RF-ASIO',
    [string]$Sdk = $env:CPAL_ASIO_DIR,
    [ValidateSet('Debug','Release')][string]$Configuration = 'Release'
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
if (!$Sdk) { $Sdk = Join-Path ([IO.Path]::GetTempPath()) 'asio_sdk' }
if (!(Test-Path (Join-Path $Sdk 'common/iasiodrv.h'))) {
    throw 'Set CPAL_ASIO_DIR to the ASIO SDK root before building RF-ASIO.'
}
$src = Join-Path $root 'platforms/windows/rf-asio'
$build = Join-Path $root 'target/rf-asio-desktop'
$dest = [IO.Path]::GetFullPath($OutputDirectory, $root)
cmake -S $src -B $build -A x64 "-DASIO_SDK=$Sdk" -DRF_COMPARE_PORTAUDIO=OFF
if ($LASTEXITCODE) { throw 'RF-ASIO configuration failed.' }
cmake --build $build --config $Configuration --parallel 4
if ($LASTEXITCODE) { throw 'RF-ASIO build failed.' }
ctest --test-dir $build -C $Configuration --output-on-failure
if ($LASTEXITCODE) { throw 'RF-ASIO tests failed.' }
New-Item -ItemType Directory -Force -Path $dest | Out-Null
foreach ($name in 'RF-ASIO.dll','rf-asio-settings.exe','rf-probe.exe') {
    Copy-Item -LiteralPath (Join-Path $build "$Configuration/$name") -Destination $dest -Force
}
foreach ($name in 'register.ps1','README.md','comparison.md') {
    Copy-Item -LiteralPath (Join-Path $src $name) -Destination $dest -Force
}
