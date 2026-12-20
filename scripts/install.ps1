<#
.SYNOPSIS
  Installs Ashcord (ashcord.exe + ashcord_loader.dll), or removes it.

.DESCRIPTION
  Ashcord lives outside Discord's install folder, so Discord updates never
  overwrite it. ashcord.exe finds the newest Discord build under
  %LOCALAPPDATA%\Discord (or the selected channel) and starts it with Ashcord.

  The files are taken from next to this script (a release zip) or, in a clone
  of the repository, from target\<profile>.

  -TakeOver also points Discord's own Start Menu, desktop and taskbar
  shortcuts, and its "start with Windows" entry, at Ashcord, so Discord always
  starts with Ashcord. The originals are saved and put back by -Uninstall.

.EXAMPLE
  ./install.ps1
  ./install.ps1 -TakeOver
  ./install.ps1 -Channel ptb
  ./install.ps1 -Uninstall
#>
param(
    [ValidateSet('release', 'debug')] [string] $Profile = 'release',
    [ValidateSet('release', 'ptb', 'canary', 'development')] [string] $Channel = 'release',
    [string] $Client,
    [string] $InstallDir = (Join-Path $env:LOCALAPPDATA 'Ashcord\bin'),
    [switch] $NoShortcut,
    [switch] $TakeOver,
    [switch] $Uninstall
)
$ErrorActionPreference = 'Stop'

$files = @('ashcord.exe', 'ashcord_loader.dll')
$targets = $files | ForEach-Object { Join-Path $InstallDir $_ }
$launcher = Join-Path $InstallDir 'ashcord.exe'
$programs = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs'
$shortcut = Join-Path $programs 'Ashcord.lnk'
$settingsShortcut = Join-Path $programs 'Ashcord Settings.lnk'
$takeoverFile = Join-Path $env:LOCALAPPDATA 'Ashcord\takeover.json'
$runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'

# Install folder and executable name of each release channel.
$channelName = @{
    release     = 'Discord'
    ptb         = 'DiscordPTB'
    canary      = 'DiscordCanary'
    development = 'DiscordDevelopment'
}[$Channel]
$discordHome = Join-Path $env:LOCALAPPDATA $channelName

$running = Get-Process -Name Discord, DiscordPTB, DiscordCanary, DiscordDevelopment, ashcord -ErrorAction SilentlyContinue
if ($running) {
    throw 'Discord or Ashcord is running. Quit everything completely (including the tray icon), then run this script again.'
}

$shell = New-Object -ComObject WScript.Shell

function Get-LauncherArgs {
    $list = @()
    if ($Client) { $list += "--client `"$Client`"" }
    if ($Channel -ne 'release') { $list += "--channel $Channel" }
    $list -join ' '
}

function Get-DiscordIcon {
    $icon = Join-Path $discordHome "$channelName.exe"
    if (Test-Path $icon) { "$icon,0" } else { $null }
}

function New-Shortcut([string] $Path, [string] $Arguments, [string] $Description, [string] $Icon) {
    New-Item -ItemType Directory -Path (Split-Path $Path) -Force | Out-Null
    $lnk = $shell.CreateShortcut($Path)
    $lnk.TargetPath = $launcher
    $lnk.Arguments = $Arguments
    $lnk.WorkingDirectory = $InstallDir
    $lnk.Description = $Description
    if ($Icon) { $lnk.IconLocation = $Icon }
    $lnk.Save()
    Write-Host "Created $Path"
}

# The shortcuts Discord makes for itself that start this channel.
function Get-DiscordShortcuts {
    $candidates = @(
        (Join-Path $programs 'Discord Inc\Discord.lnk'),
        (Join-Path ([Environment]::GetFolderPath('Desktop')) 'Discord.lnk'),
        (Join-Path $env:APPDATA 'Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar\Discord.lnk')
    )
    foreach ($path in $candidates) {
        if (-not (Test-Path $path)) { continue }
        $lnk = $shell.CreateShortcut($path)
        if ($lnk.TargetPath -and $lnk.TargetPath.StartsWith($discordHome, [StringComparison]::OrdinalIgnoreCase)) {
            $path
        }
    }
}

function Invoke-TakeOver {
    if (Test-Path $takeoverFile) {
        Write-Host 'Discord''s shortcuts already start Ashcord.'
        return
    }
    $saved = [ordered]@{ channel = $Channel; shortcuts = @(); run = $null }
    $icon = Get-DiscordIcon
    foreach ($path in Get-DiscordShortcuts) {
        $lnk = $shell.CreateShortcut($path)
        $saved.shortcuts += [ordered]@{
            path             = $path
            target           = $lnk.TargetPath
            arguments        = $lnk.Arguments
            workingDirectory = $lnk.WorkingDirectory
            icon             = $lnk.IconLocation
        }
        # Keep Discord's icon: an empty icon would show ashcord.exe's.
        if ((-not $lnk.IconLocation -or $lnk.IconLocation -eq ',0') -and $icon) {
            $lnk.IconLocation = $icon
        }
        $lnk.TargetPath = $launcher
        $lnk.Arguments = Get-LauncherArgs
        $lnk.WorkingDirectory = $InstallDir
        $lnk.Save()
        Write-Host "Pointed $path at Ashcord"
    }

    $run = (Get-ItemProperty -Path $runKey -Name $channelName -ErrorAction SilentlyContinue).$channelName
    if ($run) {
        $saved.run = [ordered]@{ name = $channelName; value = $run }
        $value = "`"$launcher`""
        $extra = Get-LauncherArgs
        if ($extra) { $value += " $extra" }
        if ($run -match '--start-minimized') { $value += ' -- --start-minimized' }
        Set-ItemProperty -Path $runKey -Name $channelName -Value $value
        Write-Host 'Discord now starts with Windows through Ashcord'
    }

    if (-not $saved.shortcuts -and -not $saved.run) {
        Write-Host 'No Discord shortcuts or start-with-Windows entry found to take over.'
        return
    }
    New-Item -ItemType Directory -Path (Split-Path $takeoverFile) -Force | Out-Null
    $saved | ConvertTo-Json -Depth 4 | Set-Content -Path $takeoverFile -Encoding utf8
}

function Undo-TakeOver {
    if (-not (Test-Path $takeoverFile)) { return }
    $saved = Get-Content $takeoverFile -Raw | ConvertFrom-Json
    foreach ($s in @($saved.shortcuts)) {
        if (-not $s -or -not (Test-Path $s.path)) { continue }
        $lnk = $shell.CreateShortcut($s.path)
        # Leave alone shortcuts that something else has changed since.
        if ($lnk.TargetPath -ne $launcher) { continue }
        $lnk.TargetPath = $s.target
        $lnk.Arguments = $s.arguments
        $lnk.WorkingDirectory = $s.workingDirectory
        $lnk.IconLocation = $s.icon
        $lnk.Save()
        Write-Host "Restored $($s.path)"
    }
    if ($saved.run) {
        $now = (Get-ItemProperty -Path $runKey -Name $saved.run.name -ErrorAction SilentlyContinue).($saved.run.name)
        if ($now -and $now.Contains($launcher)) {
            Set-ItemProperty -Path $runKey -Name $saved.run.name -Value $saved.run.value
            Write-Host 'Restored Discord''s start-with-Windows entry'
        }
    }
    Remove-Item $takeoverFile -Force
}

if ($Uninstall) {
    Undo-TakeOver
    foreach ($path in @($targets + $shortcut + $settingsShortcut)) {
        if (Test-Path $path) {
            Remove-Item $path -Force
            Write-Host "Removed $path"
        }
    }
    if ((Test-Path $InstallDir) -and -not (Get-ChildItem $InstallDir -Force)) {
        Remove-Item $InstallDir
    }
    Write-Host 'Uninstalled. Settings, themes and logs were left in place.'
    return
}

# A release zip has the files next to this script; a clone has them in target\.
$source = $PSScriptRoot
if (-not (Test-Path (Join-Path $source 'ashcord.exe'))) {
    $repo = Split-Path $PSScriptRoot -Parent
    $source = Join-Path $repo "target\$Profile"
    $buildCmd = if ($Profile -eq 'release') { 'cargo build --release --workspace' } else { 'cargo build --workspace' }
    foreach ($file in $files) {
        if (-not (Test-Path (Join-Path $source $file))) {
            throw "$file not found next to this script or in $source. Download a release zip, or run: $buildCmd"
        }
    }
}

New-Item -ItemType Directory -Path $InstallDir -Force | Out-Null
foreach ($file in $files) {
    Copy-Item (Join-Path $source $file) $InstallDir -Force
}
Write-Host "Installed to $InstallDir"

if (-not $NoShortcut) {
    New-Shortcut $shortcut (Get-LauncherArgs) 'Start Discord with Ashcord' (Get-DiscordIcon)
    New-Shortcut $settingsShortcut '--settings' 'Ashcord Settings' $null
}

if ($TakeOver) {
    Invoke-TakeOver
}

Write-Host ''
if ($TakeOver) {
    Write-Host 'Start Discord the way you always do: Ashcord comes along.'
} else {
    Write-Host 'Start Discord from the "Ashcord" shortcut in the Start Menu.'
    Write-Host 'Tip: run this again with -TakeOver to make Discord''s own shortcuts start Ashcord too.'
}
Write-Host 'Settings: right-click Discord''s tray icon > Ashcord Settings, or the "Ashcord Settings" shortcut.'
Write-Host "Logs:     $env:LOCALAPPDATA\Ashcord\logs\ashcord.log"
