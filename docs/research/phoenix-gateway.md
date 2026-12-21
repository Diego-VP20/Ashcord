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
