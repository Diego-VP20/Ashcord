# Writing a plugin

Most of what people want from a client mod is "when X happens, do Y" or
"change what I send". Ashcord has a small API for exactly that, in
[`crates/mods/src/api.rs`](../crates/mods/src/api.rs). A plugin written
against it never touches Discord's code, addresses or memory, so it keeps
working across Discord updates.

## Why it doesn't break

Phoenix is compiled Rust: there is no JavaScript to patch, and the addresses
of its functions change with every build. Ashcord keeps that problem in one
place:

- A handful of **hooks** in Ashcord itself find Discord's code by signatures.
  One sees every Gateway event Discord receives, one sees each message you
  send just before it leaves, and others add items to Discord's menus and
  Ashcord's page to its settings.
- [`ashcord-check`](../README.md#-checking-a-new-discord-build) verifies
  those signatures against each new Discord build, and the hourly build watch
  opens an issue when one stops matching. When that happens I fix the hook,
  not the plugins.
- **Plugins only see data**: Discord's own JSON for events and messages,
  named the way Discord's API documents them (`MESSAGE_CREATE`,
  `author.id`, `content`). Those names are Discord's public API, which bots
  and other clients rely on too, so they change rarely and slowly.

So a plugin breaks only if Discord changes the shape of an event it reads,
and even then it fails softly: a field that doesn't parse means the handler
does nothing, and a handler that panics is caught and logged.

## A whole plugin

```rust
//! Shout: a notification when someone writes in all caps.

use serde::Deserialize;

use crate::api::{Context, Dispatch, Field, Kind, Plugin, Section, Toast, Verdict, page, show_toast};

pub const TABLE: &str = "shout";

crate::plugin! {
    pub static PATCH = Plugin {
        id: "shout",                    // stable, kebab-case
        name: "Shout",                  // as people see it
        description: "A notification when someone writes in all caps.",
        table: TABLE,                   // its table in settings.toml
        switches: &["enabled"],         // keys that must all be on
        settings: &[&SETTINGS],
        start,
    };
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "Shout",
    about: "A notification when someone writes in all caps.",
    page: page::NOTIFICATIONS,
    switch: Some("enabled"),
    link: None,
    fields: &[Field {
        key: "min_length",
        label: "Shortest shout",
        help: "Letters a message needs before it counts.",
        kind: Kind::Int { min: 1, max: 50, suffix: " letters", zero: None },
    }],
};

#[derive(Deserialize)]
struct Message {
    content: String,
}

fn start(ctx: &mut Context<'_>) {
    let min = ctx.int("min_length") as usize;
    ctx.on(&["MESSAGE_CREATE"], move |d: &Dispatch<'_>| {
        if let Ok(m) = serde_json::from_str::<Message>(d.d) {
            let letters: Vec<char> = m.content.chars().filter(|c| c.is_alphabetic()).collect();
            if letters.len() >= min && letters.iter().all(|c| c.is_uppercase()) {
                show_toast(Toast::info("Shout", "Someone is shouting."));
            }
        }
        Verdict::Keep
    });
}
```

Then:

1. Add `pub mod shout;` to `crates/mods/src/lib.rs` and `&shout::PATCH` to
   `PATCHES` in `crates/mods/src/catalogue.rs`, before the hooks at the end.
2. Give every setting a default, with a comment, in `DEFAULT_SETTINGS` in
   `crates/mods/src/config.rs`:

   ```toml
   [shout]
   # A notification when someone writes in all caps.
   enabled = false
   # Letters a message needs before it counts.
   min_length = 5
   ```

   A test checks that every field has a default of the right type.
3. Add a row to the mods table in the README.

That's all. The plugin shows up in Discord's settings (User Settings →
Ashcord) and in the Ashcord Settings window, and the Gateway hook is
installed as soon as one plugin that's on registers a handler.

## What `start` can do

`start` runs once, early, before Discord's own code. It reads settings and
registers handlers; the work happens in the handlers.

| Call | What it does |
|------|--------------|
| `ctx.flag(key)`, `ctx.int(key)`, `ctx.text(key)`, `ctx.list(key)` | Read the plugin's settings (`list` splits on commas). Missing keys fall back to the defaults. |
| `ctx.settings()` | All settings, to read another table. |
| `ctx.on(events, handler)` | Call `handler` for each Gateway event named in `events`. |
| `ctx.on_send(handler)` | Call `handler` with each message you send, as JSON, before it leaves. |
| `ctx.on_open(handler)` | Call `handler` with each web link you open from Discord; return `Keep`, `Open(other)` or `Block`. |
| `ctx.menu(menu, id, label, run)` | Add an item to a right-click menu (`Menu::Message`, `Menu::User`, `Menu::Channel`, `Menu::Server`). |
| `ctx.skip(reason)` | Stay off, for a reason shown in the log, like "no words set". |

Handlers can be closures, so values read in `start` move into them; no
statics needed.

### Gateway events

A handler gets a `Dispatch` with `t`, the event name, and `d`, its data as
JSON text. Parse only the fields you need with a `#[derive(Deserialize)]`
struct. It returns a `Verdict`:

- `Verdict::Keep` leaves the event alone. Use it for anything that only
  watches.
- `Verdict::Data(json)` replaces the event's data. The next handler sees the
  new data.
- `Verdict::Event { t, d }` turns it into another event.
- `Verdict::Drop` makes Discord ignore it.

Every handler that asked for an event sees it, in the order plugins are
listed; the first `Event` or `Drop` decides what Discord gets.

[Discord's Gateway documentation](https://discord.com/developers/docs/events/gateway-events)
describes the events. User accounts get a few more than bots
(`SESSIONS_REPLACE`, `RELATIONSHIP_*`); `ASHCORD_PROBE=gateway` logs the key
names of everything that comes in, so you can see their shape without
logging what anyone wrote.

### Messages you send

`on_send` handlers get the message body as a JSON object and return whether
they changed it. `content(body)` gives the text, and
`outside_code(text, f)` applies `f` to everything but code blocks and inline
code, which people expect to arrive as they typed it. `map_links` in
`crate::outgoing` finds the links in a piece of text.

### People

`crate::people` follows READY and the relationship, guild and channel events
for every plugin: `people::is_me(id)` (any account signed in to this client),
`people::name(id)`, `people::is_blocked(id)`, and `people::get()` for the
rest (friends, ignored users, server and group names, sessions).

### Showing things

- `show_toast(Toast::info(title, body))` shows a notification in Discord's
  window. It never blocks the thread it's called on.
- `copy(what, text)` puts text on the clipboard and says so in a toast.
- `crate::shell::open(url)` opens a web link in the browser.
- `crate::http::get_async(url, done)` fetches a public HTTPS page (a
  translator, Discord's file CDN) on a thread of its own, through Windows'
  WinHTTP. Answers are capped at 1 MiB; `get_large_async(url, limit, done)`
  takes a larger cap (up to 32 MiB) for a whole public list. Never point
  either at Discord's API.
- `crate::messages::track()` then `messages::get(id)` give a message's JSON,
  for messages that arrived while Discord was running.

## Rules

- **Be quick.** Handlers run on Discord's networking and UI threads. Parse,
  decide, return. Anything slow goes to a thread of its own.
- **Never log what people wrote**, their names, or message contents: log
  IDs, counts and event names, at `debug`.
- **Never make requests with the user's account.** No Discord API calls of
  your own, no self-bots, no automation. A plugin reacts to what Discord
  already received or is already sending.
- **Nothing that unlocks paid features** or fakes progress (no fake Nitro,
  no quest completion).
- Off by default, and a stable kebab-case `id`: people can turn it off by id
  with `disabled_patches`.
- Unit-test the logic: keep the parsing and deciding in plain functions that
  take values, and leave the handler as a thin wrapper. Every plugin in
  `crates/mods/src/` does this.

## When the API isn't enough

Changing how Discord draws something, or reaching data it fetches over REST,
needs a new hook in Discord's code. That's a bigger job:
[docs/patches.md](patches.md) shows how signatures and hooks work. If you
have an idea that needs one, [open a mod
request](https://github.com/Diego-VP20/Ashcord/issues/new?template=mod_request.yml)
and say what you'd build on it.
