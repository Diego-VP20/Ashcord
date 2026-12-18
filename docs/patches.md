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
  protection, runs the closure and restores it.
- Code: `ashcord_patch::hook::Hook::install(target, detour)` installs an inline
  hook and gives you a trampoline to call the original. Install hooks from
  `apply` (inside `DllMain`), when no other thread runs the client's code.

Prefer data patches. Discord's crash reports compare code in memory with the
file on disk, and data patches don't show up there.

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
