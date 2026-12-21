# Writing patches

A patch lives in `crates/mods` and has three parts:

- **`PatchInfo`**: an id, a description, the builds it supports, and its
  signatures.
- **`apply`**: runs in `DllMain` inside the client, after the runtime
  signatures have resolved.
- **`verify`** (optional): extra checks that only the pattern checker runs.

```rust
pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "my-patch",
        name: "My patch",
        description: "What it does.",
        support: Support::Builds(&[101652]),
        signatures: &[Signature {
            name: "target-fn",
            find: Find::Code("48 89 5C 24 ?? 57 48 83 EC 20 48 8B F9 E8 ?? ?? ?? ??"),
            count: Count::Unique,
            steps: &[Step::Add(13), Step::Rel32 { offset: 1, insn_len: 5 }],
            runtime: true,
        }],
    },
    verify: None,
    apply,
};
```

Add it to `PATCHES` in `catalogue.rs`.

## Signatures

| `Find`            | Searches |
|-------------------|----------|
| `Code(pattern)`   | IDA-style byte pattern (`48 8B ?? ??`) in executable sections |
| `Data(pattern)`   | byte pattern in read-only data |
| `Literal(bytes)`  | literal bytes in read-only data, e.g. a string |
| `RefTo(bytes)`    | `lea`/`mov r64, [rip+disp32]` instructions that load a literal's address |

`count` is `Unique` (exactly one hit) or `AtLeast(n)` (use the first hit).
Resolve `steps` then move from the hit to the address you need: `Add(n)`,
`Rel32 { offset, insn_len }` to follow a `call`/`jmp`/RIP-relative operand, and
`FunctionStart` to back up to the start of the enclosing function using
`.pdata`.

`runtime: true` signatures are resolved in the client before `apply` runs, and
their addresses are in `ctx.addresses`. `runtime: false` signatures only run in
the checker: use them for assumptions the patch makes without needing an
address. `RefTo` scans all code, which takes a moment, so keep it checker-only.

Panic paths and type names survive in the binary even without a PDB, which
makes string references (`RefTo`, then `FunctionStart`) the most robust way to
find a function.

## Changing memory

- Data: `ashcord_patch::mem::with_writable(addr, len, |bytes| ...)` flips page
  protection, runs the closure and restores it. For strings, use
  `crate::data::plan_literal` and `crate::data::apply`: they keep every
  rewrite the same length and check the bytes before writing.
- Windows functions Discord calls: hook its import address table. Declare a
  `hooks::Slot` and install it from `apply`:

  ```rust
  static LAST_INPUT: Slot = Slot::new("user32.dll", "GetLastInputInfo");

  fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
      LAST_INPUT.install(ctx.image, detour as *const () as usize)?;
      Ok(Applied::Done("hooked".into()))
  }

  unsafe extern "system" fn detour(info: *mut LASTINPUTINFO) -> BOOL {
      let real: GetLastInputInfo = unsafe { std::mem::transmute(LAST_INPUT.original()) };
      unsafe { real(info) }
  }
  ```

  The hook swaps one pointer in Discord's import table. No code is changed,
  and the slot is found by name, so the hook works on every build that still
  imports the function. Give the mod a `verify` that calls
  `hooks::verify_imports`, so `ashcord-check` confirms the imports exist.
  `ashcord-check <exe> --imports` lists all of them. Delay-loaded imports
  can't be hooked this way. Wrap detour logic that could panic in
  `hooks::guard`: a panic must never unwind into Discord.
- Code: `ashcord_patch::hook::Hook::install(target, detour)` installs an inline
  hook and gives you a trampoline to call the original. Install hooks from
  `apply` (inside `DllMain`), when no other thread runs the client's code.

Prefer data patches and import hooks. Discord's crash reports compare code in
memory with the file on disk, and neither of those changes code. Inline hooks
are limited to builds they were checked against (`HOOK_BUILDS`).

## Gateway events and sent messages

Most mods don't need a patch of their own: they build on two hooks Ashcord
already has.

**Gateway events** (`crate::gateway`). Discord parses every frame it receives
from the Gateway in one function; Ashcord hooks it, after Discord has
decrypted and decompressed the frame itself. A mod registers a handler for
the events it cares about and returns a `Verdict`:

```rust
pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "my-mod",
        name: "MyMod",
        description: "…",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[],
    },
    verify: None,
    settings: &[&SETTINGS],
    apply: |ctx| gateway::plugin(ctx, "my_mod", register),
};

fn register(settings: &Settings) {
    gateway::on(&["MESSAGE_DELETE"], |d: &Dispatch| {
        // d.t is the event name, d.d its data as JSON text.
        Verdict::Keep
    });
}
```

- `Verdict::Keep` leaves the event alone, `Data(json)` replaces its data,
  `Event { t, d }` turns it into another event, and `Drop` makes the client
  ignore it. Every handler that asked for an event sees it: `Data` passes
  the new data on to the next one, and the first `Event` or `Drop` decides
  what the client gets.
- `gateway::plugin` turns the mod on only when `[my_mod] enabled` is true and
  never in Discord's helper processes. Add the table to `GATEWAY_MODS` in the
  catalogue so the hook is installed, and list the patch before
  `gateway::PATCH` in `PATCHES`.
- `crate::people` follows READY and relationship events: names, friends,
  blocks, the accounts this client is signed in to (`people::is_me`) and
  their sessions.
- Handlers run on Discord's networking threads: be quick, and never log what
  people wrote. Panics are caught.

**Sent messages** (`crate::outgoing`). Discord turns a message you send into
JSON in one function; Ashcord hooks it and lets mods change the body before it
leaves. Register with `outgoing::on(|body: &mut Map<String, Value>| changed)`
and add the mod to `OUTGOING_MODS`. `outgoing::content` gives the text, and
`outgoing::outside_code` applies a change to everything but code.

Mods read their options with `settings.flag(table, key)`,
`settings.int(…)` and `settings.text(…)`, which fall back to
`DEFAULT_SETTINGS`, so a mod needs no struct in `config.rs`.

## Build support and a new Discord build

1. Run `ashcord-check "<new Discord.exe>"`.
2. Fix any `FAIL` lines: update patterns, or add the new build to a patch's
   `Support::Builds` list once it checks out.
3. When everything passes, add the build number to `KNOWN_BUILDS`.

On a build not in `KNOWN_BUILDS` the loader runs unmodded and warns, unless the
user set `unknown_build = "try"`; then only `Support::AnyBuild` patches run.

## Rules

- Never patch `Discord.exe` on disk.
- A patch must never take the client down: return `Err` and let the runtime
  log it. Panics in `apply` are caught, but don't rely on that.
- Don't commit Discord's binaries, decompiled code or extracted assets. Short
  byte patterns and string literals used for scanning are fine.
