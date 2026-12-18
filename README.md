# Ashcord

An open-source mod for Discord's native Rust desktop client ("phoenix"), in the
spirit of Vencord and BetterDiscord.

> Status: early. The loader, patch core, update pause, theme mod and pattern
> checker are written against build **2.0.101652** and still need testing in
> the real client. There is no in-client UI yet: settings live in a TOML file.

## How it works

`Discord.exe` imports `version.dll`, and Windows looks in the application folder
before System32. Ashcord ships a proxy `version.dll` that:

1. forwards every real `version.dll` export to `System32\version.dll`, loaded
   lazily on first call;
2. activates only in the client itself (`Discord.exe`, `DiscordPTB.exe`,
   `DiscordCanary.exe`) and is a plain forwarder in other processes;
3. sets up logging and reads the client build (e.g. `2.0.101652`) from the
   exe's version resource;
4. applies the patches in the catalogue, all inside `DllMain`, before the
   client's own code runs.

Nothing on disk is patched; the updater checks the exe's signature. Everything
Ashcord does happens in memory. Both current mods are data-only: neither
rewrites any code.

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
cargo build --release              # target/release/version.dll and ashcord-check.exe
cargo test
```

## Installing

```powershell
./scripts/install.ps1 -DiscordDir "<folder containing Discord.exe>"
./scripts/install.ps1 -DiscordDir "<same folder>" -Uninstall
```

Quit Discord fully (tray icon too) first. Discord installs each build in a new
folder, so after an update the DLL needs copying again.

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
| `ASHCORD_DISABLE`    | `1`: keep the DLL in place but don't activate (forwarding only) |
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

- `crates/loader`: the proxy `version.dll` (crate `ashcord-loader`)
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
