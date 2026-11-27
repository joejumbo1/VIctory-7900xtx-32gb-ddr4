<#
.SYNOPSIS
    Configures a fixed NVMe pagefile for 32 GB RAM systems running VIctory Series X (or reverts to Windows default).
    Run from an elevated (Administrator) PowerShell prompt. Reboot required to take full effect.
.EXAMPLE
    .\presets\Set-Pagefile-32GB.ps1 -SecondaryDrive E
.EXAMPLE
    .\presets\Set-Pagefile-32GB.ps1 -Revert
#>
param(
    [string]$PrimaryDrive = "C",
    [uint32]$PrimaryMB = 16384,
    [string]$SecondaryDrive = "",
    [uint32]$SecondaryMB = 32768,
    [switch]$Revert
)

$ErrorActionPreference = "Stop"

$isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole(
    [Security.Principal.WindowsBuiltInRole]::Administrator
)
if (-not $isAdmin) {
    Write-Error "Run this script from an Administrator PowerShell prompt."
    exit 1
}

$cs = Get-CimInstance Win32_ComputerSystem

if ($Revert) {
    Get-CimInstance Win32_PageFileSetting | Remove-CimInstance
    Set-CimInstance -InputObject $cs -Property @{ AutomaticManagedPagefile = $true }
    Write-Host "Reverted to Windows AutomaticManagedPagefile = True. Reboot to apply." -ForegroundColor Green
    exit 0
}

Set-CimInstance -InputObject $cs -Property @{ AutomaticManagedPagefile = $false }
Get-CimInstance Win32_PageFileSetting | Remove-CimInstance

New-CimInstance -ClassName Win32_PageFileSetting -Property @{
    Name        = "${PrimaryDrive}:\pagefile.sys"
    InitialSize = $PrimaryMB
    MaximumSize = $PrimaryMB
} | Out-Null

if ($SecondaryDrive -and ($SecondaryDrive -ne $PrimaryDrive)) {
    New-CimInstance -ClassName Win32_PageFileSetting -Property @{
        Name        = "${SecondaryDrive}:\pagefile.sys"
        InitialSize = $SecondaryMB
        MaximumSize = $SecondaryMB
    } | Out-Null
    Write-Host "Set ${PrimaryDrive}:\pagefile.sys = ${PrimaryMB} MB and ${SecondaryDrive}:\pagefile.sys = ${SecondaryMB} MB. Reboot to apply." -ForegroundColor Green
} else {
    Write-Host "Set ${PrimaryDrive}:\pagefile.sys = ${PrimaryMB} MB (consider 32768-49152 MB if using a single drive). Reboot to apply." -ForegroundColor Green
}
