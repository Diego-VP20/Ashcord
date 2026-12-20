# Ashcord

An open-source mod for Discord's native Rust desktop client ("phoenix"), in the
spirit of Vencord and BetterDiscord.

> Status: early. The launcher, loader, patch core, update pause, theme mod and
> pattern checker are written against build **2.0.101652** and still need testing
> in the real client. There is no in-client UI yet: settings live in a TOML file.

## How it works

Discord loads its system DLLs from System32, so replacing a DLL in Discord's
folder no longer injects code. Ashcord instead uses a launcher, `ashcord.exe`:

1. finds the newest Discord install (or uses `--client`), checks that it is an
   x86_64 Discord client executable, and starts it **suspended**;
2. loads `ashcord_loader.dll` (which sits next to the launcher) into the suspended
   process with documented Win32 APIs and a full DLL path;
3. waits for `LoadLibraryW` to finish, then resumes Discord's main thread.

Because the DLL is loaded before the main thread runs, `DllMain` applies the
patches in the catalogue before any client code executes. The loader still
activates only in the Discord client executable and does nothing in other
processes. If loading fails, the launcher terminates the suspended process and
reports the error instead of leaving a stuck process behind.

Nothing on disk is patched, and no files are placed in Discord's install
folder. The updater still checks the exe's signature. Everything Ashcord does
happens in memory. Both current mods are data-only: neither rewrites any code.

### Builds

Patches declare which builds they support, and the catalogue lists the builds
it has been checked against (`KNOWN_BUILDS` in
[`crates/mods/src/catalogue.rs`](crates/mods/src/catalogue.rs)). On any other
build Ashcord runs **unmodded** and shows a one-time warning. Set
`unknown_build = "try"` to still apply the build-independent mods on an unknown
build.

## Mods

### Theme

Overrides Discord's colour tokens. The client embeds its theme file
(`themes/mana.json`: dark, light, darker and midnight, 752 colour tokens each)
as JSON text and parses it the first time a theme is needed. Ashcord rewrites
colour values in that text before then, keeping every value the same length,
so the client's own parser loads the new colours. See [docs/themes.md](docs/themes.md).

### Update pause

Discord's updater honours `DISCORD_DESKTOP_UPDATER=0` ("Updates are turned off
for this run"). With `[updates] pause = true`, Ashcord sets that variable for
the client, which keeps a new build from replacing one Ashcord supports until
Ashcord catches up. The pause is **off by default** and lifts by itself after
`max_pause_days` (at most 7) on the same build. The server can still enforce a
minimum version, so don't rely on it for long.

## Building

Needs a Rust toolchain targeting `x86_64-pc-windows-msvc`.

```sh
cargo build --release              # target/release/ashcord.exe, ashcord_loader.dll and ashcord-check.exe
cargo test
```

The launcher and loader binaries are statically linked against the CRT and
must stay together in the same folder.

## Installing

```powershell
./scripts/install.ps1              # release channel, Start Menu shortcut included
./scripts/install.ps1 -Channel ptb
./scripts/install.ps1 -Uninstall
```

The installer copies `ashcord.exe` and `ashcord_loader.dll` to
`%LOCALAPPDATA%\Ashcord\bin` and creates an **Ashcord** Start Menu shortcut.
Discord's install folder is not touched, so Discord updates do not overwrite
Ashcord. Quit Discord fully (tray icon too) first, then start it through the
shortcut or:

```powershell
& "$env:LOCALAPPDATA\Ashcord\bin\ashcord.exe"
```

The launcher picks the newest build folder (`phoenix-*`, or older `app-*`)
under `%LOCALAPPDATA%\Discord` (and the other channel folders with
`--channel`). You can also point it at a specific executable or pass arguments
through to Discord:

```powershell
ashcord --client "<path to Discord.exe>"
ashcord --channel canary -- --start-minimized
ashcord --wait                     # stay attached until Discord exits
```

If you used an older Ashcord version that copied `version.dll` into Discord's
folder, delete that file. Starting Discord directly (or letting its updater
restart it) bypasses Ashcord until you launch it through `ashcord.exe` again.

## Configuration

On first start Ashcord creates `%APPDATA%\Ashcord\settings.toml` with comments
for every option, and `%APPDATA%\Ashcord\themes\example.toml`.

| Setting                    | Default      | Effect |
|----------------------------|--------------|--------|
| `unknown_build`            | `"unmodded"` | `"try"` applies build-independent mods on unknown builds |
| `warn_unknown_build`       | `true`       | warn once per unknown build |
| `disabled_patches`         | `[]`         | patch ids to switch off (`"theme"`, `"pause-updates"`) |
| `updates.pause`            | `false`      | pause Discord's updater |
| `updates.max_pause_days`   | `3`          | days until the pause lifts (1 to 7) |
| `theme.file`               | `""`         | theme in the themes folder (or a full path) |

Environment variables:

| Variable             | Effect |
|----------------------|--------|
| `ASHCORD_DISABLE`    | `1`: inject the DLL but don't activate (no patches) |
| `ASHCORD_LOG`        | log level: `error`, `warn`, `info` (release default), `debug`, `trace` |
| `ASHCORD_LOG_DIR`    | log folder (default `%LOCALAPPDATA%\Ashcord\logs`) |
| `ASHCORD_CONFIG_DIR` | settings and themes folder (default `%APPDATA%\Ashcord`) |
| `ASHCORD_STATE_DIR`  | state folder (default `%LOCALAPPDATA%\Ashcord`) |
| `ASHCORD_FORCE`      | `1`: activate in any host process (for testing) |

Logs are written to `ashcord.log`; the previous run's log is kept as
`ashcord.prev.log`.

## Checking a new Discord build

```sh
ashcord-check "<path>\Discord.exe"                   # every signature and verify step
ashcord-check "<path>\Discord.exe" --theme my.toml   # also check a theme file
ashcord-check "<path>\Discord.exe" --tokens          # list colour token names
```

The checker reads the file only. It exits 0 when everything resolves, 1 when
something broke, and tells you when a build is ready to add to `KNOWN_BUILDS`.
See [docs/patches.md](docs/patches.md).

## Layout

- `crates/launcher`: the `ashcord.exe` launcher (crate `ashcord-launcher`)
- `crates/loader`: the injected `ashcord_loader.dll` (crate `ashcord-loader`)
- `crates/patch`: patch core: byte patterns, PE image view, signatures, memory
  writes, inline hooks (`ashcord-patch`)
- `crates/mods`: the patch catalogue, settings, state, update pause and theme
  mod (`ashcord-mods`)
- `crates/check`: the pattern checker (`ashcord-check`)

## Detection

Discord can tell that a client is modded (the `uses_client_mods` analytics
field, and crash reports that compare code in memory with the file on disk).
Ashcord doesn't try to hide. Its current mods change data, not code, but
using any client mod is at your own risk.
