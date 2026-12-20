<#
.SYNOPSIS
  Installs the Ashcord launcher (ashcord.exe + ashcord_loader.dll), or removes them.

.DESCRIPTION
  The launcher lives outside Discord's install folder, so Discord updates do
  not overwrite it. It finds the newest Discord build under
  %LOCALAPPDATA%\Discord (or the selected channel) and starts it with Ashcord.

.EXAMPLE
  ./scripts/install.ps1
  ./scripts/install.ps1 -Channel ptb
  ./scripts/install.ps1 -Uninstall
#>
param(
    [ValidateSet('release', 'debug')] [string] $Profile = 'release',
    [ValidateSet('release', 'ptb', 'canary', 'development')] [string] $Channel = 'release',
    [string] $Client,
    [string] $InstallDir = (Join-Path $env:LOCALAPPDATA 'Ashcord\bin'),
    [switch] $NoShortcut,
    [switch] $Uninstall
)
$ErrorActionPreference = 'Stop'

$targets = @('ashcord.exe', 'ashcord_loader.dll') | ForEach-Object { Join-Path $InstallDir $_ }
$shortcutDir = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs'
$shortcut = Join-Path $shortcutDir 'Ashcord.lnk'

$running = Get-Process -Name Discord, DiscordPTB, DiscordCanary, DiscordDevelopment, aschord -ErrorAction SilentlyContinue
if ($running) {
    throw 'Discord or Ashcord is running. Quit everything completely (including the tray icon), then run this script again.'
}

if ($Uninstall) {
    foreach ($target in $targets) {
        if (Test-Path $target) {
            Remove-Item $target -Force
            Write-Host "Removed $target"
        }
    }
    if (Test-Path $shortcut) {
        Remove-Item $shortcut -Force
        Write-Host "Removed $shortcut"
    }
    if ((Test-Path $InstallDir) -and -not (Get-ChildItem $InstallDir -Force)) {
        Remove-Item $InstallDir
    }
    Write-Host 'Uninstalled. Settings and logs were left in place.'
    return
}

$repo = Split-Path $PSScriptRoot -Parent
$builtExe = Join-Path $repo "target\$Profile\ashcord.exe"
$builtDll = Join-Path $repo "target\$Profile\ashcord_loader.dll"
$buildCmd = if ($Profile -eq 'release') { 'cargo build --release --workspace' } else { 'cargo build --workspace' }
foreach ($built in @($builtExe, $builtDll)) {
    if (-not (Test-Path $built)) {
        throw "$built not found. Run: $buildCmd"
    }
}

New-Item -ItemType Directory -Path $InstallDir -Force | Out-Null
Copy-Item $builtExe $InstallDir -Force
Copy-Item $builtDll $InstallDir -Force
Write-Host "Installed to $InstallDir"

if (-not $NoShortcut) {
    New-Item -ItemType Directory -Path $shortcutDir -Force | Out-Null
    $shell = New-Object -ComObject WScript.Shell
    $lnk = $shell.CreateShortcut($shortcut)
    $lnk.TargetPath = Join-Path $InstallDir 'ashcord.exe'
    $lnk.WorkingDirectory = $InstallDir
    $lnk.Description = 'Start Discord with Ashcord'
    $argsList = @()
    if ($Client) { $argsList += "--client `"$Client`"" }
    if ($Channel -ne 'release') { $argsList += "--channel $Channel" }
    $lnk.Arguments = $argsList -join ' '
    $lnk.Save()
    Write-Host "Created $shortcut"
}

Write-Host ''
Write-Host 'Quit Discord, then start it from the Ashcord shortcut (or aschord.exe).'
Write-Host "Settings: $env:APPDATA\Ashcord\settings.toml (created on first start)"
Write-Host "Logs:     $env:LOCALAPPDATA\Ashcord\logs\ashcord.log"
Write-Host ''
Write-Host 'If a previous Ashcord version copied version.dll into Discord''s folder, remove that file.'
