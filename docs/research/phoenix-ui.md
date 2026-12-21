# Research: putting Ashcord inside Phoenix's own UI

Goal: real integration. An **Ashcord** entry in Discord's settings sidebar,
and Ashcord items in Discord's context menus, instead of (or as well as) the
[overlay](../ui.md).

Status: **the sidebar entry works** in 2.0.101989 (the `settings-entry` mod,
`crates/mods/src/settings_entry.rs`): an "Ashcord" row above Log Out that
opens Ashcord's settings page, drawn by Discord with Discord's own
switches. The message, user, channel and server menus take items from mods
(`message-menu`, `user-menu`, `channel-menu`, `server-menu`); the first three
work live. Addresses are RVAs in Phoenix **2.0.101989** and move with
every build; the strings next to them are how to find them again.

## Verdict so far

It's possible, but only by hooking Discord's compiled code. The sidebar's
layout is data, but its entries are a closed Rust enum, so a data patch alone
can't add an entry that isn't one of Discord's own pages.

| Target | How it's built | Feasibility |
|--------|----------------|-------------|
| Settings sidebar | A static table of 6 sections, each a list of one-byte panel values; one render function turns them into 168-byte rows | **Feasible.** One redirected call adds a row with Ashcord's own click handler |
| Settings page content | gpui views written in Rust, per panel | **Built.** Ashcord's page borrows the Developer panel and is made of Discord's own switch rows |
| Context menus | Each menu builds a list of items (or groups), then hands it to one call | **Built** for the message, user, channel and server menus: redirect that call, add the mod items |
| The `op`/`action` catalogue | Phoenix's local, token-protected test-control interface | **Not pursued.** See below |

The first milestone was a hybrid: the sidebar entry with a page drawn by
Ashcord's overlay over the content area. It looked foreign, so the page is
now drawn by Discord itself (see "Ashcord's page, drawn natively").

## How I looked

`ashcord-check` has a research mode for this (see `crates/check/src/research.rs`):

```powershell
ashcord-check Discord.exe --find account_panel     # text, plus the code and tables that use it
ashcord-check Discord.exe --refs 0xa00fe22         # lea/mov refs, calls, pointer tables
ashcord-check Discord.exe --disasm 0x175ec0 45     # annotated disassembly
ashcord-check Discord.exe --function 0x13d706      # a whole function
ashcord-check Discord.exe --qwords 0x14123728 48   # a table, with pointers resolved
ashcord-check Discord.exe --refs-in 0x18a8d000 8192 # code that loads anywhere in a table
```

## Findings

### Where the settings code lives

Source paths and type names survive in the binary. The settings live in
Discord's crate `discord-desktop-user-settings` (`src\nav\settings\user\host\*.rs`,
`section_nav.rs`) and the view types in `discord_desktop_user_settings_view`.
The UI toolkit is `gpui` (vendored, the Zed editor's toolkit), Discord's
component layer on it is `leyline`, and its design system is `mana-gpui`.
The state behind the settings window is the gpui entity
`discord_desktop_user_settings::nav::settings::user::host::state::HostState`.

### Panels are a one-byte enum

Every settings page is a value of one enum, stored as a byte. The open page
is the byte at `HostState+0x3e8`. Functions that `match` on it:

| Function | Returns |
|----------|---------|
| `fn 0x13d706` | the panel's id (`account_panel`, ...) |
| `fn 0xa0a0d46` | the panel's label and i18n key ("Data & Privacy", `DATA_AND_PRIVACY`) |
| table `0x1412bbe0` | the panel's icon, a `u16` per panel |

| Value | Panel | Value | Panel | Value | Panel |
|------:|-------|------:|-------|------:|-------|
| 0 | Profiles | 11 | Appearance | 22 | Experiments |
| 1 | Account | 12 | Accessibility | 23 | Build Overrides |
| 2 | Data & Privacy | 13 | Party Mode | 24 | Developer Options |
| 3 | Messaging Permissions | 14 | System | 25 | Phoenix Dev |
| 4 | Logged-in Devices | 15 | Language & Time | 26 | Nitro |
| 5 | Multi-Factor Authentication | 16 | Phoenix | 27 | Server Boost |
| 6 | Account Standing | 17 | Developer | 28 | Subscriptions |
| 7 | Family Center | 18 | Activity Privacy | 29 | Gift Inventory |
| 8 | Notifications | 19 | Connected Apps | 30 | Billing |
| 9 | Clips | 20 | Registered Games | | |
| 10 | Voice & Video | 21 | Game Overlay | | |

There's no free value: anything past 30 runs off the end of every one of
those jump tables. So Ashcord can't add a panel. It has to add a row that
isn't a panel.

### The sidebar comes from a static table

`fn 0x17299a` (16 KB) builds the sidebar on each render. It walks a static
table at `0x14123728`: 6 sections of 64 bytes each.

| Offset | Field |
|-------:|-------|
| `+0x00` | flag (1 on the first and last section) |
| `+0x08` | i18n key, `&str` (`USER_SETTINGS_USER_SECTION`) |
| `+0x18` | fallback label, `&str` ("General") |
| `+0x28` | hash of the key |
| `+0x30` | panels, `&[u8]` |

| Section | Panels |
|---------|--------|
| General | 1, 2, 3, 8 |
| Billing | 26, 27, 28, 29, 30 |
| Experience | 10, 11, 12, 13, 14, 15, 16 |
| Games & Apps | 20, 18, 9, 21, 19 |
| Staff Only | 22, 23, 24 |
| Other | 17, 25 |

For each section, `fn 0x2949c0` filters the panel list (search, staff-only
pages), and an empty section is skipped. Otherwise it pushes a separator
(row kind 7), a header (`fn 0x2931d6`, given the section entry), then one row
per panel. Last comes the "Other" header and **Log Out**, built by name. The
rows go into a `Vec` in the function's frame at `rbp+0x1d20` (`cap`, `ptr`,
`len`), growing through `fn 0x25f600`.

Reordering or hiding Discord's own pages is a pure data patch on this table.
Panels missing from it (Profiles, Logged-in Devices, ...) are sub-pages that
other pages link to.

### A sidebar row

Rows are a 168-byte enum. Kind 0 is a clickable entry, built by
`fn 0x209331` for panels and `fn 0x2095c9` for Log Out:

| Offset | Field |
|-------:|-------|
| `+0x00` | kind, `u32` (0 entry, 4 and 5 layout rows, 7 separator) |
| `+0x08` | element id, 24 bytes (from `us-logout` and the like, through `fn 0xdce5663`) |
| `+0x20` | label, 24 bytes (from the i18n lookup `fn 0xb37fcb0`) |
| `+0x38` | an empty option (`0xff` tag) |
| `+0x50` | click handler: `Box<dyn Fn>` data pointer |
| `+0x58` | click handler: vtable |
| `+0x60`, `+0x70`, `+0x90` | zeroed |
| `+0xa0` | icon, `u16` (Log Out is `0xa2`) |
| `+0xa2`, `+0xa3` | two flags, one of them "selected" |
| `+0xa4` | `2` |

The i18n lookup takes a key, its hash and a fallback string. A key that no
locale has gives back the fallback, which is how a row can get a label like
"Ashcord" in Discord's own string representation.

### What a click does

- A panel row's handler is a 96-byte closure (vtable `0x14133d68`, call
  `fn 0x242e50`) holding weak handles to `HostState` and the panel byte at
  `+0x58`.
- On click it upgrades the handle and runs three `HostState` updates. The
  last (`fn 0x232aa0`) calls `fn 0x13cf02`, which calls the setter
  `fn 0x13cf41`.
- The setter writes the panel to `HostState+0x3e8`, clears `+0x3f0`, and
  reports the change.
- Log Out's handler (vtable `0x14133d98`, 32 bytes) does the same kind of
  thing on the `Workspace` entity.
- Handlers are plain Rust trait objects, so a row can carry a handler that
  calls into Ashcord: it needs a vtable with the same shape (drop, size,
  align, three call entries).

### The settings search index is something else

`0x189b5bb8` and following holds one record per setting (panel id, i18n key,
label, an icon-like number, ids like `rn_account_display_name`). The code
that reads it sits around `0xeb0xxxx`, far from the desktop settings code at
`0x10b000`–`0x17xxxx`, and the `rn_` ids point at the code shared with the
mobile app. The sidebar doesn't use it.

`0x18a305b0` is a route map from URL slugs to panels
(`account/account-standing` → `account_standing_panel`), for deep links.

### Context menus: the message menu

Menus are named types (`DMUserContextMenu`, `MessageContextMenu`,
`ChannelListTextChannelContextMenu`, ...) hosted by
`leyline::context_menu::ContextMenuView`. Their items have string ids
(`close-dm`, `search-google`, `mark-channel-unread`, ...).

An earlier note here said `fn 0xa00fe22` was a shared menu item constructor.
It isn't: it's gpui's generic `.id(name)` on a 0x220-byte element, which every
kind of element uses. Menus build their items with their own helpers.

The message menu is built by `fn 0x60f0a8a` (called from `0x600bb8a` and
`0x60f04a5`). It collects the message's actions (16-byte values, each drawn
by `fn 0x6241d72`), then adds inline items such as **Search with Google**:

1. allocate a 0x220-byte box (`fn 0x69901c0`);
2. translate `SEARCH_WITH_GOOGLE` (`fn 0xb37fcb0`, fallback "Search with
   Google");
3. build the item with `fn 0x5f03a68`, a thin wrapper that ends in the
   generic action item constructor `fn 0x633fee3(out, &label, 0, _, &closure)`.
   That one boxes an 0x58-byte click closure and writes tag 2 at `+0`, the
   box at `+0x10` and its vtable (`0x14953890`: size 0x58, align 8) at
   `+0x18`;
4. `.id("search-google")` with `fn 0x8b5f315`, then an icon (`fn 0x8d054f2`);
5. copy it into the box and push `{cap 1, ptr box, len 1}` (one group of one
   item) onto the list of groups at `rbp+0x10A8`, grown by `fn 0x8b5160`.

The list of groups is a `Vec<Vec<item>>`; the menu draws a separator between
groups. When all groups are in, `0x60f3885` hands the list to
`fn 0x8c1a3e3`, which makes the menu.

**Built (the `message-menu` mod):** that call is redirected. Ashcord's function
builds the items mods registered (`ashcord_ui::menu`) the same way, with no
icon, swaps each one's vtable for Ashcord's own (same size and alignment, so
Discord frees the closure), adds them as a last group of their own, then calls
`fn 0x8c1a3e3`. Everything is found
from the "Search with Google" allocation (`mov ecx,220h; mov edx,8; call;
... lea rax,["Search with Google"]`), which is unique.

**What the click gets.** The menu function's second argument is its props
(saved at `rbp+0x10F0`). At `+0x90` is the channel ID and at `+0x98` the
message ID, copied as plain words; `+0x80` is the boxed message. I settled which
is which in a running client with `ASHCORD_PROBE=menu`, which logs every word
that looks like a Discord ID with the time it encodes. The props are only in
the menu function's frame, so the redirect goes through a thunk that records
`rbp` first.

### Context menus: the user menu

Every user menu is built by `fn 0x1264bc0(out, user_id, guild tag, guild id,
&args, window, cx)`. It takes one of two paths:

- **DM:** `fn 0x125d5f9`, the `DMUserContextMenu` builder, returns a finished
  `Vec<item>`.
- **Everything else** (guild member, group DM, voice, thread): `fn 0x917cd76`
  (it loads "guild channel user menu") returns a list of action specs, and
  `fn 0x1264771` (it loads "dm_context_menu") expands them into items.

Either way, the flat `Vec<item>` (no groups) goes to `fn 0x12609d9(out,
&list)`, which makes the menu, from one of two calls: `0x1264cfd` (DM) and
`0x1264dac` (the rest). Both are redirected. The user ID is the builder's
second argument; its only write to `r14` is `mov r14,rdx`, so a thunk passes
`r14` along. Items are grown by `fn 0x8a33990`, the same grow every flat item
list uses. The `user-menu` mod (works live, in DMs and servers) adds a separator (an item whose tag at `+0` is
4) and the mod items at the end.

The items are the same 0x220-byte elements as the message menu's, built by
copies of the same constructor, so Ashcord builds them with the message menu's
functions.

### Context menus: the channel menu

The channel list's menu, for every channel type (categories, threads, text,
voice), is built by `fn 0x3c82a2d(out, channel_id, ...)` in
`discord-desktop-channel-list`. Its items go into a flat `Vec<item>` at
`rbp+0x17D8` (grown by `fn 0x8a33990`), which is copied with `movups` into the
argument of the one call that makes the menu: `0x3c84c74`, to `fn 0x8d4d049`
(a jump to the shared finisher `fn 0x8c19d42`). The channel ID is in `rdi`
throughout (`mov rdi,rdx` is its only write). The anchor is "Collapse All
Categories", loaded once in the whole binary.

The `channel-menu` mod redirects that call the same way as the user menu's,
and works live.

### Context menus: the server menu

The server list's menu uses a newer kind of item: 0x4B0 bytes, made by
`fn 0xda88359(out, id, id_len, label)`, with a text ID and no click handler.
The builder, `fn 0x122eef57(out, context, guild_id, ...)`, pushes them onto a
`Vec` (grown by `fn 0x6fc4450`) and ends, on both its paths (a server and a
hub), by calling `fn 0x122ed89e(list, context, guild_id)`, which adds the
developer items ("Copy Server Info"). A separator is an item whose first
qword is 4.

One handler serves every item: `fn 0x122f11e4(out, closure, arg, id,
id_len)` switches on the ID's length, then its bytes (`"mute-gui"` as an
immediate). An ID it doesn't know writes an empty result and does nothing.

The `server-menu` mod redirects both calls to `fn 0x122ed89e` and appends its
items (IDs `ashcord:<mod id>`) after the original, and hooks the handler: it
runs the original, then the mod's item if the ID is Ashcord's. The server ID
is the one the menu was last built for. Both signatures resolve on Stable
and Canary 102044. Not yet confirmed live with a real right-click: the
guild ID argument is inferred from the builder looking it up in a map.

### Clicks

A click calls the item's `dyn Fn` with the closure's data pointer first. Ashcord
stores the item's registry key and the menu's target in the closure (0x58
bytes, marked with `AshM`), so one handler serves every item of every menu.

### The `op`/`action` catalogue

The "JSON-described catalogue of UI actions" from the README turned out to be
a test-control protocol: `pointer`, `inspect`, `highlight`,
`screencast_frame`, `watch`, windows `main` / `overlay` / `call_popout`, test
hooks such as `failNextExternalOpen`. It drives the existing UI from outside
and can't add anything to it. It sits behind Phoenix's token-protected local
interface, so I'm leaving it alone.

### Ashcord's page, drawn natively

Ashcord's page is built from Discord's own components, so it looks and
behaves like every other settings page. Built in `crates/mods/src/native_page.rs`;
the sidebar side is in `settings_entry.rs`.

**Borrowing a panel.** Discord's panel value is a closed enum and every
`match` on it is a jump table without a range check, so a panel value of
Ashcord's own would jump into the weeds. Instead, Ashcord's page borrows the
Developer panel (17): the Ashcord row runs the Developer row's own click,
then sets Ashcord's `OPEN` flag; while it's set, the Developer page shows
Ashcord's rows instead of its own.

- **The Developer row's click.** The page row constructor call (`0x174903`,
  `fn 0x209331`) is already redirected. After the original builds a row, its
  click closure is at row+0x50 (data) and row+0x58 (vtable); the panel byte
  is at closure+0x58. The Developer row's closure is kept while the sidebar
  builds, and the Log Out redirect (the sidebar's last row) makes it current.
- **Leaving.** Every page row's vtable is swapped for a copy whose
  `call_once`/`call_mut`/`call` clear `OPEN` and then call Discord's. The
  copy keeps Discord's drop, size and alignment, so Discord frees the closure
  as before. If the Developer row is built unselected, Discord moved on some
  other way (the settings closed, search), and `OPEN` clears too.
- **Highlight.** While `OPEN` is set, page rows are built unselected and the
  Ashcord row selected.

**The Developer page** (`DeveloperPage`) renders through `fn 0x77c5729` and
three wrappers into the page builder `fn 0x7944d0f(self, cx)`, which builds two
rows and pushes each onto its list of children with `fn 0x9e7fb5(&vec, element)`:

| Row | Built by | Pushed at |
|-----|----------|-----------|
| Developer Mode | `fn 0x77a472b`, called at `0x7945761`; its 8th argument is the context | `0x79457ce` |
| Application Test Mode | `fn 0x779a95a`, called at `0x7945919` | `0x79459e3` |

Both pushes are redirected. While `OPEN` is set, Discord's row is dropped
(`fn 0xb01ecd0(&element)`, the generic element drop) and Ashcord's rows are
pushed in its place; the second push pushes nothing. The context comes from
the redirected Developer Mode call.

**The switch row** is `fn 0xaeecbc0`, Discord's labelled switch (102
callers, draws `switch-label`):

```
(&ElementId, &label: SharedString, &extra, checked: u8, disabled: u8,
 message: *mut RcBox, message_vtable, cx) -> element
```

- `ElementId` from a string: `fn 0xdce5663(out, ptr, len)`.
- `extra` is 0x52 bytes: +0 an optional second label (0xff = none), +0x18
  the description text (0xff = none), +0x38 the description element (0 =
  none), +0x40/+0x48 an optional trailing element, +0x50 a `u16` icon (0xffff
  = none).
- The description element is a text element: `fn 0xac93ef0(size: u16 = 0xf,
  variant = 2, colour = 0, &text, cx)`, which takes the text.
- Labels and descriptions go through the translation lookup `fn 0xb37fcb0`
  with Ashcord's text as the fallback.

**Messages.** A row doesn't carry a closure: it carries a message, an
`Rc<dyn Any>` (`RcBox` of strong, weak, then 24 bytes; vtable drop, size,
align, `type_id`), stored at interactivity +0x90/+0x98 by `fn 0xaeb3fc0`
unless the row is disabled. A click hands it to the page's message handler,
`fn 0x7817a50(closure, &Rc<dyn Any>, window, cx)`, which downcasts it with
`fn 0x77511d4` (comparing `type_id` with the `TypeId` at `0x170db530`) and
**panics on a mismatch**. The first probe crashed Discord exactly there.

So the handler is inline-hooked (its prologue, `push r15; push r14; push rsi;
push rdi; push rbx; sub rsp, 60h`, relocates cleanly): a message whose vtable
is Ashcord's is handled by Ashcord (marker 0xa5, the new value, the row's
index) and never reaches the downcast; every other message goes to Discord's
handler. Ashcord allocates the `RcBox` with Discord's allocator (`fn 0x69901c0`)
so Discord can free it. After a click, gpui renders the page again on its
own, so the switch moves at once.

**The title.** The header's title comes from the panel label lookup
`fn 0xa0a0d46(out, panel)`. Its calls outside the sidebar are redirected,
and while `OPEN` is set, Developer's label reads "Ashcord" when the caller is
in the settings view's code. The header's call is the one at `0x7646e08`.

**Saving.** A click writes settings.toml through `SettingsDoc` (`toml_edit`,
so comments and order stay), after checking the result parses as Ashcord's
settings.

**What's not on the page yet:** settings that aren't switches (theme file,
idle minutes, search engine) still live in the Ashcord Settings window.

### Decisions worth flipping (Stable 101989)

Some plugins need one answer changed, not a screen drawn.

- **Masked links.** The link click handler `fn 0x10c2b809` asks
  `fn 0x1121867c(store, domain)` whether the domain is trusted, and skips
  the "Leaving Discord" dialog when `!masked || trusted`. The dialog's
  "Trust … from now on" box calls `fn 0x1121840b` (domains) and
  `fn 0x112183a6` (protocols, through `fn 0x10c2b619`). AlwaysTrust makes
  `fn 0x1121867c` answer yes.
- **Volume limits.** The user-volume menu (`fn 0x477b060`) builds its slider
  through `fn 0x456fef7`, which calls the slider builder `fn 0xaa0c520` with
  min 0 and max `200.0` (`movss xmm2, [rip+…]`). The curve from stored volume
  to slider position (`fn 0xa2d92a4`) ends in `minsd` against `200.0`, and the
  set-volume functions (`fn 0xc5f6080` and its stream twin) clamp to `200.0`
  before the engine. VolumeBooster points those loads at bigger constants.
  The checker's `--refs` misses SSE loads like these: use `--xrefs`.
- **Message hover bar (ShowAllMessageButtons, built).** `fn 0x7dd6d1f` adds
  each button from a byte in its props: `+0x64` reactions, `+0x65` edit,
  `+0x66` reply, `+0x69` forward, `+0x32` create thread, `+0x33` view thread,
  `+0x81` official, `+0x89` publish, `+0x34` delete, `+0x35` more; `+0x6C`
  swaps in a Delete-only bar (`fn 0x7dd69ab`, for unsent messages). The props
  come from `fn 0x801874c`, which only copies them from the message row's
  state (caller `fn 0x7f7c7cd`), so the Shift check is further up.
  Live (21 December 2026): `ASHCORD_TRACE_OUT=0x801874c:18` logged the
  props once while hovering one message, and they didn't change while Shift
  was held. Either Phoenix's bar has no Shift variant, or Shift is read
  where the bar is drawn rather than in its props.
  Then, logging the button bytes one by one (`:0x32+0x33+0x34+...`) over
  several messages with and without Shift: three combinations, by message
  (reactions, reply and forward on others' messages; reactions, edit and
  forward on my own; reactions only on some), and Delete (`+0x34`) was 0
  and More (`+0x35`) 1 throughout. Yet the bar does show more icons with
  Shift held (checked by eye): `fn 0x801874c` is only the props' `Clone`.
  Logging the bar builder's own argument (`arg:0x7dd6d1f:18:...+*0x20`)
  showed it: with Shift, `+0x31` (quick reactions) goes 0, the extras list
  at `+0x18` (cap, ptr, len) fills with button kinds, and on my own message
  Delete turns on and More off. The props are filled by `fn 0x7ee2499`
  (boxed as `dyn Any` with vtable `0x17149ce8`, `TypeId` at `0x17142a40`),
  which builds two rows with `fn 0xeb0705e(out, perms, expanded, ..)`: the
  compact row (`+0x18`, expanded 0) and the Shift row (`+0x38`, expanded 1).
  Kinds: 0 Copy ID, 1 Copy Link, 2 Configure, 3 Mark Unread, 4 Bookmark,
  5 Pin, 6 Thread, 7 Reply, each with a shown flag from the permissions.
  The message row then rebuilds both rows on every hover (`fn 0x7ee2797`,
  called at `0x7f8060c` on the cloned props) with `and r8b, 1` on a packed
  hover state whose bit 0 is Shift, so patching the first fill alone does
  nothing (live: the compact row stayed empty). ShowAllMessageButtons makes
  both compact builds expanded: `xor r8d, r8d` at `0x7ee2625` and
  `and r8b, 1` at `0x7ee27d0` become `mov r8b, 1`.
- **Image mosaic (NoMosaic, built).** Two or more attachments go through
  `fn 0x7f1e5ac`, which calls `fn 0xe06e527(out, items, count, width)`: a
  switch on the count (0 to 4, then rows of three) that builds a `Vec` of
  32-byte rows `{cap, ptr, len, height: f32, flag: u8}` of cells from
  `fn 0xe06125b(out, index, size)`, allocated with Discord's allocator
  (`fn 0x69901c0`). NoMosaic means building one row per image there.
  Past four images it isn't a simple chunk size: it lays out the 1 or 2
  leftover images first (`n mod 3`, one-cell rows use the image's own aspect
  from `[items]`), then loops over rows of three with the width divided by
  3.0. So NoMosaic needs a replacement for `fn 0xe06e527` that calls it
  with a count of 1 per image and fixes each cell's index, in an outer `Vec`
  from Discord's allocator.
- **Quick reactions (MoreQuickReactions).** The hover bar's quick
  reactions reach the props filler (`fn 0x7ee2499`, from `fn 0x7f86b50`) as
  a stored slice at `+0x60` of a per-channel state struct, three items of
  0x50 bytes, so the "top three" is picked where that state is filled. The
  bar's type is `message_view::hover_bar::quick::HoverQuickReactions`
  (`TypeId` at `0x17144dd8`, used in four functions).

  Built since. The list is chosen in `fn 0xe87f2bb`
  (`composer_shortcodes.rs`):
  - It takes your most used emojis (`fn 0xe87edf1`).
  - Below 3 of them (`cmp rax, 3` at `0xe87f351`), it tops them up with
    "100", "laughing" and "sparkling_heart".
  - Then `take(3)` (`mov qword [rdx+20h], 3` at `0xe87f449`) collects in
    place (`fn 0xfbafc34`).

  The selector's chain is `fn 0x7eba410` → `fn 0x81a7be6` → `fn 0xe87f2bb`.
  `fn 0x809146c` then maps the items into the 0x50-byte slice, and every
  later step is sized by its length.

  The function has one other caller, `fn 0x64e6487`, a per-message context
  builder; I don't know what it shows.
- **Super reactions (SuperReactionTweaks).** Before playing a super
  reaction, `fn 0x305d8b9` (`chat\burst.rs`) counts the tracked effects for
  the same message and kind (`fn 0x2fcfbc1`). It plays only while that
  count is at most 4 (`cmp rax, 4; jbe` at `0x305d9c7`).

  "Super react by default" isn't found yet. The picker's burst toggle props
  are an `Option` at picker state `+0x260`, built by `fn 0xe8f2176`, with
  the checked byte at `+0x70`. Next: trace where `+0x260` is first written
  when the picker opens.
- **Typing dots (NoTypingAnimation).** The chat's dots are
  "typing-dots" in TypingUsers (`fn 0x632b96a`); mana's painter is
  `fn 0xb39f920`, which the avatar status code calls (`fn 0xb2527f0`, twice;
  the second passes a fixed 1.0 in `xmm3`, so that isn't the phase). The
  shared component is `fn 0xaeef250` (seven callers, the chat's through
  `fn 0x632b96a`), rendered by `fn 0xb0a70e0`; the painter keys each dot as
  `typing-dots-leaf-{n}` and hands it to `fn 0xb181a10`, so the motion comes
  from gpui's animation state for those ids, not from a constant here.
  The painter boxes each dot as an element (`fn 0xb181a10`, vtable
  `0x1758EBF8`, paint `fn 0xb41b160`).

  Built since: every user of the dots asks the shared animation getter
  `fn 0xb1ba820(id, &spec, cx, window)` (24 callers) for progress, and gets
  `eax = 1` with progress in `xmm0`, or `eax = 0` for none. The typing spec
  is 1.2 s a loop, or 2.4 s under reduced motion, so reduced motion only
  slows the dots. It has copies at:
  - `0x17551A00`: the chat component, `fn 0xaac2430`, key "pulse";
  - `0x1759BE88`: the avatar status dots, paint `fn 0xb41b160`.

  The call's "Show Chat" button asks a variant, `fn 0x9754800`, with the id
  "call-chat-typing".

  Each dot computes `t = frac(p + 1 - 0.125 i)` and turns it, through
  keyframes, into opacity `0.32 + 0.68 v` and scale `0.8 + 0.2 v`. With no
  progress the dot is drawn at the pair (1.0, 1.0) stored at `0x143422D0`.
  Under a check I haven't identified (`fn 0xb3d87e0`) it uses the resting
  pair (0.32, 0.8) at `0x17584C70` instead. Those constants in the paint
  are these pairs, not hover colours as I first thought.
- **Avatar crop (UnlockedAvatarZoom, parked).** The crop view is
  `fn 0x91442de` ("image-crop-picture", "image-crop-hint"); its buttons are in
  `fn 0x90ee010` and the position fields in `fn 0x9143d5b`. No zoom clamp
  (`minss`/`maxss`) is in any of them, so the limit is set where the zoom
  changes, not where it's drawn.
- **Streaming apps (StreamerModeOnStream, parked).** Discord's list of
  streaming apps (OBS, XSplit, Bebo, Streamlabs, Twitch Studio) is the table
  at `0x195ab1d0`, scanned by `fn 0xfd196fc` from the running-games scan
  (`fn 0xc79c310`). Streamer mode's `auto_toggle` setting reacts to that scan.
  Treating "I'm live" as one more streaming app would do it, once the scan's
  result is found where streamer mode reads it.
- **Animated images (AlwaysAnimate, built).** CDN addresses are built by
  `fn 0xf3d7d7f(out, base, .., size, animated)`, which appends
  `&animated=true` when its last argument (from each request's byte at
  `+0x80`, set on hover) is set: `cmp byte [rbp+98h], 0; je` at `0xf3d7ec7`.
  AlwaysAnimate drops the `je`. (`fn 0xf3d81e9` adds it for `a_` hashes on
  another path.)
- **Message length (CharacterCounter).** I first missed it, but the chat box
  has a counter: it is hidden until a tenth of the limit is left. The message
  box's counter state (`fn 0x11f5ea03`) and the edit box's (`fn 0x11f5e8da`)
  compare the characters left with `limit / 10` (`shr rdx, 3` after a multiply
  by `0xCCCC…CCCD`); the limit is 2000, or 4000 with Nitro (`fn 0xccab2a0`).
  Past the limit there is also a banner (`fn 0x617eb49`,
  "composer-char-count-banner") and a screen reader announcement
  (`fn 0x1708f62`, `LimitAnnouncer`).
- **Loading tips.** The "Connecting" screen (`fn 0x8759902`, "connecting-tip")
  asks `fn 0x8802e34(out, number)` for its tip on every frame: a jump table over
  about 60 tips, most ending in the shared tail that translates the tip into
  `out+8` and sets the tag at `out` to 0. Keybind tips take arguments and go
  through `fn 0xb381d70` instead. LoadingQuotes hooks the function and answers
  through the same translation lookup with an unknown key.
- **Profile roles.** The popout (`fn 0x116bc43`) lays out roles with
  `fn 0x8f7e51d(out, roles, len, .., width, expanded)` and passes the section
  (`fn 0x116921c`, then `fn 0x916d4b6`, "pb-roles-list") a toggle mode: 2 (none)
  without an overflow, else the popout's `expanded` byte (0 shows "View
  {numberOfItems} more", 1 "Collapse Roles"). The full profile's About tab
  passes 2 with every role. AlwaysExpandRoles makes both reads constants.
- **Relative timestamps.** `<t:…:R>` is formatted in `fn 0x12359199` (the
  style letters `tTdDfFsSR`). The R branch takes the distance in ms, divides it
  into seconds, minutes, hours, days, months (days / 30.x) and years (months /
  12), each through `f64::round` (`fn 0x13779670`), then walks a table of
  (count, unit, limit) built on the stack: 60, 60, 22, 26, 11. The first count
  under its limit wins; `fn 0xf791506` fills in the locale's string ("{n} days
  ago"). DontRoundMyTimestamps redirects the six `round` calls to `floor`.
  The strings themselves are per-locale tables of `&str` (0x490 bytes a
  locale) that code indexes, so `--refs` finds nothing; `--refs-in` does.
- **Lonely calls.** The disconnect is the async task `fn 0xc4e1f70`, which
  tags it `call_idle_disconnect`. Each poll first polls the boxed future it
  waits on (`call 0x9f6ee20`, a `dyn Future` poll that answers 1 for
  pending); pending, it jumps (`jne` at `0xc4e1fd5`) to store state 3 and
  return; done, it disconnects. DisableCallIdle makes that `jne` a `jmp`, so
  the task ends when the wait does and never disconnects. `call_idle.rs` in
  the desktop crate (`fn 0x47d26b9`, `fn 0x47d2658`) holds the popups.
- **Blocked replies (not done).** `fn 0xcbba0b0` builds the
  `UNBLOCK_TO_JUMP` / `UNIGNORE_TO_JUMP` / `JUMP_REJECTED_SPAM` dialog, called
  from `fn 0xa109e06`, which six closures reach through vtables. The decision
  is upstream of them: each closure gets the jump's `Result` and, on an
  error, asks `fn 0xaec5f00` whether it's a rejection worth a dialog. The
  rejection is made where the jump is requested; that's the next place to
  look.
  The dialog's kind is a niche enum at the payload's start:
  `0x8000000000000000 | k` with k = 0 (no dialog), 1 (blocked), 2 (ignored),
  else 3 (likely spammer, with a moderator flag at `+0x18`); its jump table
  is at `0x17f756fc`. The six handlers (for example `fn 0x63b9ad0`) run in
  a window update (`fn 0x635ff72`, "window not found") and get the jump's
  `Result` already made, so the producer is in an async task. Next: trace
  `fn 0xa109e06` live (ASHCORD_TRACE) while clicking a reply to a blocked
  user, and read the stack.
- **Media size (FixImagesQuality, built).** Attachment and embed addresses
  come from `fn 0xf3fa03e`; `r14b` (set by `mov r14b, 1` at `0xf3fa26a`
  unless the shown size is the image's own) adds `width=..&height=..` in two
  places (`0xf3fa430`, `0xf3fa661`). FixImagesQuality makes it `xor r14d,
  r14d`. Every address already asks for `quality=lossless`.
- **Server folders (PlainFolderIcon, built).** The rail item for a folder
  (`fn 0x26b9328`) branches on how far open it is (`xmm6`, 0 to 1) at
  `0x26b9bb6`: at 1.0 the folder icon (`fn 0x2683c39`, "open-folder-icon"),
  at 0 the server icons (`fn 0x2611c02`), between both. PlainFolderIcon makes
  the 1.0 `jae` a `jmp`.
- **Enter to send (CtrlEnterSend, built).** `fn 0x64d0e9c` sets up the chat
  keymap. It builds one context per message box (`ChatComposer >
  RichTextEditor`, `ChatEditMessage >`, `ChatForwardMessage >`,
  `ProfileMessage >`, `ChatThreadStarter >`, ...) and loops over the keys at
  `0x1496d380` (`enter`, `ctrl-enter`, `cmd-enter`, `ctrl-cmd-enter`),
  binding each to the six send actions; plain `enter` branches (`je` at
  `0x64d131f`) to bindings under `ChatComposer && !…`, so autocomplete keeps
  Enter. The rich text editor's own keymap (`fn 0xb3e7fc0`) binds `enter`,
  `shift-enter` and `alt-enter` to `rich_text::Newline`. CtrlEnterSend
  points the plain-Enter branch at the loop's "next key" step. The
  `conjure_chat::SendMessage` binding (`fn 0x371ce55`, `ConjureComposer`)
  is a different composer.
- **DM list counts (NoPendingCount, built).** The DM list's fixed entries
  are made by small builders `(out, count, ..)` that keep the count with
  `mov edi, edx` and store it at `+0xA0` for the badge: Friends
  (`fn 0xe1ffe9c`, pending requests), Family Center (`fn 0xe1fff52`) and
  Message Requests (`fn 0xe200008`). They differ only in the label's length
  (`mov r14d, 7` and `10h`). NoPendingCount makes the `mov` an `xor`.
- **Owner crown (ForceOwnerCrown, parked).** My first lead was wrong:
  `fn 0xe015589` is the Mod View permissions panel, where badge kind 2 means
  "from being Server Owner". The member list's crown tooltip is
  `fn 0x124e41cc`, called from the member row (`fn 0xddd0640`). The row shows
  the crown when the row item's byte `+3` (`is_owner`) is set and the row has
  no "Cannot view this thread" label. There is no member-count rule at
  render; whatever sets `+3` is upstream, where rows are built. Next: in a
  large server, trace `fn 0xdddca59` and read `+3` on the owner's row.
- **Name colours (IrcColors, RoleColorEverywhere, parked).** My first lead
  (`fn 0x7dd4ebe`, `text_row.rs`) was the flagged-message evidence card,
  which never has a colour; that is why live traces of it logged nothing.
  The chat header is drawn from the message row (`fn 0x7f7c7cd`) through a
  renderer table: cozy `fn 0x5f0bb40`, compact `fn 0x5f0dbe0`. Both build
  the name with `fn 0x5f09d35(el, name, len, &Option<Hsla>)`, which prefers
  the role colour. The row's props come from `fn 0x7f86b50`: display name
  at `+0x1E0`, author id at `+0x200`, colour (tag, then Hsla) at `+0x240`.
  IrcColors would fill an empty colour from a hash of the id after that
  function returns. Discord draws no frames while a full-screen game
  covers it, so draw-path traces need its window in front.

## Design for the sidebar entry

Steps 1 to 4 are built and work; 5 is next.

1. **Redirect one call.** At `0x1760d6`, `fn 0x17299a` calls the Log Out row
   constructor `fn 0x2095c9`, and that's its only caller. Pointing that
   `call rel32` at Ashcord's function changes one instruction.
2. **Ashcord's function** receives the same arguments, and:
   - builds an "Ashcord" row by calling `fn 0x2095c9` itself, with id
     `ashcord-settings` and a label from the i18n lookup with fallback
     "Ashcord";
   - swaps the row's vtable (`+0x58`) for Ashcord's own. The vtable keeps
     the same size and alignment (32, 8), so Discord frees the closure
     itself when the row goes away;
   - pushes the row onto the `Vec`, which sits at `out + 0x1110` in the
     caller's frame, growing it through `fn 0x25f600` when it's full;
   - builds Log Out into `out` as before, so it still comes last.
3. **The click** runs Ashcord's handler: the Developer row's own click,
   then Ashcord's page takes the panel over. Without the pieces that needs,
   it opens the Ashcord Settings window.
4. **Leaving the page.** Every page row's click closes Ashcord's page first
   (see above).
5. **Later:** an "Ashcord" section header (a 64-byte section entry of
   Ashcord's own, built by `fn 0x2931d6`). The message menu item is
   built; see above.

Anchors to re-find it all on a new build:

- `us-logout` (the redirected call is the first call after its `lea`);
- `USER_SETTINGS_USER_SECTION` (the section table points at it);
- the `mov [reg+3e8h], dl` inside the panel setter.

## Open questions

- Whether the frame offset `0x1110` holds across builds, or needs re-finding
  each time like the addresses.
- Settings search: with a query, the Developer page's rows may be filtered
  out before they're pushed, and Ashcord's rows still go in.

## Risks

- **Build-specific.** Unlike import hooks, these hooks target Discord's own
  code and must be re-found on every Discord update. String anchors make that
  mostly automatic with `ashcord-check`, but not always.
- **Crashes.** A wrong struct layout on Discord's UI thread crashes Discord.
  Every hook needs a verify step, and the unknown-build safety net must keep
  them off on unchecked builds.
- **Detection.** Discord's crash reporter compares code. Code hooks are more
  visible than data patches.
