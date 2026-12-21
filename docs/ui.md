# Ashcord's UI framework

Phoenix draws its whole interface itself, on the GPU. There's no JavaScript,
no DOM and no React tree to inject into, so mods can't add UI the way Vencord
plugins do. Ashcord brings its own UI layer instead, in the `ashcord-ui`
crate. It has four parts:

| Part | What a mod gets |
|------|-----------------|
| **Settings schema** | Declare your settings once. They appear in Ashcord Settings with the right controls, and a test checks them against the settings file. |
| **Overlay** | Toasts, floating panels and commands in a command palette (<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd>), drawn over Discord's window. |
| **Views** | A small declarative UI tree (cards, text, badges, buttons, toggles, sliders, inputs, pickers) that panels are made of. |
| **Context menu items** | Items in Discord's own right-click menus (message, user, channel). The click gets what the menu was opened on. |

```mermaid
flowchart LR
    subgraph Discord.exe
        M["your mod"] -->|"ui().toast / command / show_panel"| U["ashcord_ui::ui()"]
    end
    U <-->|"two named pipes, JSON frames"| H["ashcord.exe --overlay"]
    H -->|"draws over"| W["Discord's window"]
```

The overlay runs in **its own process**: `ashcord.exe --overlay`, which
Ashcord starts when Discord starts. Mods inside Discord only send data, so a
bug in drawing can never crash or freeze Discord. If the overlay stops,
Ashcord restarts it (up to three times) and sends it everything it should be
showing again.

## Settings

Add a `Section` to your mod and list it in `ModPatch::settings`:

```rust
use ashcord_ui::settings::{Field, Kind, Section, page};

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo { id: "my-mod", /* ... */ },
    verify: None,
    settings: &[&SETTINGS],
    apply,
};

pub static SETTINGS: Section = Section {
    table: "my_mod",              // [my_mod] in settings.toml
    title: "My mod",
    about: "One sentence on what it does.",
    page: page::EXTRAS,           // or any name, for a page of your own
    switch: Some("enabled"),      // the on/off switch in the card's corner
    link: None,                   // Some(("Docs", "https://...")) for a link
    fields: &[
        Field {
            key: "delay",
            label: "Delay",
            help: "Shown when you hover the label.",
            kind: Kind::Int { min: 0, max: 60, suffix: " s", zero: Some("off") },
        },
    ],
};
```

The field kinds:

| Kind | Control | TOML type |
|------|---------|-----------|
| `Toggle` | checkbox (toggles next to each other share a row) | boolean |
| `Int { min, max, suffix, zero }` | slider; `zero` names the value 0, like "never" | integer |
| `Text { hint }` | text box | string |
| `Color` | colour picker, stored as `#rrggbb` | string |
| `Choice { options, custom }` | drop-down; `custom` allows any other value | string |
| `File { folder, extension, none }` | drop-down of files in a folder next to settings.toml | string |

Then add the same keys, with defaults and a comment, to `DEFAULT_SETTINGS` in
`crates/mods/src/config.rs`. Read them in `apply` with `ctx.settings.flag(table,
key)`, `.int(…)` or `.text(…)`; a struct in `Settings` is optional.
Two tests in `crates/mods/src/catalogue.rs` keep the two in step: every field
you declare must exist in the defaults file with the right type, and every
option in the file must appear in the window. You never edit the settings
window itself.

The same sections appear on Ashcord's page in Discord's own settings (User
Settings → Ashcord), grouped by page, drawn with Discord's switch rows. Toggles
can be changed there; other kinds show their value and point to the settings
window. A mod's fields show only while its switch is on, on both.
## Toasts, commands and panels

`ashcord_ui::ui()` works from anywhere in a mod: inside `apply`, a hook or a
thread of your own. Nothing waits for the overlay. Commands and panels are
kept and sent once it's up, and toasts wait for it (up to 16).

```rust
use ashcord_ui::protocol::{CommandInfo, Panel, Toast};
use ashcord_ui::view::{Tone, View};
use ashcord_ui::ui;

// A toast in the corner of Discord's window. Optional: a tone, how long it
// stays, and a button that runs a command.
ui().toast(
    Toast::info("My mod", "Something happened.")
        .tone(Tone::Success)
        .duration_ms(8_000)
        .action("Details", "my-mod.details"),
);

// A command in the palette. Ids are "<mod id>.<name>".
ui().command(
    CommandInfo::new("my-mod.details", "My mod", "Show details")
        .keywords(&["status", "info"]),
    |ui| {
        ui.show_panel(Panel::new("my-mod", "My mod", details()), |ui, event| {
            if event.widget == "close" {
                ui.close_panel("my-mod");
            }
        });
    },
);

fn details() -> View {
    View::build(|v| {
        v.heading("All good");
        v.card(Some("Numbers"), |v| {
            v.text("Things done: 3");
            v.progress(0.75, Some("75%"));
        });
        v.row(|v| {
            v.primary_button("refresh", "Refresh");
            v.button("close", "Close");
        });
    })
}
```

### Events

A panel's handler gets a `UiEvent` for everything the user does in it:

```rust
use ashcord_ui::protocol::{EventKind, Value};

|ui, event| match (event.widget.as_str(), &event.kind) {
    ("refresh", EventKind::Clicked) => ui.update_panel("my-mod", details()),
    ("volume", EventKind::Changed(Value::Number(v))) => set_volume(*v),
    ("enabled", EventKind::Changed(Value::Bool(on))) => set_enabled(*on),
    ("name", EventKind::Changed(Value::Text(name))) => rename(name),
    _ => {}
}
```

The overlay updates a widget's value as the user edits it, so you don't have
to send the view back after each change. Call `update_panel` when *your*
data changes: a new view replaces the old one, and the panel keeps its
position.

Handlers run on Ashcord's UI thread, never Discord's, one at a time. They may
block briefly. A panic in one is caught and logged.

### Widgets

| Builder | Event |
|---------|-------|
| `heading`, `text`, `muted`, `text_toned`, `code`, `badge`, `link`, `progress`, `separator`, `space` | none |
| `button`, `primary_button`, `button_styled` | `Clicked` |
| `toggle(id, label, on)` | `Changed(Bool)` |
| `slider(id, label, value, min..=max, step)` | `Changed(Number)` |
| `input(id, label, value, placeholder)` | `Changed(Text)` |
| `select(id, label, value, [(value, label), ...])` | `Changed(Text)` |
| `color(id, label, "#rrggbb")` | `Changed(Text)` |
| `row`, `column`, `card(title, ...)` | layout |

Tones (`Normal`, `Muted`, `Accent`, `Success`, `Warning`, `Danger`) colour
text, badges and toasts.

## Context menu items

Discord's own right-click menus can carry items from mods. Unlike the
overlay, these are real Discord menu items: Ashcord builds them with
Discord's own functions, so they look like every other item.

```rust
use ashcord_ui::menu::{self, Menu, MenuItem, Target};

menu::add(
    MenuItem { menu: Menu::Message, id: "my-mod-quote", label: "Quote" },
    |target| {
        if let Target::Message { channel_id, message_id } = target {
            log::info!("quote {message_id} from {channel_id}");
        }
    },
);
```

- Items appear at the end of the menu, after a separator, in the order they
  were added. Adding an item with an id that's already there replaces it;
  `menu::remove(id)` takes it out.
- The click runs on a thread of its own, never on Discord's UI thread, so
  it may block. A panic is caught and logged.
- `label` is `'static` because Discord keeps a pointer to it.
- IDs are Discord snowflakes. To show something, use the overlay (a panel,
  a toast).

Each menu is a hook in `ashcord-mods` that changes one instruction in
Discord, so it's off by default, only runs on builds it was checked against
(`HOOK_BUILDS`), and the user turns it on in Ashcord Settings. When it's off
or the build is new, your items simply don't show. There are three:
`[message_menu]`, `[user_menu]` and `[channel_menu]`.

## Trying it without Discord

The overlay demo opens a stand-in window and puts the overlay over it, just
as Ashcord does over Discord:

```powershell
cargo build -p ashcord-launcher
cargo run -p ashcord-launcher --example overlay_demo -- --panel
```

Edit `crates/launcher/examples/overlay_demo.rs` to try your own views. With
`--palette` it opens the palette at start. In debug builds,
`ASHCORD_OVERLAY_DUMP=<file>` makes the overlay write what it draws to that
file every second (width and height as little-endian `u32`, then RGBA), for
screenshots that contain nothing but the overlay.

## Built in

Ashcord registers its own commands:

- **Show what Ashcord changed**: a panel listing every mod and what it did
- **Open Ashcord Settings**
- **Open the log**
- **Open the themes folder**

CustomRPC adds **Show Rich Presence status**, a small real example of a
mod-side panel (`crates/mods/src/rpc.rs`).

The `[ui]` section of settings.toml turns the overlay off, changes the palette
shortcut (empty for none), and turns off the toast shown when Ashcord loads.

## How the overlay behaves

- It's a transparent, borderless window over Discord's client area, kept just
  above Discord in the window order, not above everything. Another app
  in front of Discord also covers the overlay.
- The mouse passes through wherever it draws nothing, so Discord works as
  usual around a panel or toast.
- It isn't owned by Discord's window. Owned windows share input with their
  owner, and a stuck overlay could then freeze Discord.
- The palette shortcut is registered only while Discord or the overlay is the
  window in front, so it never takes the keys from another app.
- When Discord is minimised or closed to the tray, it draws nothing.

## The protocol

Both directions are length-prefixed JSON frames (`u32` little-endian length,
then the JSON) over `\\.\pipe\ashcord-ui-<discord pid>-down` (to the overlay)
and `-up` (from it). The pipes refuse remote clients, and Ashcord checks that
the process connecting is the overlay it started. Messages are tagged by an
`op` field; see `crates/ui/src/protocol.rs`. Unknown messages are skipped, so
an older overlay and a newer Ashcord (or the other way round) still get along.
