# Research: leads for plugins not built yet

Static findings on Stable 2.0.101989 (RVAs), each checked against Canary
2.0.102044 by signature unless noted. Nothing here is confirmed in a running
client; "live" says what a trace must show first. Built plugins explain
their own patches in their modules.

## Hooks designed, ready to write

- **FavoriteEmojiFirst.** Emoji autocomplete sorts its candidates with
  `fn 0xe873b1b(vec, limit)`; the comparator is `fn 0xe8799e0` (score at
  `+0x18` descending, then name). Candidates are 0x50 bytes: name, score,
  kind at `+0x20` (0/1 custom, 2 standard), item at `+0x28`. Favourites aren't
  among them; the frecency maps sit near `[state+0x7DB8]`. Hook the
  comparator to order favourites first, once the favourites list is found.
- **ImplicitRelationships.** Both the affinities fetch and its disk cache
  store through `fn 0xcd8a000(store, &Vec<UserAffinity>)`; the user id is at
  `+0` of each entry (0x30 bytes on Stable, 0x38 on Canary). Read-only hook;
  Vencord's extra user lookups are out of scope.
- **Profiles (UserMessagesPronouns, ShowConnections).** Discord's profile
  response is decoded by `fn 0x10f7565a` (`serde_json::from_str`; `rcx` out,
  `rdx` reader). A detour can copy the JSON and record pronouns and
  `connected_accounts`. Pronouns would go next to the name built by
  `fn 0x7e62762` ("message-styled-name").
- **BlurNSFW.** The message draw settings from `fn 0xdb6aff8` have a byte at
  `+0x57` that treats every attachment as a spoiler. Set it for NSFW
  channels (the gateway's `nsfw` field) to get Discord's own spoiler cover.
- **HideMedia.** `fn 0xf3fc7f9` builds a message's media list; return it
  empty for hidden messages. Live: the message id at `+0x1E8`, and whether
  the row redraws at once.
- **ReplyTimestamp.** The reply line is `fn 0x7dc7053`, called twice from
  `fn 0x7dcd8eb`. Redirect both calls, then append a time built with the
  "(edited)" marker `fn 0x8174eea` through `.child` (`fn 0xa0055ad`). Live:
  the replied-to id at props `+0x18`.
- **JumpToTop.** Phoenix's thread menu already has "Jump To Top", built by
  `fn 0x3c37946(out, &label, 0, _, channel_id)`; its click ends in the chat
  pane's jump to message 0. A channel menu item can reuse the constructor.
  It acts on the open channel only.
- **FixSpotifyEmbeds' neighbour, DirectFileDownload.** Saves go through the
  Windows Save dialog (`IFileSaveDialog` from `ole32!CoCreateInstance`, in
  `fn 0x961aa1e` and gpui's `fn 0xee50380`). An import hook can hand back a
  dialog that saves to Downloads without asking. Hold Shift to choose.
- **SpotifyControls.** Now playing comes from the gateway activity Ashcord
  already reads. Controls would need the Spotify token Phoenix fetches
  itself (poll function `0xd61cec0`) and calls to Spotify's API, with
  Premium.
- **PermissionsViewer, BetterRoleContext.** Discord's permission code:
  server `fn 0xbe9ece0`, overwrites `fn 0xbe9f2f0`, channel with timeouts
  `fn 0xbe9ef80`, role in channel `fn 0xbe9f4b0`. Role permissions are at
  `+0x28`. Read state inside a hook on `fn 0xccf4bf0` (51 callers), where
  it's known to be valid.
- **Decor.** Hook `fn 0xcc77aa0` (a user's collectibles; tag 2 is "none") to
  add a `decor_` asset, and `fn 0xf3d6c5c` (the decoration URL builder) to
  point it at Decor. Unlike USRBG this tells Decor whose profiles you open.
- **TypingTweaks.** The typing text is built by `fn 0xf484e30(out, names,
  count, ..)`: one to three typers are named, four or more are "Several
  people". A hook can pass the first two names and "N others" as a third,
  so Discord's three-name template reads "A, B and N others".
- **BetterUploadButton.** Every click on "+" goes to `fn 0x6174b20(pane,
  mode, ..)`: mode 2 opens the file picker, anything else the attach menu.
  `always_jump` at `0x6174b73` makes a click open the picker but loses the
  menu; a hook can keep the menu on Shift-click.
- **OverrideForumDefaults.** A forum's default sort is `fn 0xcd919f0` (0
  recent activity, 1 created) and layout `fn 0xcd90610` (1 list, 2
  gallery); same-length edits can return chosen values. A forum you set
  yourself keeps your choice.
- **FakeProfileThemes.** The final profile struct (`fn 0x10f9a782`) has the
  bio at `+0x58` and theme colours at `+0xE0`. Live: whether Phoenix draws a
  theme on a profile without Nitro; if not, it stops there.
- **GreetStickerPicker.** Every greeting goes through `fn 0xd663f4a`
  (`POST /channels/{id}/greet`) with the sticker id in `r8`. Unknown
  whether Discord accepts other stickers there.
- **GifProviderSwitcher.** Phoenix's GIF requests send no `provider`; a
  redirect in each of three request builders could add one. It changes a
  request Discord makes, so I've held it.
- **Message history (MessageLogger, NoBlockedMessages, iLoveSpam).** Every
  message parsed from JSON outside the gateway goes through
  `fn 0xc043af0(out, text, len)`, which the REST page decoder `fn 0xd59868e`
  calls once per message and then frees the text. Hooking it lets the
  logger remember fetched history. Collapsed blocked, ignored and spam groups
  come from `fn 0xf831060`, called by the chat list at `0x5fd69b3`; a
  redirect there can drop a group (kind 1 blocked, 2 ignored, 3 spam).

## Needs a live trace

- **IrcColors, ShowMeYourName.** See "Name colours" in `phoenix-ui.md`.
  Live: the id at props `+0x200` and colour at `+0x240` in a server
  channel. ShowMeYourName also needs the username, which the props lack.
- **ForceOwnerCrown.** See "Owner crown" in `phoenix-ui.md`.
- **VoiceChatDoubleClick.** Channel list clicks arrive as `ChannelListMsg`
  in `fn 0x3d063c0` without the mouse event; log `[rdx]` and `[rdx+8]` while
  clicking a voice and a text channel to find the join.
- **MessageClickActions.** Edit and Reply funnel into
  `fn 0x5f29f58(ctx, action, msg_id, flag)` (0 reply, 1 edit). The row has no
  double click handler, and the `ChatPaneView` handle is the hard part.
- **NoUnblockToJump.** The refusal happens in an async task before the
  dialog; trace `fn 0xa109e06` and `fn 0xaec5f00`.
- **SortFriendRequests.** The pending list's sort has no strings to find it
  by; first see whether it already sorts by date.
- **StreamerModeOnStream.** Streamer mode flags are at `+0xB8` of
  `fn 0xb6d8f80`'s settings (local, `desktop.streamer_mode`); the function
  that changes them safely isn't found. Your own `self_stream` comes in
  `VOICE_STATE_UPDATE`.
- **ImageZoom.** The viewer zooms on its own (click, Ctrl+wheel, 2.5x or
  the image's size). Plain wheel to zoom: `74`→`75` at `0x5470a68`. A higher
  most zoom: repoint two operands in `fn 0xf3eef9b` at another constant.
- **MemberCount.** `GUILD_MEMBER_LIST_UPDATE` carries `member_count` and
  `online_count`; the native spot is the optional "member-list-heading" in
  `fn 0xddef36e`.
- **MentionAvatars.** User mentions are built in `fn 0x1011eaee` (kind 4);
  `fn 0x100fb099` attaches the click handler. An avatar element's
  constructor is still unknown.
- **RadialStatus.** `fn 0xb2485b0` computes the status indicator's 25 floats
  (cutout, dot, polygon); what each draws needs a trace.
- **VoiceMessages, ShikiCodeblocks.** Both are finished features behind
  client experiments ("2026-09-desktop-voice-message-recording", gate
  `fn 0xc70d110`; "2026-12-syntax-highlighting-2"). Turning them on means
  forcing an experiment, which I haven't decided on.

## Not worth it, or out of scope

- **WhoReacted.** Phoenix loads reactors only for the hover tooltip; the
  rest would need Ashcord to fetch them.
- **ExpressionManager.** Discord's server settings already manage emojis
  and stickers; the rest needs requests Ashcord doesn't make.
- **BiggerStreamPreview.** The profile card is already as wide as its
  popout; an "open preview" item is the better shape.
