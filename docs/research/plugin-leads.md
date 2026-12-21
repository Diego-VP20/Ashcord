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
  channels to get Discord's own spoiler cover. Phoenix's READY leaves out
  server channels, so the gateway can't say which are NSFW; Discord's own
  channel has `nsfw` at `+0xBE` (its serializer `fn 0x11e35e80`), found
  through the lookup `fn 0xcc552e0` that `fn 0xdb70c26` uses. Live: that
  lookup's arguments, and threads (NSFW through their parent).
- **ReplyTimestamp.** The reply line is `fn 0x7dc7053`, called twice from
  `fn 0x7dcd8eb`. Redirect both calls, then append a time built with the
  "(edited)" marker `fn 0x8174eea` through `.child` (`fn 0xa0055ad`). Live:
  the replied-to id at props `+0x18`.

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
- **FakeProfileThemes.** The final profile struct (`fn 0x10f9a782`) has the
  bio at `+0x58` and theme colours at `+0xE0`. Live: whether Phoenix draws a
  theme on a profile without Nitro; if not, it stops there.
- **GreetStickerPicker.** Every greeting goes through `fn 0xd663f4a`
  (`POST /channels/{id}/greet`) with the sticker id in `r8`. Unknown
  whether Discord accepts other stickers there.
- **GifProviderSwitcher.** Phoenix's GIF requests send no `provider`; a
  redirect in each of three request builders could add one. It changes a
  request Discord makes, so I've held it.

## Needs a live trace

- **ShowMeYourName.** The name is at props `+0x1E0` (see "Name colours" in
  `phoenix-ui.md` and IrcColors); the username isn't in the props.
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
- **ImageZoom, more zoom.** The viewer stops at 2.5x or the image's size;
  repointing two operands in `fn 0xf3eef9b` at another constant raises it.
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

- **RevealAllSpoilers, Ctrl+click.** Built as a menu item. For Vencord's
  Ctrl+click, find the insert into the revealed set at `[cell_props+28h]+0x30`
  that a click on a cover makes, and hook it. Text spoilers aren't mapped.

## From PhoeCord's list

- **FixCodeblockGap, below.** Built for the space above. In compact mode
  `fn 0xfb716bb` gives kinds 0, 3, 4 and 5 8 px after; a hook zeroing `xmm1`
  for kind 4 removes it for code blocks only.
- **SendAndForget.** Nothing in the forward flow (`fn 0x2c51679`, toast
  `fn 0x125aa460`, modal close `fn 0x2c40e60`) navigates. Live: forward a
  message and see whether the channel changes; if not, it's already Phoenix's
  behaviour.
- **InstantScreenshare.** The "Toggle Screen Share" keybind already streams
  the running game without the modal (`fn 0x4b45b70`). Reusing the last
  screen or window means recording the Go Live button's `start_stream_in`
  arguments (`fn 0x4b43dd6`) and replaying them; live: their layout and
  which fields own heap memory.
- **StreamCodecSelector.** Voice & Video only offers OpenH264. Phoenix has
  codec and encoder deny lists (AV1/H265/H264; nvidia-dx11, amd-dx11,
  intel-dx11, wmf-*, libvpx) in a DevTools panel that refuses non-staff, a
  gate not to touch. Instead, hook the media engine's launch-options
  serializer `fn 0x127ea323`: it writes `video_deny_codecs` (options
  `+0x150`) and `video_deny_encoders` (`+0x168`); swap in Ashcord's lists,
  call through, restore. Live: the string format (one optional string, likely
  comma-separated) and whether the serializer runs in Discord's own process.
- **ShowVoiceInMutedServers.** The channel list shows voice users with no
  muted check (`fn 0x3ccae90` → `fn 0x3ce3197`), and collapsed categories
  get a "voice-summary" row (`fn 0x3ccf82f`). What's left is "Hide Muted
  Channels" dropping muted voice channels; that filter isn't found. Live:
  which case hides voice users at all.

- **Quest card.** `QuestBar` is a global set only if absent (`fn 0xcc8528`
  at `0xbb917b`); skipping it may panic a reader. The visibility decision in
  `fn 0xf1b3db` ("quest-bar-visibility") is the safer place to look.
- **BetterActivities.** Member rows show the first activity and a "+N" chip
  (count set in `fn 0x1253a120`, drawn in `fn 0x1252085e`); popouts already
  stack every activity. Icons per kind: redirect that call to read each
  activity's kind, and the quest-icon call `fn 0xdde0285` to add icons. Live:
  the icon IDs for game, music and stream (only quest, 6, is known).
- **ShowHiddenThings, paused invites.** The server list's badge decision is
  at `0x26b3373`; live: whether its selector checks a permission.
- **GifNames.** PhoeCord doesn't say what it does. GIF labels come from
  `fn 0xd0835f0` (file name, else "GIF {index}").

## Not worth it, or out of scope

- **WhoReacted.** Phoenix loads reactors only for the hover tooltip; the
  rest would need Ashcord to fetch them.
- **ExpressionManager.** Discord's server settings already manage emojis
  and stickers; the rest needs requests Ashcord doesn't make.
- **BiggerStreamPreview.** The profile card is already as wide as its
  popout; an "open preview" item is the better shape.
