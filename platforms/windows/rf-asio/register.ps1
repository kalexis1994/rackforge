#Requires -RunAsAdministrator
[CmdletBinding(SupportsShouldProcess)]
param([switch]$Uninstall)

$ErrorActionPreference = 'Stop'
if (![Environment]::Is64BitProcess) { throw 'Use 64-bit PowerShell.' }
$id = '{39B6DAE3-7841-42ED-B774-42F6B809DCAA}'
$asio = 'HKLM:\SOFTWARE\ASIO\RF-ASIO'
$cls = "HKLM:\SOFTWARE\Classes\CLSID\$id"
$server = "$cls\InprocServer32"
$folder = Join-Path $env:ProgramFiles 'RackForge\RF-ASIO'
$dll = Join-Path $folder 'RF-ASIO.dll'
$source = Join-Path $PSScriptRoot 'RF-ASIO.dll'
if (!(Test-Path -LiteralPath $source)) {
    $source = Join-Path $PSScriptRoot '..\..\..\target\rf-asio\Release\RF-ASIO.dll'
}
if ((Test-Path -LiteralPath $asio) -and (Get-Item -LiteralPath $asio).GetValue('CLSID') -ne $id) {
    throw 'The ASIO name belongs to a different driver.'
}
if ((Test-Path -LiteralPath $cls) -and
    (!(Test-Path -LiteralPath $server) -or (Get-Item -LiteralPath $server).GetValue('') -ne $dll)) {
    throw 'The COM class is already in use.'
}
if ($Uninstall) {
    if (!$PSCmdlet.ShouldProcess($dll, 'Unregister and remove RF-ASIO')) { return }
    foreach ($key in @($asio, $server, $cls)) {
        if (Test-Path -LiteralPath $key) { Remove-Item -LiteralPath $key }
    }
    if (Test-Path -LiteralPath $dll) { Remove-Item -LiteralPath $dll }
    return
}
if (!(Test-Path -LiteralPath $source -PathType Leaf)) { throw 'Build Release first.' }
if (!$PSCmdlet.ShouldProcess($dll, 'Install and register RF-ASIO')) { return }
New-Item -ItemType Directory -Path $folder -Force | Out-Null
Copy-Item -LiteralPath $source -Destination $dll -Force
foreach ($key in @($cls, $server, $asio)) {
    if (!(Test-Path -LiteralPath $key)) { New-Item -Path $key -Force | Out-Null }
}
Set-Item -LiteralPath $cls -Value 'RF-ASIO'
Set-Item -LiteralPath $server -Value $dll
Set-ItemProperty -LiteralPath $server -Name ThreadingModel -Value 'Both'
Set-ItemProperty -LiteralPath $asio -Name CLSID -Value $id
Set-ItemProperty -LiteralPath $asio -Name Description -Value 'RF-ASIO'
