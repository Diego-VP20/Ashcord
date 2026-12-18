# Ashcord

An open-source mod for Discord's native Rust desktop client ("phoenix").

> Status: early. Only the loader exists so far. It gets into the client and
> detects the build, but it doesn't modify anything yet.

## How it works

`Discord.exe` imports `version.dll`, and Windows looks in the application folder
before System32. Ashcord ships a proxy `version.dll` that:

1. forwards every real `version.dll` export to `System32\version.dll`, loaded
   lazily on first call;
2. checks the host process. It activates only in the client itself
   (`Discord.exe`, `DiscordPTB.exe`, `DiscordCanary.exe`) and is a plain
   forwarder in helper processes;
3. sets up logging and reads the client build (e.g. `2.0.101652`) from the exe's
   version resource. That happens inside `DllMain`, before the client's own code
   runs.

Nothing on disk is patched. Everything Ashcord does happens in memory.

## Building

Needs a Rust toolchain targeting `x86_64-pc-windows-msvc`.

```sh
cargo build --release -p ashcord-loader   # -> target/release/version.dll
cargo test
```

To run the version-resource test against a real client, set
`ASHCORD_DISCORD_EXE` to the path of a `Discord.exe`.

## Installing

```powershell
./scripts/install.ps1 -DiscordDir "<folder containing Discord.exe>"
./scripts/install.ps1 -DiscordDir "<same folder>" -Uninstall
```

## Configuration

| Variable          | Effect                                                         |
|-------------------|----------------------------------------------------------------|
| `ASHCORD_DISABLE` | `1`: keep the DLL in place but don't activate (forwarding only) |
| `ASHCORD_LOG`     | log level: `error`, `warn`, `info` (release default), `debug`, `trace` |
| `ASHCORD_LOG_DIR` | log folder (default `%LOCALAPPDATA%\Ashcord\logs`)            |
| `ASHCORD_FORCE`   | `1`: activate in any host process (for testing)              |

Logs are written to `ashcord.log`. The previous run's log is kept as
`ashcord.prev.log`.

## Layout

- `crates/loader`: the proxy `version.dll` (crate `ashcord-loader`)
