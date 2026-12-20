# Research: putting Ashcord inside Phoenix's own UI

Goal: real integration. An **Ashcord** entry in Discord's settings sidebar,
and Ashcord items in Discord's context menus, instead of (or as well as) the
[overlay](../ui.md).

Status: **mapping, from the binary on disk.** Nothing here has been tried in a
running client yet. Addresses are RVAs in Phoenix **2.0.101989** and move with
every build; the strings next to them are how to find them again.

## Verdict so far

It's possible, but only by hooking Discord's compiled code. There's no data
table or plugin registry that builds the sidebar or the menus, so the safe
techniques Ashcord uses today (data patches and import hooks) can't do it.

| Target | How it's built | Feasibility |
|--------|----------------|-------------|
| Settings sidebar | One big render function pushes 168-byte items onto a `Vec`, one by one | **Feasible.** One hook point, build-specific |
| Settings page content | gpui views written in Rust, per panel | **Hard.** Drawing a native page means calling Discord's gpui internals |
| Context menus | Each menu's builder calls a shared "new item" function, then pushes the item | **Feasible.** A shared function is a choke point |
| The `op`/`action` catalogue | Phoenix's local, token-protected test-control interface | **Not pursued.** See below |

The realistic first milestone is a hybrid: a **real "Ashcord" entry in
Discord's settings sidebar** whose page is drawn by Ashcord's overlay, placed
exactly over the settings content area. Every Ashcord settings section and
mod panel then appears "inside" Discord's settings without drawing a single
native gpui element.

## How I looked

`ashcord-check` has a research mode for this (see `crates/check/src/research.rs`):

```powershell
ashcord-check Discord.exe --find account_panel     # text, plus the code and tables that use it
ashcord-check Discord.exe --refs 0xa00fe22         # lea/mov refs, calls, pointer tables
ashcord-check Discord.exe --disasm 0x175ec0 45     # annotated disassembly
ashcord-check Discord.exe --function 0x13d706      # a whole function
ashcord-check Discord.exe --qwords 0x18a305b0 40   # a table, with pointers resolved
```

## Findings

### Where the settings code lives

Source paths and type names survive in the binary. The settings live in
Discord's crate `discord-desktop-user-settings` (`src\nav\settings\user\host\*.rs`,
`section_nav.rs`) and the view types in `discord_desktop_user_settings_view`.
The UI toolkit is `gpui` (vendored, the Zed editor's toolkit), Discord's
component layer on it is `leyline`, and its design system is `mana-gpui`.

### Panels are an enum

The settings panels are a Rust enum. `fn 0x13d706` turns the enum's
discriminant (a byte at offset `0x3e8` of the settings state) into its id
through a jump table: `account_panel`, `data_and_privacy_panel`, ... ,
`phoenix_panel`, `developer_panel`, `experiments_panel`,
`build_overrides_panel`, `developer_options_panel`, `nitro_panel`,
`billing_panel`. Several of these (developer, experiments, build overrides)
are hidden from normal users.

### The sidebar is built in code

`fn 0x17299a` (about 14 KB of code) builds the sidebar on each render:

- each entry is a 168-byte struct whose first `u32` is its kind (Log Out is
  kind 7), copied onto a `Vec` (`cap/ptr/len` in the caller's frame) with a
  grow call when full;
- before an entry is pushed, its id (`logout_sidebar_item`, 19 bytes) is
  checked against a `HashSet<&str>` by `fn 0xfd72fd8` (hashbrown probing),
  which looks like the settings search filter;
- `Log Out` is pushed at `0x175f0b`..`0x175f87`, near the end.

So an extra entry means an inline hook in that function, after the last push,
appending one more 168-byte item. To do that I still need the layout of an
item (label, id, which panel it selects) and the path a click takes, which
should end at the code that sets the panel byte at `0x3e8`.

### Tables that are data

Two static tables are pure data, though neither builds the sidebar:

- `0x18a305b0`: a route map of `&str` pairs, URL slug to panel or category
  (`account/account-standing` → `account_standing_panel`). Deep links into
  settings.
- `0x189b5bb8` and following: one record per setting (panel id, i18n key,
  label, a number that looks like an icon id), with ids like
  `rn_account_display_name`. This looks like the settings search index shared
  with the mobile app (`rn_`). There's a record for a `phoenix_panel` /
  `phoenix_category` / "Phoenix" page.

Patching the search index might let Ashcord's settings show up in Discord's
settings search, once there's a page to send them to.

### Context menus share an item constructor

Menus are named types (`DMUserContextMenu`,
`ChannelListTextChannelContextMenu`, `MembersTableSortContextMenu`, ...)
hosted by `leyline::context_menu::ContextMenuView`. Their items have string
ids (`close-dm`, `remove-friend`, `mark-channel-unread`, ...).

At `0x125def4` the DM user menu creates its `close-dm` item with
`fn 0xa00fe22(out, cx, "close-dm", 8)` and pushes the result onto the menu's
`Vec`. That constructor is called **67 times from 29 functions**, so many
menus share it (generic copies may exist for others). Hooking it shows every
item of those menus as it's made, with its id, which is enough to recognise
a menu ("this is the message menu: it has `COPY_MESSAGE_LINK`") and add ours
after a known item. What's still missing is how an item carries its click
action, probably a boxed closure (`Box<dyn Fn>`).

### The `op`/`action` catalogue

The "JSON-described catalogue of UI actions" from the README turned out to be
a test-control protocol: `pointer`, `inspect`, `highlight`,
`screencast_frame`, `watch`, windows `main` / `overlay` / `call_popout`, test
hooks such as `failNextExternalOpen`. It drives the existing UI from outside
and can't add anything to it. It sits behind Phoenix's token-protected local
interface, so I'm leaving it alone.

## Plan

1. **Sidebar item layout.** Disassemble each push in `fn 0x17299a` and diff
   the 168-byte items: find the label, the id and the panel each one selects.
2. **Click path.** Follow a sidebar click to the write of the panel byte at
   `0x3e8`.
3. **Prototype, in a running client:** an inline hook after the last push
   that appends a copy of an existing entry with the label "Ashcord" and a
   sentinel panel value. Log clicks. Signatures anchored on
   `logout_sidebar_item` (`RefTo` + `FunctionStart`) so they can be re-found
   on each build.
4. **The page.** When the sentinel panel is selected, show Ashcord's settings
   as an overlay panel placed over the content area (the overlay already
   follows Discord's window), and hide it when another panel is chosen.
5. **Context menus.** Map an item's action field from `fn 0xa00fe22`'s
   output, then add an "Ashcord" item to the message and user menus that runs
   a palette command.

## Risks

- **Build-specific.** Unlike import hooks, these hooks target Discord's own
  code and must be re-found on every Discord update. String anchors make that
  mostly automatic with `ashcord-check`, but not always.
- **Crashes.** A wrong struct layout on Discord's UI thread crashes Discord.
  Every hook needs a verify step, and the unknown-build safety net must keep
  them off on unchecked builds.
- **Detection.** Discord's crash reporter compares code. Code hooks are more
  visible than data patches.
