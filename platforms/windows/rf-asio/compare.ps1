param(
    [string]$Bin = "$PSScriptRoot/../../../target/rf-asio/Release",
    [string]$Endpoint = $env:RF_ASIO_ENDPOINT,
    [int[]]$Frames = @(32,64,128),
    [int[]]$Rates = @(48000),
    [ValidateRange(250,600000)][int]$Duration = 5000,
    [switch]$Shared,
    [switch]$IncludeKS
)
$ErrorActionPreference = 'Stop'
$previousEndpoint = $env:RF_ASIO_ENDPOINT
$previousMode = $env:RF_ASIO_EXCLUSIVE
$previousBackend = $env:RF_ASIO_BACKEND
if ($IncludeKS -and $Shared) { throw 'KS requires exclusive access.' }
try {
    $env:RF_ASIO_EXCLUSIVE = if ($Shared) { '0' } else { '1' }
    $env:RF_ASIO_ENDPOINT = $Endpoint
    $failed = 0
    foreach ($rate in $Rates) {
        foreach ($size in $Frames) {
            $backends = @('portaudio','wasapi')
            if ($IncludeKS) { $backends += 'ks' }
            foreach ($backend in $backends) {
                $env:RF_ASIO_BACKEND = $backend
                $dll = if ($backend -eq 'portaudio') { 'RF-ASIO-PA.dll' } else { 'RF-ASIO.dll' }
                Write-Output "$backend exclusive=$env:RF_ASIO_EXCLUSIVE frames=$size Hz=$rate durationMs=$Duration"
                & "$Bin/rf-probe.exe" "$Bin/$dll" $size $rate $Duration
                if ($LASTEXITCODE) { $failed++ }
            }
        }
    }
    if ($failed) { throw "$failed probe runs failed" }
} finally {
    $env:RF_ASIO_ENDPOINT = $previousEndpoint
    $env:RF_ASIO_EXCLUSIVE = $previousMode
    $env:RF_ASIO_BACKEND = $previousBackend
}
