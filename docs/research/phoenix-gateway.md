# Phoenix: Gateway events and sent messages

What I found while building the Gateway and sent-message hooks, on Stable
2.0.101989 (addresses are RVAs). Canary 2.0.102044 has the same shapes at other
addresses; `ashcord-check` finds both.

## Networking at a glance

Phoenix is all Rust: rustls for TLS, hyper/reqwest for REST, tungstenite for the
Gateway WebSocket, with zlib-stream or zstd compression. The client's crates are
`libdiscord/crates/{gateway,http,ws,net-seam,api,client}`. Everything crosses
the process boundary encrypted, so I hook where Discord has already decrypted
and decompressed it, inside its own process. Nothing is proxied and no
certificate is involved.

## The frame parser

`fn 0xf19a5f0(out, text, len) -> out` receives every incoming Gateway frame as
JSON text, once Discord has decompressed it:

- It checks the text is UTF-8 (`fn 0xbaa85d0`).
- READY takes a fast path (`fn 0xf19a240`); everything else goes through
  serde's `from_slice` for the raw frame (`fn 0xf1832d0`), whose field visitor
  knows `op`, `d`, `s`, `t`, `id`.
- The parsed frame borrows from the text, so replaced text has to stay alive
  until the client is done with it. Ashcord keeps the last 4096 it replaced.

The signature is the READY fast path's `mov byte [rax+4],'Y'; mov dword
[rax],'READ'` followed by `mov [rsi],r14; mov rdx,[rbp+…]`, which no other
function that writes "READY" has, then the function's start. Its prologue
(`push rbp; push r15; … sub rsp, imm32`) relocates cleanly for an inline hook.

What I checked live:

- The client accepts a frame re-emitted with the same `d`, and a changed one.
- A dropped event can't simply vanish, since its sequence number matters.
  Renamed to an event the client doesn't know (`t: "ASHCORD_DROPPED"`, same
  `s`, `d: {}`), it's ignored without a reconnect.
- Two READYs arrive at startup on different threads: Phoenix can be signed in
  to more than one account, each with its own connection.

### Shapes (keys only)

- READY: `user`, `users[]` (`id`, `username`, `global_name`, …),
  `relationships[]` (`id`, `user_id`, `type`, `nickname`, `since`,
  `is_spam_request`, `user_ignored`), `guilds[]` (lazy: no names),
  `private_channels[]`, `sessions[]` (`session_id`, `client_info`, `status`),
  `session_id`, `read_state`, `merged_members`.
- READY_SUPPLEMENTAL: `merged_presences.friends[]` (`user_id`, `status`, …).
- SESSIONS_REPLACE: the list of sessions, each with `session_id`,
  `client_info: {client, os, version}`, `status`, `activities`.
- PRESENCE_UPDATE: `user.id`, `status`, `client_status`, `activities`, and
  `guild_id` when it's a server presence rather than a friend's.
- MESSAGE_REACTION_ADD carries `message_author_id`, so a mod knows whose
  message was reacted to without a lookup.

## The sent-message body

Discord turns a message you send into JSON with one serializer,
`fn 0xd54b22c(this, serializer) -> error`, the only function that writes the
fields `mobile_network_type`, `enforce_nonce`, `tts`, `message_reference`,
`allowed_mentions`, …. Its only caller (`fn 0xd539ccd`) is
`serde_json::to_vec`: it starts a `Vec<u8>` with room for 128 bytes and points
the serializer at it.

- The `Vec` is laid out `{cap, ptr, len}`.
- Every write goes through `write_all(vec, ptr, len)` (`fn 0xda5abac`), which
  reserves with Discord's allocator, copies and bumps `len`.

So the hook calls the original, reads what it appended, lets mods change it,
and if any did, sets `len` back and writes the new body with Discord's own
`write_all`. The buffer never leaves Discord's allocator.

The signature is the serializer's first lines (`mov rcx,[rdx]; lea rdx,"{";
mov r8d,1; call write_all; …; lea rdx,"mobile_network_type…"; mov r8d,19`),
unique on Stable and Canary. The same lines give `write_all`.

## REST responses (not hooked yet)

What I know so far, from Stable 2.0.101989. No mod reads REST responses
yet; this is where the search stands.

- **Capture (`capture.rs`)** records request and response bodies for DevTools
  (`fn 0x1031beb2` stores a finished record). It's off unless DevTools is
  open, so it never ran in a live trace.
- **The request log (`request_log`)** runs once per finished request:
  `fn 0x102f9c44(url_ptr, url_len, status, size_known, size)`. Its only
  caller is the request state machine (`fn 0x102e8064`, call at
  `0x102e8b50`). The URL comes from the request object (`+0x340`, `+0x348`),
  the status from the response (`+0x68`). `fn 0x11da7f77` gives the size:
  it calls `size_hint` on the response body, a `dyn Body` at `+0x70`/`+0x78`,
  and says whether the hint is exact.
- **The body** is still a stream at that point. The common body type
  (vtable `0x1aa13f50`) has `poll_frame` at `0x1344dd30`; a result probe
  showed it returns data frames as `Bytes` chunks of up to 4096 bytes (tag
  `-1`), then end of stream (`-3`). The chunks don't say which request
  they belong to.

- **Who reads the body:** a trace of `poll_frame` (stack scan widened to 1024
  slots) shows only layers: a timeout wrapper (`fn 0x10301750`, which also
  finishes the capture handle), a byte counter (`fn 0x103436e0`) and tokio's
  task polling (`fn 0xd4f7594`). None of them knows the request.

So the request log is a clean place to see route, status and size, but not
the body. Reading bodies means hooking the JSON decode for each response type
(`serde_json::from_slice::<T>` is monomorphized per type), found from that
type's field names; the transport has nothing shared to hook.
The call site is a signature that's unique on Stable and Canary:
`4C 8B B8 ?? ?? ?? ?? 4C 8B A0 ?? ?? ?? ?? 48 8D 8D ?? ?? ?? ?? 66 44 8B 69 68 E8`.

A response field can also be dropped without reading bodies at all: serde's
derived field matchers compare each name against inline constants (`mov rcx,
"theme_co"; xor rcx, [rdx]; ...; je field`), so skipping a field's `je` makes
the decoder ignore it like an unknown field. NoProfileThemes does this for
the profile's `theme_colors` (matcher at `0x10f78d0a`; a miss lands on field
`0x0E`, serde's "ignore").

The probes that got here: `ASHCORD_TRACE=rva:offset` logs the vtable behind
a `dyn` field of the first argument, and `ASHCORD_TRACE_OUT=rva:qwords` logs
the shape of a function's results. Neither logs any data.
