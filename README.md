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
- 💬 **Messages your way.** Keep deleted and edited messages, hide blocked users completely, replies that don't ping, text shortcuts.
- 🔔 **Know what happened.** Hear about removed friends, new sign-ins, ghost pings, reactions, your keywords and who joins your call.
- 🕵️ **Keep more to yourself.** No crash reports, no analytics, no "is typing…", no tracking junk in the links you open or send.
- 🧩 **Settings in Discord's own settings.** An **Ashcord** page under Discord's User Settings, drawn with Discord's own switches, plus a settings window for everything else.
- ⌨️ **A command palette in Discord.** Press <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd> for every mod's commands, and right-click menus with mods' items.
- 🔒 **Your traffic stays yours.** No proxy, no certificates, nothing decrypted. Mods see what Discord itself sees, inside Discord's own process.
- 🛡️ **Safe by design.** Every mod checks that what it's about to change looks exactly as expected first. If something doesn't match, Ashcord logs it and leaves Discord alone.
- 🦀 **Native.** Written in Rust, like Phoenix itself. No runtime to install, and nothing of Ashcord runs while Discord is closed.

## 🧩 Mods

Every mod is **off by default**. Switch them on in [Ashcord's settings](#%EF%B8%8F-settings).

| Mod | What it does | |
|-----|--------------|---|
| **Appearance** | | |
| 🎨 **Themes** | Recolour any of Discord's ~750 colour tokens with a small TOML file. [Theme guide →](docs/themes.md) | ✅ |
| 🖌️ **ClientTheme** | Tint all of Discord's backgrounds with one colour of your choice. | 🧪 |
| **Messages** | | |
| 🗑️ **MessageLogger** | Deleted messages stay where they were, marked as deleted; edited ones keep what they said before. Also messages loaded from history. In memory only. | 🧪 |
| 🚫 **NoBlockedMessages** | Messages from people you blocked (or ignored) don't show up at all, not even as "N blocked messages". | 🧪 |
| ⌨️ **NoBlockedTyping** | People you blocked (or ignored) never show as typing. | 🧪 |
| 🙈 **BlockKeywords** | New messages that say one of your words don't show up. | 🧪 |
| 🥫 **iLoveSpam** | Messages and friend requests Discord marks as likely spam show like any other. | 🧪 |
| 🔇 **NoReplyMention** | Replies don't ping the person you reply to. | 🧪 |
| 🔁 **TextReplace** | Your own "from => to" rules for the messages you send. | 🧪 |
| 📐 **Unindent** | Pasted code blocks lose the indentation all their lines share. | 🧪 |
| 🕒 **SendTimestamps** | Write `<t:18:30>` and everyone sees that time in their own time zone. | 🧪 |
| 🖼️ **FixEmbeds** | Links you send to X, TikTok, Reddit or Bluesky go through services that embed them in full. | 🧪 |
| 🤐 **AlwaysSilent** | Every message you send is silent, as if it started with @silent. | 🧪 |
| 🫣 **SpoilerMode** | Everything you send goes behind a spoiler. | 🧪 |
| 🏷️ **MessageTags** | Type `;name` to send a saved text. | 🧪 |
| 🎵 **SpotifyShareCommands** | Send `;track`, `;album` or `;artist` to share what you're playing. | 🧪 |
| **Notifications** | | |
| 💔 **RelationshipNotifier** | Tells you when a friend, a friend request, a server or a group DM goes away. | 🧪 |
| 🔐 **NewLoginAlert** | Tells you when your account signs in somewhere new. | 🧪 |
| 👻 **GhostPing** | Tells you when someone mentions you and deletes the message. | 🧪 |
| 😀 **ReactionNotify** | Tells you when someone reacts to your messages. | 🧪 |
| 🔑 **KeywordNotify** | Tells you when a message says one of your words. | 🧪 |
| 🎧 **VoiceNotify** | Tells you who joins and leaves your voice channel or call. | 🧪 |
| ⏱️ **CallTimer** | Tells you how long you were in a voice channel or call when you leave. | 🧪 |
| 🐢 **MessageLatency** | Tells you when a message you sent took long to arrive. | 🧪 |
| 🔔 **OnePingPerDM** | A DM pings you once until you read it. | 🧪 |
| 🟢 **OnlineNotify** | Tells you when a friend comes online. | 🧪 |
| 📵 **IgnoreCalls** | Incoming calls don't ring, from everyone or from people you pick. | 🧪 |
| **Privacy** | | |
| 🕵️ **NoTrack** | Stops crash reports (Sentry) and analytics from leaving your PC. | 🧪 |
| 🤫 **SilentTyping** | Nobody sees "… is typing" when you type. | 🧪 |
| 🧹 **ClearURLs** | Strips `utm_*`, `fbclid`, `si` and dozens of other trackers from links you open (and, if you like, send), with extra rules for YouTube, Spotify, X, Amazon, TikTok, Reddit and more. | 🧪 |
| 🎲 **AnonymiseFileNames** | Files you upload get random names, keeping their extension. | 🧪 |
| **Links** | | |
| 🔎 **ReplaceGoogleSearch** | "Search with Google" uses DuckDuckGo, Brave, Bing, Startpage, Ecosia, Kagi or any URL you like. | 🧪 |
| 📲 **OpenInApp** | Opens Spotify, Steam, Epic Games, Tidal and Deezer links in their desktop apps. | 🧪 |
| 🕺 **AntiRickroll** | Opening a known Rickroll link asks first. | 🧪 |
| **Presence** | | |
| 💤 **CustomIdle** | Choose when Discord sets you to Idle, or stop it from doing so at all. | 🧪 |
| 🎮 **CustomRPC** | Show any Rich Presence you like ("Playing …", buttons, images, elapsed time). | 🧪 |
| 🎧 **MusicRichPresence** | What you scrobble on Last.fm shows as "Listening to" on your profile. | 🧪 |
| **Extras** | | |
| 🔗 **CopyUserURLs** | "Copy User URL" and "Copy Mention" in a user's right-click menu. | ✅ |
| 🖼️ **ViewIcons** | "Open Avatar" in a user's menu shows it full size. | 🧪 |
| 🧾 **ViewRaw** | "Copy Raw Message" in a message's menu. | 🧪 |
| 🔍 **ReverseImageSearch** | "Search Image" in a message's menu: Google Lens, Bing, Yandex or TinEye. | 🧪 |
| 🌍 **Translate** | "Translate" in a message's menu, with Google Translate. | 🧪 |
| 📄 **CopyFileContents** | "Copy File Contents" in a message's menu, for text files. | 🧪 |
| 😀 **CopyEmojiMarkdown** | "Copy Emoji Markdown" in a message's menu. | 🧪 |
| ⭐ **ReviewDB** | "View Reviews" in a user's menu shows their ReviewDB reviews (read only). | 🧪 |
| 🤝 **FriendsSince** | "Friends Since" in a friend's menu. | 🧪 |
| 🏰 **ServerInfo** | "Server Info" in a server's menu: when it was made, when you joined, members, boosts, who's in voice. | 🧪 |
| 👥 **MutualGroupDMs** | "Mutual Group DMs" in a user's menu. | 🧪 |
| 🔊 **UserVoiceShow** | "Find in Voice" in a user's menu says which voice channel they're in. | 🧪 |
| 📱 **PlatformIndicators** | "Online On" in a user's menu: desktop, mobile or web, and the status on each. | 🧪 |
| 🕒 **Timezones** | "Local Time" in a user's menu, from your own list or (opt-in) TimezoneDB. | 🧪 |
| 📞 **DisableCallIdle** | Discord no longer hangs up a call you've been alone in. | 🧪 |
| ⏱️ **DontRoundMyTimestamps** | Relative timestamps round down: 1.6 years ago reads "1 year ago". | 🧪 |
| 🏷️ **AlwaysExpandRoles** | Profile popouts list every role, with no "View N more". | 🧪 |
| 🧰 **ShowAllMessageButtons** | The message hover bar always shows the buttons you'd see holding Shift. | 🧪 |
| ⌨️ **CtrlEnterSend** | Enter starts a new line; Ctrl+Enter sends. | 🧪 |
| 🖼️ **NoMosaic** | A message's images go one under another instead of a cropped grid. | 🧪 |
| 🎞️ **AlwaysAnimate** | Animated avatars, banners, server icons and emojis always play, not only on hover. | 🧪 |
| 🔍 **FixImagesQuality** | Images load at their original size instead of a resized copy. | 🧪 |
| 📁 **PlainFolderIcon** | Closed server folders show the folder icon, not tiny server icons. | 🧪 |
| 🔕 **NoPendingCount** | No counts on Friends and Message Requests in the DM list. | 🧪 |
| 🎨 **NoProfileThemes** | Profiles show Discord's own colours, not their owner's theme. | 🧪 |
| ⏸️ **NoTypingAnimation** | The "is typing" dots stand still. | 🧪 |
| 😀 **MoreQuickReactions** | More quick reactions in the message hover bar. | 🧪 |
| 💥 **SuperReactionTweaks** | Choose how many super reactions play at once. | 🧪 |
| 🎵 **FixSpotifyEmbeds** | Spotify embeds play quieter (a setting). | 🧪 |
| 🔢 **CharacterCounter** | The message box always shows how many characters are left. | 🧪 |
| 😶 **NoServerEmojis** | Emoji autocomplete suggests only standard emojis. | 🧪 |
| 🔗 **NoMaskedUrlPaste** | Pasting a link over selected text doesn't make a masked link. | 🧪 |
| 📁 **BetterFolders** | Opening a server folder closes the others. | 🧪 |
| 🔴 **BetterRoleDot** | Role dots and coloured names at the same time. | 🧪 |
| ⚙️ **BetterSettings** | Settings opens without zooming in. | 🧪 |
| 📵 **NoAccidentalCalls** | No call buttons in DM headers. | 🧪 |
| 🎁 **HideComposerButtons** | Hide the gift, GIF, sticker or apps button from the message box. | 🧪 |
| 🔔 **MutedServersActivityBadge** | Muted servers still show their activity badge. | 🧪 |
| 🔍 **UnlockedAvatarZoom** | Zoom further when cropping your avatar or banner. | 🧪 |
| ⏩ **NoOnboardingDelay** | Server onboarding doesn't wait on its welcome screen. | 🧪 |
| 🟢 **ColorSighted** | Statuses are plain coloured dots, without shapes. | 🧪 |
| ⭐ **BetterGifPicker** | The GIF picker opens on your favourites. | 🧪 |
| 🖼️ **GifPaste** | Clicking a GIF puts its link in the message box. | 🧪 |
| 🏷️ **StickerPaste** | Picking a sticker adds it to your message instead of sending it. | 🧪 |
| 🗂️ **OverrideForumDefaults** | Forums open with the layout and sort you choose. | 🧪 |
| ⌨️ **TypingTweaks** | "A, B and 3 others are typing" instead of "Several people". | 🧪 |
| 🌈 **IrcColors** | Names get a colour made from the user's ID. | 🧪 |
| 🔎 **ImageZoom** | Zoom images with the scroll wheel, and further than 2.5x. | 🧪 |
| 📎 **BetterUploadButton** | Clicking "+" opens the file picker; Shift-click opens the menu. | 🧪 |
| ⏫ **JumpToTop** | "Jump To Top" in the message menu scrolls the channel to its first message. | 🧪 |
| 🙈 **HideMedia** | "Hide or Show Media" in the message menu hides a message's images and videos. | 🧪 |
| 🎵 **SpotifyKeepPlaying** | Talking in voice no longer pauses your Spotify. | 🧪 |
| 🧹 **HideNitroClutter** | Hide the Nitro Home, Shop and Quests rows in the DM list. | ✅ |
| 👁️ **ShowHiddenThings** | Timeout icons for everyone, not only moderators. | 🧪 |
| 📥 **DirectFileDownload** | Saves go straight to Downloads, without the Save dialog. Hold Shift to choose. | 🧪 |
| 🧱 **FixCodeblockGap** | No extra space above code blocks in messages. | 🧪 |
| 🫣 **RevealAllSpoilers** | "Reveal All Spoilers" in the message menu uncovers a message's spoilered media. | 🧪 |
| 🏷️ **ImageFilename** | An image's file name shows behind Discord's ALT button. | 🧪 |
| 🐈 **Oneko** | A cat chases your mouse around Discord's window (needs the overlay). | 🧪 |
| 🔞 **BlurNSFW** | Media in NSFW channels and their threads is covered like a spoiler until clicked. | 🧪 |
| 💬 **LoadingQuotes** | Your own lines on the "Connecting" screen instead of Discord's tips. | 🧪 |
| 🖼️ **USRBG** | "Open USRBG Banner" in a user's menu, from the community banner list. | 🧪 |
| 🎖️ **GlobalBadges** | "View Badges" in a user's menu: their badges from Vencord, BetterDiscord, Aliucord and other mods. | 🧪 |
| 🎬 **Dearrow** | "DeArrow Titles" in a message's menu: community titles for its YouTube links. | 🧪 |
| 🎙️ **VoiceDownload** | "Download Voice Message" in a voice message's menu. | 🧪 |
| 🔕 **NoSystemBadge** | Hides the unread badge on the taskbar button and tray icon. | 🧪 |
| ⌨️ **NoF1** | F1 no longer opens Discord's help centre. | 🧪 |
| 📞 **SecretRingToneEnabler** | Calls always ring with Discord's secret ringtone. | 🧪 |
| 🔗 **AlwaysTrust** | Masked links open without the "Leaving Discord" warning. Off by default. | 🧪 |
| 🔊 **VolumeBooster** | The volume slider in a user's menu goes up to 400%. | 🧪 |
| ⏸️ **Update pause** | Holds Discord on a build Ashcord supports until Ashcord catches up (at most 7 days). | ✅ |

✅ tested in the real client · 🧪 new, checked against build 2.0.101989 with [`ashcord-check`](#-checking-a-new-discord-build) and **looking for testers**

Plus Ashcord's own features:

- 🔁 **Keep on restart.** When Discord restarts itself after an update, Ashcord comes back with it.
- ⚙️ **Settings page in Discord.** User Settings → **Ashcord**, right above Log Out.
- 🧰 **Tray menu.** Right-click Discord's tray icon → **Ashcord Settings**.
- 🖱️ **Menu items.** Mods add items to the menus you get when you right-click a message, a user or a channel.
- ⌨️ **Overlay.** Toasts, panels and a command palette (<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd>) over Discord's window.
- 🛟 **Unknown-build safety net.** A new Discord build runs unmodded, with a one-time notice, until it has been checked.
- 🔭 **Build watch.** Every hour, CI checks Discord's newest Stable, PTB and Canary builds and opens an issue when a mod needs work.

Many of these are native takes on [Vencord plugins](https://vencord.dev/plugins/) of the same name. The [feature matrix](docs/feature-matrix.md) shows where every Vencord plugin stands in Ashcord: built, planned, or left out on purpose. Ashcord isn't affiliated with Vencord; it's just inspired by it. Want another one? [Request a mod](https://github.com/Diego-VP20/Ashcord/issues/new?template=mod_request.yml).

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

Open Discord's **User Settings → Ashcord**: every mod and its switches, drawn by Discord itself. Switches save at once and take effect the next time Discord starts.

For text, numbers, themes and colours, right-click Discord's tray icon → **Ashcord Settings**, or use the **Ashcord Settings** Start Menu shortcut. Change what you like, then hit **Save & restart Discord**.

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
| `ASHCORD_TRACE` | developer probe: hook the functions at these RVAs (`0x1234,0x5678`) and log which code called them; `0x1234:0x78` also logs the vtable that the first argument's field at `+0x78` points to, never any data |
| `ASHCORD_TRACE_OUT` | developer probe: `0x1234:12` hooks one function that returns a large value through its first argument and logs the shape of each result (small numbers, RVAs, `ptr`), never any data |
| `ASHCORD_MENU_RUN` | developer probe: 30 seconds after start, run these user- or server-menu items (`friends-since,server-info`) on someone in voice or a friend, and on a server, without opening the menu |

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
3. **Mod.** Mods work in one of four ways, from safest to most powerful:
   - **Data patches** rewrite strings and embedded files in memory, keeping each one the same length (themes, NoTrack, SilentTyping).
   - **Import hooks** reroute the Windows functions Discord calls, such as opening a link or reading idle time. They find their targets by name, so they keep working across Discord updates.
   - **Discord's own Rich Presence pipe**, the same documented protocol games use (CustomRPC).
   - **Hooks on Discord's own functions**, found by signatures that must match exactly. One sees every Gateway event Discord receives, already decrypted and decompressed by Discord itself, and can keep, change or drop it (MessageLogger, the notifiers). One sees each message you send just before Discord sends it (NoReplyMention, TextReplace). Others add Ashcord's page to Discord's settings and mods' items to its menus. They run only on builds they were checked against. Plugins build on these hooks through a small API and never touch Discord's code themselves, so a Discord update only ever means fixing a hook. [Write your own →](docs/plugins.md)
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
- 🧩 **Write a plugin.** Most "when X happens, do Y" ideas fit in one short file that keeps working across Discord updates. The [plugin guide](docs/plugins.md) walks through a whole one.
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
