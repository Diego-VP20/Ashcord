<div align="center">

# 🔥 Ashcord

**Mods for Discord's new native desktop client.**<br>
Themes, privacy, quality-of-life tweaks and your own Rich Presence, for the Rust-powered Discord ("Phoenix").

[![CI](https://img.shields.io/github/actions/workflow/status/Diego-VP20/Ashcord/ci.yml?branch=main&label=CI&logo=github)](https://github.com/Diego-VP20/Ashcord/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/Diego-VP20/Ashcord?include_prereleases&label=release&color=ff6a3d)](https://github.com/Diego-VP20/Ashcord/releases)
[![License](https://img.shields.io/badge/license-MIT%20%2F%20Apache--2.0-blue)](#license)
![Windows x64](https://img.shields.io/badge/platform-Windows%20x64-0078d6?logo=windows)
![Written in Rust](https://img.shields.io/badge/written%20in-Rust-b7410e?logo=rust)
[![PRs welcome](https://img.shields.io/badge/PRs-welcome-brightgreen)](CONTRIBUTING.md)

[Install](#-install) · [Mods](#-mods) · [Settings](#%EF%B8%8F-settings) · [How it works](#-how-it-works) · [Contributing](#-contributing)

</div>

---

Discord rewrote its desktop app in Rust. There's no Electron and no JavaScript any more, so Vencord and BetterDiscord can't run on it.
**Ashcord is a mod built for the new client from scratch.** It loads into Discord's process before Discord's own code runs, and changes it in memory only. No file in Discord's folder is touched, so Discord updates can't break your install.

> **Status: early alpha.** Ashcord is checked against Discord build **2.0.101989**. On builds it hasn't been checked against, it steps aside and runs Discord unmodded rather than guess. Things will be rough around the edges; [bug reports](https://github.com/Diego-VP20/Ashcord/issues/new/choose) are gold.

## ✨ Why Ashcord

- 🎨 **Make Discord yours.** Full colour themes, or tint the whole app with one colour.
- 🕵️ **Keep more to yourself.** No crash reports, no analytics, no "is typing…", no tracking junk in the links you open.
- ⚡ **Small fixes that add up.** Search with the engine you like, open Spotify links in Spotify, stop F1 from opening the help centre.
- 🧩 **Settings you can click.** "Ashcord Settings" right in Discord's tray menu.
- ⌨️ **A command palette in Discord.** Press <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd> for every mod's commands, with toasts and panels drawn right over Discord.
- 🛡️ **Safe by design.** Every mod checks that what it's about to change looks exactly as expected first. If something doesn't match, Ashcord logs it and leaves Discord alone. Ashcord's mods don't change a single instruction of Discord's code.
- 🦀 **Native.** Written in Rust, like Phoenix itself. No runtime to install, and nothing of Ashcord runs while Discord is closed.

## 🧩 Mods

Every mod is **off by default**. Switch them on in [Ashcord Settings](#%EF%B8%8F-settings).

| Mod | What it does | |
|-----|--------------|---|
| 🎨 **Themes** | Recolour any of Discord's ~750 colour tokens with a small TOML file. [Theme guide →](docs/themes.md) | ✅ |
| 🖌️ **ClientTheme** | Tint all of Discord's backgrounds with one colour of your choice. | 🧪 |
| 🕵️ **NoTrack** | Stops crash reports (Sentry) and analytics from leaving your PC. | 🧪 |
| 🤫 **SilentTyping** | Nobody sees "… is typing" when you type. | 🧪 |
| 🧹 **ClearURLs** | Strips `utm_*`, `fbclid`, `si` and dozens of other trackers from links you open, with extra rules for YouTube, Spotify, X, Amazon, TikTok, Reddit and more. | 🧪 |
| 🔎 **ReplaceGoogleSearch** | "Search with Google" uses DuckDuckGo, Brave, Bing, Startpage, Ecosia, Kagi or any URL you like. | 🧪 |
| 📲 **OpenInApp** | Opens Spotify, Steam, Epic Games, Tidal and Deezer links in their desktop apps. | 🧪 |
| 💤 **CustomIdle** | Choose when Discord sets you to Idle, or stop it from doing so at all. | 🧪 |
| 🔕 **NoSystemBadge** | Hides the unread badge on the taskbar button and tray icon. | 🧪 |
| ⌨️ **NoF1** | F1 no longer opens Discord's help centre. | 🧪 |
| 🎮 **CustomRPC** | Show any Rich Presence you like ("Playing …", buttons, images, elapsed time). | 🧪 |
| ⏸️ **Update pause** | Holds Discord on a build Ashcord supports until Ashcord catches up (at most 7 days). | ✅ |

✅ tested in the real client · 🧪 new, checked against build 2.0.101989 with [`ashcord-check`](#-checking-a-new-discord-build) and **looking for testers**

Plus Ashcord's own features:

- 🔁 **Keep on restart.** When Discord restarts itself after an update, Ashcord comes back with it.
- 🧰 **Tray menu.** Right-click Discord's tray icon → **Ashcord Settings**.
- ⌨️ **Overlay.** Toasts, panels and a command palette (<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd>) over Discord's window. Mods use it to show you things; you use it to reach them.
- 🛟 **Unknown-build safety net.** A new Discord build runs unmodded, with a one-time notice, until it has been checked.

Many of these are native takes on [Vencord plugins](https://vencord.dev/plugins/) of the same name. Ashcord isn't affiliated with Vencord; it's just inspired by it. Want another one? [Request a mod](https://github.com/Diego-VP20/Ashcord/issues/new?template=mod_request.yml).

## 🚀 Install

1. **Download** the latest `ashcord-…-windows-x64.zip` from [Releases](https://github.com/Diego-VP20/Ashcord/releases) and unzip it anywhere.
2. **Quit Discord completely**: right-click the tray icon → Quit Discord.
3. **Run the installer** in PowerShell, from the unzipped folder:

   ```powershell
   powershell -ExecutionPolicy Bypass -File .\install.ps1 -TakeOver
   ```

That's it: start Discord the way you always do. `-TakeOver` points Discord's own Start Menu, desktop and taskbar shortcuts, and its "start with Windows" entry, at Ashcord. Leave it out if you'd rather start Discord through the separate **Ashcord** shortcut it creates.

<details>
<summary><b>More install options</b></summary>

```powershell
.\install.ps1 -Channel ptb          # PTB, Canary or Development instead of the release channel
.\install.ps1 -NoShortcut           # no Start Menu shortcuts
.\install.ps1 -Uninstall            # remove Ashcord and put Discord's shortcuts back
```

Ashcord installs to `%LOCALAPPDATA%\Ashcord\bin`. Settings live in `%APPDATA%\Ashcord`, logs in `%LOCALAPPDATA%\Ashcord\logs`. Uninstalling leaves your settings, themes and logs in place.

The launcher can also be run directly:

```powershell
ashcord                              # newest Discord build on the release channel
ashcord --channel canary -- --start-minimized
ashcord --client "D:\Discord\phoenix-2.0.101989\Discord.exe"
ashcord --settings                   # open Ashcord Settings
```

If Discord is already running without Ashcord, the launcher offers to restart it with Ashcord.
</details>

## ⚙️ Settings

Right-click Discord's tray icon → **Ashcord Settings**, or use the **Ashcord Settings** Start Menu shortcut. Flip switches, pick a theme and a colour, then hit **Save & restart Discord**.

Prefer text files? Everything lives in `%APPDATA%\Ashcord\settings.toml`, with a comment on every option. The settings window keeps your comments and formatting when it saves.

<details>
<summary><b>Environment variables (for troubleshooting)</b></summary>

| Variable | Effect |
|----------|--------|
| `ASHCORD_DISABLE=1` | load Ashcord but don't change anything |
| `ASHCORD_LOG` | log level: `error`, `warn`, `info` (default), `debug`, `trace` |
| `ASHCORD_LOG_DIR` | log folder (default `%LOCALAPPDATA%\Ashcord\logs`) |
| `ASHCORD_CONFIG_DIR` | settings and themes folder (default `%APPDATA%\Ashcord`) |
| `ASHCORD_STATE_DIR` | state folder (default `%LOCALAPPDATA%\Ashcord`) |
| `ASHCORD_FORCE=1` | activate in any process (for tests) |

</details>

## 🔬 How it works

```mermaid
flowchart LR
    A["ashcord.exe"] -->|"starts suspended"| B["Discord.exe"]
    A -->|"loads"| C["ashcord_loader.dll"]
    C -->|"before Discord's first instruction"| D{"Known build?"}
    D -->|yes| E["Apply enabled mods in memory"]
    D -->|no| F["Run unmodded and say so"]
    E --> G["Discord starts, modded"]
    F --> G
```

1. **Launch.** `ashcord.exe` starts Discord **suspended** and loads `ashcord_loader.dll` into it, using only documented Windows APIs. Then it lets Discord run.
2. **Check.** The loader reads Discord's build number. Every mod has *signatures*: byte patterns that must match exactly before anything is changed.
3. **Mod.** Mods work in one of three ways, from safest to most powerful:
   - **Data patches** rewrite strings and embedded files in memory, keeping each one the same length (themes, NoTrack, SilentTyping).
   - **Import hooks** reroute the Windows functions Discord calls, such as opening a link or reading idle time. They find their targets by name, so they keep working across Discord updates.
   - **Discord's own Rich Presence pipe**, the same documented protocol games use (CustomRPC).
4. **Follow.** When Discord restarts itself, Ashcord loads into the new process before it runs too.
5. **Show.** Ashcord starts its overlay, a separate process that draws toasts, panels and the command palette over Discord's window. Mods only send it data, so a UI problem can never take Discord down.

Nothing is written to Discord's install folder, and the exe on disk stays exactly as Discord shipped it.

## 🧪 Checking a new Discord build

Discord ships often. `ashcord-check` reads a `Discord.exe` from disk, without running it, and tells you whether every mod still finds its targets:

```powershell
ashcord-check                          # the newest Phoenix installed
ashcord-check "$env:LOCALAPPDATA\Discord\phoenix-2.0.101989\Discord.exe"
ashcord-check <exe> --theme my.toml    # also validate a theme file
ashcord-check <exe> --tokens           # list colour token names, for theme authors
ashcord-check <exe> --imports          # list the Windows functions Discord imports, for hook authors
```

All green? It ends by saying which list the build can join. [Here's how →](docs/updating.md)

## 🤝 Contributing

Ashcord is young, and **this is the best time to get involved.** The new client is largely unexplored, and every map, signature and mod you contribute shapes what Ashcord becomes.

- 🐛 **Found a bug?** [Open an issue](https://github.com/Diego-VP20/Ashcord/issues/new/choose) and attach `ashcord.log`.
- 🆕 **Discord updated and Ashcord stepped aside?** File a [new build report](https://github.com/Diego-VP20/Ashcord/issues/new?template=new_build.yml), or run `ashcord-check` and send the PR yourself.
- 🧪 **Try the 🧪 mods** and tell me how they behave.
- 🧩 **Port a Vencord plugin.** Pick one, then open a mod request to talk through the approach.
- 🖼️ **Give your mod a UI.** Settings, toasts, palette commands and panels take a few lines each. See the [UI guide](docs/ui.md).
- 🔍 **Reverse-engineer Phoenix.** Write-ups count as much as code. Open leads:
  - Phoenix carries an internal, JSON-described catalogue of its own UI actions (for example, opening a link through the "Leaving Discord" check). Mapping how those actions are dispatched would open the door to real in-app UI mods.
  - Discord's own crates (`client`, `views`, `view-rules`, `ui-state-contract`, `mana_gpui`) and its layout engine (`taffy`) all leave strings in the binary. Mapping them is how in-app settings pages and new UI will become possible.
  - Phoenix runs a local, token-protected interface for its own tools. Nobody has looked at it yet. It's a lead for research only: anything that touches it must never expose the token.

Read the **[contributing guide](CONTRIBUTING.md)** for setup, the workspace tour and how to write your first mod. Please also follow the [code of conduct](CODE_OF_CONDUCT.md). Security issue? See [SECURITY.md](SECURITY.md).

<details>
<summary><b>Build from source</b></summary>

You need Rust (stable, `x86_64-pc-windows-msvc`) and the Visual Studio C++ build tools.

```powershell
cargo build --release --workspace   # ashcord.exe, ashcord_loader.dll, ashcord-check.exe in target\release
cargo test --workspace
.\scripts\install.ps1                # installs your build
```

| Crate | What it is |
|-------|------------|
| `crates/launcher` | `ashcord.exe`: starts Discord with Ashcord, the settings window and the overlay |
| `crates/loader` | `ashcord_loader.dll`: runs inside Discord and applies the mods |
| `crates/inject` | loading a DLL into another process, shared by the launcher and the loader |
| `crates/patch` | the patch core: byte patterns, PE parsing, signatures, import hooks, memory writes |
| `crates/mods` | the mods, the settings file and the mod catalogue |
| `crates/ui` | the UI framework: views, settings schema, the overlay protocol and drawing |
| `crates/check` | `ashcord-check`, the signature checker |

</details>

## ⚠️ Disclaimer

Ashcord is not affiliated with or endorsed by Discord. Client mods are against Discord's Terms of Service, and Discord can tell that a client is modded. Ashcord doesn't try to hide that it's there. Use it at your own risk. Ashcord will never ship mods that get around payments (Nitro) or that keep messages other people deleted.

## License

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
