<#
.SYNOPSIS
  Copies the Ashcord loader (version.dll) next to Discord.exe, or removes it.

.EXAMPLE
  ./scripts/install.ps1 -DiscordDir "$env:LOCALAPPDATA\Discord\app-2.0.101652"
  ./scripts/install.ps1 -DiscordDir "..." -Uninstall
#>
param(
    [Parameter(Mandatory)] [string] $DiscordDir,
    [ValidateSet('release', 'debug')] [string] $Profile = 'release',
    [switch] $Uninstall
)
$ErrorActionPreference = 'Stop'

$exe = Join-Path $DiscordDir 'Discord.exe'
if (-not (Test-Path $exe)) { throw "No Discord.exe in $DiscordDir" }
$target = Join-Path $DiscordDir 'version.dll'

if ($Uninstall) {
    if (Test-Path $target) { Remove-Item $target; Write-Host "Removed $target" }
    else { Write-Host "Nothing to remove" }
    return
}

$repo = Split-Path $PSScriptRoot -Parent
$built = Join-Path $repo "target\$Profile\version.dll"
if (-not (Test-Path $built)) {
    $flag = if ($Profile -eq 'release') { '--release' } else { '' }
    throw "$built not found. Run: cargo build $flag -p ashcord-loader"
}
if (Get-Process -Name Discord -ErrorAction SilentlyContinue) {
    Write-Warning 'Discord is running. Quit it fully (tray icon too) before installing.'
}
Copy-Item $built $target -Force
Write-Host "Installed $target"
Write-Host "Logs: $env:LOCALAPPDATA\Ashcord\logs\ashcord.log"
Write-Host "Settings: $env:APPDATA\Ashcord\settings.toml (created on first start)"
