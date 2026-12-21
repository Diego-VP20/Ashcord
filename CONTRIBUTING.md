# Contributing to Ashcord

Thanks for wanting to help. Ashcord is a small project with a big, mostly
unmapped target: Discord's native desktop client, "Phoenix". Every bug report,
signature fix, mod and doc tweak moves it forward. You don't need to be a
reverse engineer to contribute, and you don't need permission to start.

If something in this guide is unclear or out of date, that's a bug too. Open
an issue or a PR.

## Table of contents

- [Ground rules](#ground-rules)
- [What I won't accept](#what-i-wont-accept)
- [Ways to help](#ways-to-help)
- [Where help is most wanted](#where-help-is-most-wanted)
- [Development setup](#development-setup)
- [Workspace tour](#workspace-tour)
- [Building and testing](#building-and-testing)
- [Running a dev build against Phoenix](#running-a-dev-build-against-phoenix)
- [Writing a mod](#writing-a-mod)
- [Supporting a new Discord build](#supporting-a-new-discord-build)
- [Testing expectations](#testing-expectations)
- [Commit messages](#commit-messages)
- [Pull requests](#pull-requests)
- [Issue triage and labels](#issue-triage-and-labels)
- [License](#license)

## Ground rules

- Be kind. Everyone here follows the [Code of Conduct](CODE_OF_CONDUCT.md).
- Never paste your Discord token, cookies or other secrets into an issue, PR or
  log excerpt. Redact first.
- Security problems go through [private reporting](SECURITY.md), not public
  issues.
- Don't commit Discord's binaries, decompiled code or extracted assets. Short
  byte patterns and string literals used for scanning are fine.

## What I won't accept

Ashcord is about making the client nicer for the person using it. It is not a
tool for cheating Discord, other users, or anyone's privacy. PRs and mod
requests in these categories will be closed:

- **Bypassing payments**, such as unlocking Nitro features you didn't pay for
  (FakeNitro and similar).
- **Capturing other people's content they chose to remove or keep private**,
  such as logging deleted or edited messages (MessageLogger and similar).
- **Token grabbers** or anything that reads, stores or sends account
  credentials.
- **Self-bots and automation of user accounts**: auto-replies, mass actions,
  scripted messaging, scraping.
- **Anything that hides Ashcord from Discord**, such as faking the
  `uses_client_mods` field or tampering with crash reports. Ashcord doesn't
  hide, on purpose.

If you're not sure where an idea falls, open a mod request and ask first.

## Ways to help

- **Report bugs** with the bug report form. Logs make the difference.
- **Report new Discord builds** with the "new build" form when Ashcord says a
  build is unsupported.
- **Request mods** with the mod request form.
- **Fix docs**: typos, missing steps, better examples.
- **Write code**: pick an issue labelled `good first issue` or `help wanted`,
  or one you care about. Comment on it so nobody duplicates your work.
- **Review PRs**: a second pair of eyes on a byte pattern or a hook is always
  welcome.

## Where help is most wanted

1. **Reverse engineering Phoenix.** Phoenix is a native Rust app with no
   JavaScript layer, so there is no webpack to hook into. Ashcord needs maps of its
   internals: where actions (sending a message, switching channels, opening
   settings) are dispatched, how its UI tree is built, and stable signatures to
   find those places across builds. Write-ups are as valuable as code. Use the
   `reverse-engineering` label.
2. **Porting more Vencord plugins.** Many [Vencord plugins](https://vencord.dev/plugins/)
   have a native equivalent waiting to be found. Pick one, check it's not on
   the [won't accept](#what-i-wont-accept) list, and open a mod request to
   discuss the approach.
3. **Supporting PTB and Canary.** The launcher already knows the channels, but
   the patch catalogue has only been checked against release builds. Running
   `ashcord-check` against PTB and Canary builds and fixing what breaks is a
   great way to learn the codebase.

## Development setup

You need:

- **Windows 10 or 11, x86_64.** Ashcord only targets Windows for now.
- **Rust stable** through [rustup](https://rustup.rs/), with the MSVC target:

  ```powershell
  rustup toolchain install stable
  rustup target add x86_64-pc-windows-msvc
  ```

- **Visual Studio Build Tools** with the "Desktop development with C++"
  workload (for the MSVC linker and Windows SDK). rustup offers to install it.
- **Discord desktop** (Phoenix) installed, for testing in the real client.
- Optional: a disassembler such as Ghidra, IDA Free, Binary Ninja or x64dbg
  if you want to find new patch targets.

The workspace links the CRT statically (see `.cargo/config.toml`), because the
loader runs inside a process Ashcord doesn't control. Don't remove that.

## Workspace tour

| Crate | Output | What it does |
|-------|--------|--------------|
| [`crates/launcher`](crates/launcher) | `ashcord.exe` | Finds the newest Discord install, starts it suspended, injects the loader, then resumes it. Also the Ashcord Settings window (`--settings`) and the overlay host (`--overlay`), both egui. |
| [`crates/inject`](crates/inject) | library | Loading a DLL into another process with documented Win32 APIs. Shared by the launcher and by the loader's keep-on-restart hook. |
| [`crates/loader`](crates/loader) | `ashcord_loader.dll` | Runs inside Discord. Detects the client build, sets up logging and runs the patch catalogue from `DllMain`, before any client code runs. In Discord's own launcher and updater it only installs the keep-on-restart hook. |
| [`crates/patch`](crates/patch) | library | The patch core: byte patterns, PE image view (sections and imports), signatures, memory writes, import-table hooks and inline hooks. Knows nothing about Discord. |
| [`crates/mods`](crates/mods) | library | The mod catalogue, settings (`%APPDATA%\Ashcord\settings.toml`), state, and the mods themselves. `KNOWN_BUILDS` lives in `src/catalogue.rs`. |
| [`crates/ui`](crates/ui) | library | The UI framework mods use: views, the settings schema, the overlay protocol and pipes, the mod-side `ui()` API, and (feature `egui`) the drawing shared by the settings window and the overlay. |
| [`crates/check`](crates/check) | `ashcord-check.exe` | Reads a `Discord.exe` from disk and verifies every signature and verify step. Never runs Discord. |

Other places:

- [`docs/patches.md`](docs/patches.md): how a patch is put together.
- [`docs/themes.md`](docs/themes.md): the theme format and how the theme mod works.
- [`docs/ui.md`](docs/ui.md): settings, toasts, palette commands and panels for mods.
- [`docs/research/phoenix-ui.md`](docs/research/phoenix-ui.md): mapping Phoenix's settings and menus for real UI integration, and the `ashcord-check` research flags.
- [`scripts/install.ps1`](scripts/install.ps1): installs a build to
  `%LOCALAPPDATA%\Ashcord\bin`, creates Start Menu shortcuts and, with
  `-TakeOver`, points Discord's own shortcuts at Ashcord.

## Building and testing

```powershell
cargo build --workspace              # debug build in target\debug
cargo build --release --workspace    # release build in target\release
cargo test --workspace               # unit and integration tests
cargo fmt --all                      # format
cargo clippy --workspace --all-targets -- -D warnings
```

The launcher and loader must sit in the same folder. `cargo build` puts them
together for you.

## Running a dev build against Phoenix

1. Quit Discord completely, including the tray icon.
2. Build and install the debug profile:

   ```powershell
   cargo build --workspace
   ./scripts/install.ps1 -Profile debug
   ```

3. Start it with debug logging. Child processes inherit the variable, so the
   loader inside Discord picks it up:

   ```powershell
   $env:ASHCORD_LOG = 'debug'      # or 'trace' for everything
   & "$env:LOCALAPPDATA\Ashcord\bin\ashcord.exe" --wait
   ```

   You can also run `target\debug\ashcord.exe` straight from the repo without
   installing. Add `--client "<path>\Discord.exe"` to pick a specific build or
   `--channel ptb` for another channel.

4. Read the log at `%LOCALAPPDATA%\Ashcord\logs\ashcord.log` (the previous run
   is kept as `ashcord.prev.log`):

   ```powershell
   Get-Content "$env:LOCALAPPDATA\Ashcord\logs\ashcord.log" -Wait
   ```

Handy switches while you work: `ASHCORD_DISABLE=1` injects the DLL but applies
nothing, and `ASHCORD_CONFIG_DIR` points settings at a scratch folder so you
don't touch your real ones. The full list is in the [README](README.md#configuration).

If Discord misbehaves, start it normally (without the launcher) to get back to
an unmodded client. Ashcord never changes files on disk.

## Writing a mod

Most mods react to Discord's events or change the messages you send. Write
those as plugins: [docs/plugins.md](docs/plugins.md) walks through a whole one,
and they need no signatures of their own.

For anything else, start with [docs/patches.md](docs/patches.md) for the shape
of a patch, and [docs/themes.md](docs/themes.md) for a worked example of a data
patch. Then:

1. Add a module under `crates/mods/src/` with a `pub static PATCH: ModPatch`.
2. Register it in `PATCHES` in `crates/mods/src/catalogue.rs`.
3. If it has options, add them to the settings in `crates/mods/src/config.rs`
   with a sensible default and a comment, declare them as a settings `Section`
   in the mod (the settings window draws them from that), and list the mod in
   the README. [docs/ui.md](docs/ui.md) shows how, and how to add toasts,
   palette commands and panels.
4. Run `ashcord-check` against the current Discord build until every signature
   passes.
5. Try it in the real client with debug logging on.

Phoenix has no JavaScript layer, so a mod works in one of three ways. Pick the
first one that can do the job:

1. **Patch data.** Rewrite strings, tables or embedded files in memory before
   the client reads them. This is the safest option: data patches don't show
   up in Discord's crash-report code comparison. The theme mod works this way.
   `crates/mods/src/data.rs` has helpers for same-length string rewrites;
   see `notrack.rs` and `silent_typing.rs`.
2. **Hook a Windows API that Discord calls.** For example, intercept a URL
   before it's opened, or change what the client sees from the OS. These hooks
   don't touch Discord's own code and tend to survive Discord updates.
   Declare a `hooks::Slot` for each function and install it from `apply`; see
   `idle.rs` for the smallest example and `links/` for a bigger one.
   `ashcord-check --imports` lists what Discord imports.
3. **Patch or hook Discord's compiled code.** Use this only when the first two
   can't reach what you need. Find targets through string references (`RefTo`
   then `FunctionStart`) rather than raw instruction bytes; they last longer
   across builds.

Rules every mod follows:

- **Every signature must pass `ashcord-check`** on each build the mod claims to
  support. A PR that adds or changes signatures includes the checker output.
- A mod must never take the client down. Return `Err` and let the runtime log
  it.
- Mods are opt-out by id through `disabled_patches`, so pick a short, stable,
  kebab-case id (`no-track`, `clear-urls`).
- Keep work in `DllMain` short. Install hooks there; do heavy lifting later,
  inside the hook.
- Use `Support::AnyBuild` only when the mod doesn't depend on build-specific
  code or data layouts. Otherwise list the builds with `Support::Builds`.
- Log what you changed at `info` and the details at `debug`.

## Supporting a new Discord build

When Discord updates, Ashcord runs unmodded on the new build until someone
checks it. That someone can be you.

1. Run the checker. Without an exe it checks the newest Phoenix installed:

   ```powershell
   cargo run --release -p ashcord-check
   ```

2. Fix any `FAIL` lines. The checker ends by saying which list the build can
   join: `KNOWN_BUILDS` for the catalogue, `HOOK_BUILDS` for the mods that
   change Discord's own code.
3. Add the build number where it says, in `crates/mods/src/catalogue.rs`.
   Hooks also need a try in a running client first;
   [docs/updating.md](docs/updating.md) has the details.
4. Run `cargo test --workspace`.
5. Run Discord through the launcher with `ASHCORD_LOG=debug` and confirm every
   mod applies.
6. Open a PR titled like `feat(mods): support Discord build 2.0.101989` and
   paste the checker output into it.

If you can't fix a failure yourself, open a "new build" issue with the checker
output. That alone saves me time.

## Testing expectations

- `cargo test --workspace` passes, and so do `cargo fmt --all --check` and
  `cargo clippy`.
- New logic in `crates/patch` and in mod settings parsing comes with unit
  tests. Pattern matching, signature steps and config parsing are all easy to
  test without Discord.
- Changes to the launcher or loader keep the integration tests in
  `crates/launcher/tests` and `crates/loader/tests` passing.
- Anything that patches the client is tested in the real client, on the build
  numbers you list in the PR. Say which mods you turned on.
- Signature changes include `ashcord-check` output for every supported build.

## Commit messages

Ashcord uses [Conventional Commits](https://www.conventionalcommits.org/). PR titles
follow the same format, because PRs are squash-merged.

```
<type>(<scope>): <short summary in the imperative>
```

- **Types:** `feat`, `fix`, `docs`, `test`, `refactor`, `perf`, `build`, `ci`,
  `chore`.
- **Scopes:** `launcher`, `loader`, `patch`, `mods`, `check`, `install`, or a
  mod id such as `theme`. Leave it out when nothing fits.
- **Breaking changes:** add `!` after the scope and explain in the body.

Examples from the history:

```
feat(mods): support Discord build 2.0.101989
feat(launcher)!: load Ashcord through a launcher instead of a version.dll proxy
test(loader): build the proxy DLL from the tests instead of searching for it
```

## Pull requests

1. Fork the repo and create a branch from `main`.
2. Keep the PR focused: one mod, one fix, or one build per PR.
3. Fill in the PR template. Link the issue it closes (`Closes #123`).
4. Draft PRs are welcome if you want early feedback.

Before you mark it ready:

- [ ] `cargo test --workspace` passes
- [ ] `cargo fmt --all --check` and `cargo clippy` are clean
- [ ] `ashcord-check` output is included if signatures changed
- [ ] Tested in the real client, with the Discord build number stated
- [ ] README and docs updated for new mods, settings or behaviour
- [ ] PR title is a Conventional Commit

I review it, may ask for changes, and squash-merge it when it's ready.
Please be patient: Ashcord is a spare-time project.

## Issue triage and labels

Every new issue starts with `needs-triage`. I read it, add the right labels
and remove `needs-triage`.

| Label | Meaning |
|-------|---------|
| `bug` | Something doesn't work as it should. |
| `mod-request` | A request for a new mod or a Vencord plugin port. |
| `new-build` | Discord shipped a build that Ashcord doesn't support yet. |
| `needs-triage` | Not looked at yet. |
| `question` | A question rather than a problem. |
| `documentation` | Docs need adding or fixing. |
| `enhancement` | An improvement to something that already exists. |
| `good first issue` | Small and well scoped; a good place to start. |
| `help wanted` | I'd love someone to pick this up. |
| `reverse-engineering` | Needs research into Phoenix's internals. |
| `launcher` / `loader` / `mods` / `theme` / `ci` | The area of the code it touches. |
| `security` | Security hardening. Vulnerabilities go through [SECURITY.md](SECURITY.md). |
| `duplicate` | Already reported; linked to the original and closed. |
| `invalid` | Not a problem with Ashcord, or not enough information. |
| `wontfix` | Out of scope, or on the [won't accept](#what-i-wont-accept) list. |

## License

Ashcord is dual-licensed under [MIT](LICENSE-MIT) or
[Apache 2.0](LICENSE-APACHE), at your option. Unless you say otherwise, any
contribution you submit is licensed the same way, with no extra terms.
