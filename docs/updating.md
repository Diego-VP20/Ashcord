# Updating Ashcord for a new Discord build

Discord ships often, and every build moves the code Ashcord relies on. Ashcord
handles that in two tiers:

- **`KNOWN_BUILDS`**: builds the whole catalogue was checked against. On any
  other build Ashcord runs Discord unmodded, unless the user sets
  `unknown_build = "try"`; then only the mods that find everything by content
  (`Support::AnyBuild`) run.
- **`HOOK_BUILDS`**: builds the code-hook mods were checked against
  (`settings-entry`, `message-menu`, and every other mod with
  `Support::Builds(HOOK_BUILDS)`). They change Discord's own code, so they never
  run on a build outside this list, whatever the user's settings say.

Both lists are in `crates/mods/src/catalogue.rs`.

## The build watch

I don't have to wait for Discord to update my own copy. Every hour the
[Discord build watch](../.github/workflows/discord-watch.yml) asks Discord's
public Phoenix manifest for the newest Stable, PTB and Canary build for
Windows x64 and runs `ashcord-check` on each build it hasn't checked yet.
When checks break, it opens an issue labelled `new-build`, "Discord
<version>: N/M checks (<channels>)", with what broke. A later result edits
the issue, and it closes once everything resolves. Run it again after a fix
from the Actions tab, or with `gh workflow run discord-watch.yml -f recheck=true`.

The checker can fetch a build itself, the same way:

```powershell
cargo run --release -p ashcord-check -- --latest canary
```

It downloads the channel's newest `full.distro` (a Brotli-compressed tar),
refuses it unless its SHA-256 matches the manifest, unpacks the client exe
into `phoenix-builds/<version>/` (change with `--builds <dir>`), and checks
it. Only Discord's own download hosts are accepted.

## The routine

1. Let Discord update, then quit it.
2. Run the checker. Without an exe it picks the newest Phoenix installed:

   ```powershell
   cargo run --release -p ashcord-check
   ```

   It ends by saying what to change: which list the build can join, or what
   broke and where.
3. **Something outside the hooks broke:** fix the signature (see "Re-finding a
   target" below), run the checker again, then add the build to
   `KNOWN_BUILDS`.
4. **A hook broke:** the build can still join `KNOWN_BUILDS`; the hook stays
   off on it. Fix the hook's analysis when you can.
5. **Every hook's checks pass:** that's necessary but not enough, because the
   analysis can't see everything (what an ID in a struct means, what a flag
   draws). Try them in a running client (below), then add the build to
   `HOOK_BUILDS`.
6. Run `cargo test --workspace`. The tests that read the installed build
   (`analyses_the_installed_build`) name the build's folder; update them.
7. Commit as `feat(mods): support Discord build 2.0.<n>` with the checker's
   output in the description.

## Trying the hooks in a running client

Point Ashcord at a test config with the hooks on, so your own settings stay as
they are:

```toml
# target\ashcord-test\config\settings.toml
[settings_entry]
enabled = true

[message_menu]
enabled = true

[user_menu]
enabled = true

[channel_menu]
enabled = true
```

```powershell
$env:ASHCORD_CONFIG_DIR = "$PWD\target\ashcord-test\config"
$env:ASHCORD_LOG_DIR = "$PWD\target\ashcord-test\logs"
$env:ASHCORD_LOG = "debug"
.\target\release\ashcord.exe
```

Hooks only run on builds in `HOOK_BUILDS`, so add the build there in your
working copy first. Then check:

| Hook | What to check |
|------|---------------|
| `settings-entry` | An "Ashcord" row above Log Out in User Settings. Clicking it opens Ashcord Settings. |
| `message-menu` | Right-clicking a message shows "Ashcord" at the end, after a separator. Clicking it opens the command palette (or Ashcord Settings). |
| `message-menu` IDs | Start with `ASHCORD_PROBE=menu` and right-click a message you sent recently. The log lists the IDs in the menu's props with the time each encodes. The message ID is the one with your message's time; the channel ID is older. They must sit at `PROPS_MESSAGE_ID` and `PROPS_CHANNEL_ID` in `message_menu.rs`. |
| `user-menu`, `channel-menu` | With `ASHCORD_PROBE=menu`, right-clicking a user or a channel shows an "Ashcord probe" item at the end, after a separator. Clicking it shows the user's or channel's ID in a toast; check it against Discord's Copy ID (Developer Mode). Try a DM and a server member: the user menu has two paths. |
| `server-menu` | With `ASHCORD_PROBE=menu`, right-clicking a server in the server list shows "Ashcord probe" at the end, after a separator. Clicking it shows the server's ID; check it against Copy Server ID. Try a hub too if you're in one: the builder has two paths. |
| `dont-round-timestamps` | A message with `<t:…:R>` for a time 1 year and 7 months ago reads "1 year ago" with the plugin on and "2 years ago" with it off. |
| `always-expand-roles` | Click someone with more roles than fit in their popout: every role shows, with no "View N more" or "Collapse Roles". |
| `loading-quotes` | Start Discord while offline, or with a slow connection, so the "Connecting" screen stays up: it shows one of your lines, and the same one until it connects. |

The log (`ashcord.log`) has a line per hook, either what it did or why it
didn't.

## Re-finding a target

Each signature and analysis starts from an anchor that's unlikely to change: a
string Discord's code loads (`us-logout`, `Search with Google`), or a short
instruction sequence around one. When one breaks:

1. Find the anchor again: `ashcord-check --find "Search with Google"` lists
   the code that uses the string.
2. Read the code around it: `--function <rva>` or `--disasm <rva> [n]`.
3. Write a new pattern and check that it's unique: `--pattern "48 8D ..."`.
4. Run the checker again. The mod's `verify` step re-runs the full analysis
   and says what it found.

`docs/research/phoenix-ui.md` explains what each hook relies on and why.
