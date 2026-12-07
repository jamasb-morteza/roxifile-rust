<#
.SYNOPSIS
Registers or removes an unprivileged RoxiFile Storage Mesh user logon task on Windows.
.DESCRIPTION
Runs `roxifile-mesh-agent.exe serve` under the current user account with confined shared root(s)
stored under `$env:LOCALAPPDATA\RoxiFile\agent-config.json`. Does not require Administrator rights.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $false)]
    [string]$BinaryPath = "$PSScriptRoot\roxifile-mesh-agent.exe",

    [Parameter(Mandatory = $false)]
    [string]$ConfigPath = "$env:LOCALAPPDATA\RoxiFile\agent-config.json",

    [Parameter(Mandatory = $false)]
    [string]$SharedRoot = "$env:USERPROFILE\RoxiFileShared",

    [Parameter(Mandatory = $false)]
    [int]$RootId = 1,

    [Parameter(Mandatory = $false)]
    [string]$ListenAddr = "0.0.0.0:41820",

    [switch]$Uninstall
)

$ErrorActionPreference = "Stop"
$TaskName = "RoxiFileMeshAgent"

if ($Uninstall) {
    Unregister-ScheduledTask -TaskName $TaskName -Confirm:$false -ErrorAction SilentlyContinue
    Write-Host "Removed scheduled task '$TaskName'."
    exit 0
}

if (-not (Test-Path -LiteralPath $BinaryPath)) {
    throw "Agent binary not found at: $BinaryPath"
}

$ConfigDir = Split-Path -Parent $ConfigPath
if (-not (Test-Path -LiteralPath $ConfigDir)) {
    New-Item -ItemType Directory -Path $ConfigDir -Force | Out-Null
}
if (-not (Test-Path -LiteralPath $SharedRoot)) {
    New-Item -ItemType Directory -Path $SharedRoot -Force | Out-Null
}

$Args = @(
    "serve",
    "--config", "`"$ConfigPath`"",
    "--root", "$RootId=`"$SharedRoot`"",
    "--listen", $ListenAddr,
    "--power", "desktop"
) -join " "

$Action = New-ScheduledTaskAction -Execute $BinaryPath -Argument $Args -WorkingDirectory $ConfigDir
$Trigger = New-ScheduledTaskTrigger -AtLogOn -User $env:USERNAME
$Settings = New-ScheduledTaskSettingsSet `
    -AllowStartIfOnBatteries `
    -DontStopIfGoingOnBatteries `
    -RestartCount 5 `
    -RestartInterval (New-TimeSpan -Minutes 1) `
    -ExecutionTimeLimit ([TimeSpan]::Zero)

Register-ScheduledTask `
    -TaskName $TaskName `
    -Action $Action `
    -Trigger $Trigger `
    -Settings $Settings `
    -Description "RoxiFile Storage Mesh unprivileged LAN/P2P agent" `
    -Force | Out-Null

Start-ScheduledTask -TaskName $TaskName
Write-Host "Installed and started unprivileged task '$TaskName'."
Write-Host "Config: $ConfigPath | Shared root ($RootId): $SharedRoot | Listen: $ListenAddr"
