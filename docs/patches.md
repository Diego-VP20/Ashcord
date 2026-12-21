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
- One decision in Discord's code (take a branch always or never, load a
  different constant): `crate::code` plans the edit and `crate::data::apply`
  writes it. Each planner checks the instruction is what it expects, so a
  signature that lands somewhere new fails instead of breaking Discord:

  ```rust
  fn plan(image: &Image<'_>, hit: u32) -> Result<Rewrite, String> {
      code::always_jump(image, hit + JAE) // or never_jump, or replace(at, from, to)
  }

  fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
      let rewrite = plan(ctx.image, ctx.addresses["folder-open-test"].rva)?;
      data::apply(ctx.image, &[rewrite])?;
      Ok(Applied::Done("folders show their icon".into()))
  }
  ```

  `code::hit` resolves a signature for `verify`, and `code::call_target`,
  `jump_target` and `rip_target` read where an instruction points, to check
  you have the right spot. `plain_folder_icon.rs` is a complete example.
- Code: `ashcord_patch::hook::Hook::install(target, detour)` installs an inline
  hook and gives you a trampoline to call the original. Install hooks from
  `apply` (inside `DllMain`), when no other thread runs the client's code.

Prefer data patches and import hooks. Discord's crash reports compare code in
memory with the file on disk, and neither of those changes code. Inline hooks
are limited to builds they were checked against (`HOOK_BUILDS`).

## Gateway events and sent messages

Most mods don't need a patch of their own: they build on two hooks Ashcord
already has, one on every Gateway event Discord receives (`crate::gateway`)
and one on each message you send (`crate::outgoing`). Write those as plugins
with the plugin API; [docs/plugins.md](plugins.md) shows how. The hooks are
installed only when a plugin that's on registers a handler for them.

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
