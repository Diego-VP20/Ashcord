# Feature matrix

Every [Vencord plugin](https://vencord.dev/plugins/) and the extras other
Phoenix mods ship, and where each stands in Ashcord. Checked against
Vencord's list of 23 November 2026 and Discord Stable 2.0.101989.

Ashcord changes Discord from inside its own process and never touches its
network traffic, so how a plugin can be built depends on where its data is:

- **Gateway, sent messages, opened links, menus**: Ashcord already hooks
  these, and a plugin on them is one short file (see
  [plugins.md](plugins.md)).
- **REST**: data Discord fetches by request (profiles, message history).
  Needs a hook on Discord's REST responses, which doesn't exist yet.
- **UI**: anything that changes how Discord draws a screen needs a hook in
  Discord's own drawing code, found and tested for each one.

## In Ashcord

| Plugin | Notes |
|---|---|
| AlwaysSilent | Every message is sent as `@silent`. Vencord's SilentMessageToggle as a setting; Phoenix has `@silent` built in for single messages. |
| AlwaysTrust | Masked web links; links to other apps (`steam://`) still ask. Off by default. |
| AnonymiseFileNames | |
| AntiRickroll | |
| BetterSessions | As **NewLoginAlert**: a notification when your account signs in somewhere new. |
| BlockKeywords | |
| CallTimer | A notification with the call's length when you leave; no live timer yet (UI). |
| ClearURLs | Links you open and, optionally, links you send. |
| ClientTheme | Plus full themes over ~750 colour tokens. |
| CopyEmojiMarkdown | From a message's menu, for the custom emojis in it. |
| CopyFileContents | Messages that arrived while Discord was running. |
| CopyUserURLs | Plus "Copy Mention". |
| CustomCommands | As **MessageTags**: saved texts sent by name. Slash commands need UI. |
| CustomIdle | |
| DisableCallIdle | Calls you're alone in. Servers' own AFK moves still happen. |
| CustomRPC | |
| FixEmbeds | X, TikTok, Reddit, Bluesky and your own sites. |
| FriendsSince | From a friend's menu. |
| iLoveSpam | Live and loaded messages, and friend requests. |
| IgnoreCalls | |
| KeywordNotify | |
| MessageLatency | A notification when your own message was slow; markers on others' messages need UI. |
| MessageLogger | Live messages and, by default, ones loaded from history; in memory. A message edited before it was loaded keeps only its current text. |
| NoBlockedMessages | Live and loaded messages, without the "N blocked messages" row. |
| NoF1 | |
| NoReplyMention | |
| NoSystemBadge | |
| NoTrack | |
| MusicRichPresence | Last.fm, through Discord's Rich Presence pipe. Needs your own application ID and Last.fm API key. |
| MutualGroupDMs | From a user's menu, as a list; not in the profile yet (UI). |
| OnePingPerDM | |
| OpenInApp | Spotify, Steam, Epic, Tidal, Deezer. |
| PlatformIndicators | As "Online On" in a user's menu; icons next to names need UI. |
| RelationshipNotifier | |
| ReplaceGoogleSearch | |
| ReverseImageSearch | Google Lens, Bing, Yandex, TinEye. |
| ReviewDB | Read only, as "View Reviews" in a user's menu. Writing reviews needs a ReviewDB login. |
| SecretRingToneEnabler | A two-byte patch on the ringtone roll, so seasonal ringtones still play. |
| SendTimestamps | `<t:18:30>` syntax; a picker needs UI. |
| ServerInfo | From a server's menu: created, joined, members, boosts and people in voice. Phoenix's READY doesn't name servers, so owner and roles need more. |
| SilentTyping | |
| SpoilerMode | |
| SpotifyShareCommands | `;track`, `;album`, `;artist`. |
| TextReplace | |
| Timezones | "Local Time" in a user's menu, from your own list or, opt-in, TimezoneDB, so it covers the TimezoneDB plugin too. A clock next to messages needs UI. |
| DontRoundMyTimestamps | Relative timestamps (`<t:…:R>`) round down: the six `f64::round` calls in the formatter go to `floor`. |
| AlwaysExpandRoles | Profile popouts lay out every role and get no "View N more" button: two reads of the popout's `expanded` byte become constants. The full profile already shows them all. |
| ShowAllMessageButtons | A message's hover bar always shows the Shift row (Copy ID, Copy Link, Mark Unread, Bookmark, Pin, Reply and, where allowed, Delete): the props builder builds its compact row as expanded too. Each button keeps its permission check. |
| CtrlEnterSend | Enter starts a new line and Ctrl+Enter sends, in every message box. Phoenix already sends on Ctrl+Enter; the patch skips binding plain Enter to send, so the rich text editor's own Enter (a new line) takes it. Autocomplete keeps its Enter. |
| NoMosaic | A message's images go one under another at their own shape instead of a cropped grid: a hook on the mosaic layout asks Discord's own one-image layout once per image and joins the rows, in memory from Discord's heap. Falls back to the grid if a one-image layout ever looks different. |
| AlwaysAnimate | Animated avatars, banners, server icons and emojis always play: the CDN address builder always takes its `&animated=true` branch. |
| FixImagesQuality | Attachments and embedded images load at their original size: the media address builder never asks the proxy for a `width=&height=` copy. |
| PlainFolderIcon | Closed server folders show the folder icon: the server list always takes its "fully open" icon branch. |
| NoPendingCount | No counts on Friends and Message Requests in the DM list (each a setting): their entry builders keep a count of 0. |
| NoProfileThemes | Profiles show Discord's own colours: the profile decoder never matches the `theme_colors` field, so it's ignored like an unknown one. |
| NoTypingAnimation | The "is typing" dots stand still: where the chat, avatar status and call chat button ask for the animation's progress, they get none and draw the dots at rest. |
| MoreQuickReactions | The hover bar offers your N most used emojis (a setting) instead of three: the 3 in Discord's `take(3)` and in its "top up with defaults" test become N. |
| SuperReactionTweaks | How many super reaction animations play at once on a message (a setting, or no limit). Discord's "at most five" test changes. Not yet: super reacting by default. |
| FixSpotifyEmbeds | Spotify embeds play at a share of their volume (a setting). Ashcord adds a script to the one Discord gives its web views; it scales media volume on `open.spotify.com` only. |
| CharacterCounter | The message and edit boxes show the characters left as soon as you type: Discord's own counter, whose threshold changes from a tenth of the limit to the limit. |
| NoServerEmojis | The `:` and `+:` autocomplete suggest only standard emojis: the loop over server emojis exits at once. The picker is unchanged. |
| NoMaskedUrlPaste | Pasting a link over selected text replaces it, instead of making `[text](link)`: paste skips Discord's paste transform. |
| BetterFolders | Opening a server folder closes the others. Not yet: folders in a second column, closing folders on Home. |
| BetterRoleDot | With "role colours next to names" chosen in Accessibility, names are coloured too. |
| BetterSettings | Settings and other full-window layers open without zooming, as with Reduced Motion but for layers only. Not yet: a menu on the settings cog. |
| NoAccidentalCalls | DMs and group DMs have no call buttons in their header. From PhoeCord's list; not a Vencord plugin. |
| HideComposerButtons | Hide the gift, GIF, sticker or apps button from the message box: their registration is skipped. From PhoeCord's list. |
| MutedServersActivityBadge | Muted servers still show their activity badge (a stream, an event): the badge builder's "muted, leave it empty" test is dropped. Unread dots stay muted. |
| UnlockedAvatarZoom | The "Image scale" slider in the avatar and banner crop goes past 2x (a setting, up to 20x): the slider's range is one immediate. |
| OverrideForumDefaults | Forums open with the layout and sort you choose; the forum view's two default getters return it. Your picks in a forum still win. |
| TypingTweaks | With four or more typing, the line names two and counts the rest ("A, B and 3 others are typing"), through Discord's three-name template. |
| IrcColors | Names in chat get a colour made from the user's ID; role colours stay unless overridden (a setting). Lightness is a setting. |
| ImageZoom | In the image viewer the plain wheel zooms and Ctrl+wheel scrolls: the handler's Ctrl test is turned round. A most zoom of 4x to 16x: the viewer's two reads of its 2.5 point at another read-only float. Not yet: the click zoom level, a lens. |
| BetterUploadButton | Clicking "+" opens the file picker, Shift-click the menu; a second click within 0.7 s is ignored, so a double click opens one picker. Not yet: right-click for the menu. |
| JumpToTop | Discord's own "Jump To Top" (from the thread menu), built with Discord's constructor and added to the message menu. Not yet: a button in the channel header. |
| HideMedia | "Hide or Show Media" in the message menu: the media list builder hands back nothing for hidden messages, so their images, videos and embed pictures go. File cards and embed text stay. Not yet: remembering across restarts, a hover button. |
| SpotifyKeepPlaying | Discord's 30-second auto pause returns at once. Nothing is sent to Spotify. From PhoeCord's SpotifyTweaks (the in-scope part). |
| HideNitroClutter | The Nitro Home, Shop and Quests rows are never registered with the DM list (their `call push` is a `nop`), each on its own switch. From PhoeCord's list. Not yet: the quest card, Nitro upsell banners. |
| ShowHiddenThings | The timeout icon by a timed-out member's name shows for everyone: the timeout-end lookup ignores its "may moderate" answer. It feeds only display code, so no moderator action opens up. Not yet: paused invites, the end time in the tooltip. Hidden channels and the rest that work around permissions won't be built. |
| DirectFileDownload | Each Save dialog Discord creates is wrapped in a proxy that answers at once with a free name in Downloads (or a chosen folder); Shift shows the real dialog. Through a shared `CoCreateInstance` import hook (`com.rs`), so no Discord code changes. |
| FixCodeblockGap | The markdown spacing table's 6 px before a code block becomes 0, found by walking its jump table. From PhoeCord's list. Not yet: the 8 px below in compact mode. |
| RevealAllSpoilers | "Reveal All Spoilers" in the message menu: the media cells' "is it revealed?" check answers yes for that message's spoilers (not for sensitive-content covers). Not yet: Ctrl+click on a spoiler, text spoilers. |
| ImageFilename | Image attachments get their file name as alt text, on messages as they arrive and as they load from history, so Phoenix's own ALT button shows it. Not yet: a hover tooltip, link-embed images. |
| oneko | Oneko: the overlay draws an original ember cat from shapes (no sprite sheet) on its background layer, so it never takes the mouse. It runs ten steps a second while it chases and wakes the overlay twice a second once asleep. |
| BlurNSFW | Covers images and videos in NSFW channels (and threads under them) with Discord's own spoiler cover: a hook on the channel draw settings sets their "all attachments are spoilers" byte, read from the channel Discord already looked up. Not yet: a blur amount. |
| NoOnboardingDelay | Onboarding's welcome screen moves on without Discord's three-second wait (a setting, 0 to 3 s). |
| ColorSighted | Statuses are plain coloured dots: idle, do not disturb, offline and streaming take online's shape in both the animated and the static indicator. The mobile phone stays. |
| BetterGifPicker | The GIF picker opens on Favorites: its first page byte starts at 4 instead of 0. |
| GifPaste | Clicking a GIF puts its link in the message box; Shift-click sends. Discord does this on Shift-click, so the test is turned round. |
| StickerPaste | Picking a sticker adds it to the message instead of sending it; Discord only did that when the box had text. |
| LoadingQuotes | Your own lines (or a few of Ashcord's) on the "Connecting" screen instead of Discord's tips, optionally mixed with them. |
| USRBG | "Open USRBG Banner" in a user's menu, opened in your browser. Ashcord downloads the whole list (about 6 MB) on first use and hourly after, so USRBG never learns whose banner you open. Banners in profiles need UI. |
| GlobalBadges | "View Badges" in a user's menu lists the badges 17 other client mods give them, from Equicord's GlobalBadges list (which includes Vencord's). The whole list (about 2 MB) is downloaded, so the service never learns whose badges you look at. Icons next to names need UI. |
| Dearrow | "DeArrow Titles" in a message's menu shows the community titles for its YouTube links; only the video IDs go to DeArrow, when you use it. Replacing titles in embeds needs UI. |
| Translate | Messages that arrived while Discord was running; result in a notification and on the clipboard. |
| Unindent | |
| UserVoiceShow | "Find in Voice" in a user's menu; an icon in member lists needs UI. |
| VcNarrator | As **VoiceNotify**: notifications, not speech yet. |
| ViewIcons | Avatars, from a user's menu. Banners need REST. |
| ViewRaw | Messages that arrived while Discord was running. |
| VoiceDownload | |
| VolumeBooster | User volume to 400%. Stream volume isn't checked yet. |

Ashcord's own: GhostPing, ReactionNotify, OnlineNotify, NoBlockedTyping,
themes, the update pause, keep-on-restart and the unknown-build safety net.

## Planned: needs a REST hook

FakeProfileThemes, GifProviderSwitcher, ImplicitRelationships and
ShowConnections.

## Planned: needs a third-party service

Decor: avatar decorations are drawn in Discord's own avatar code, so it
needs a UI hook. Like the other third-party plugins it will say what it
sends and stay off by default.

## Planned: needs a UI hook

AccountPanelServerProfile, AddAttachments, BetterRoleContext, BetterSearch,
BetterYouTubeEmbeds, BiggerStreamPreview, ExpressionManager,
FavoriteEmojiFirst, ForceOwnerCrown, FullSearchContext, GreetStickerPicker,
ImageLink, MemberCount, MentionAvatars, MessageClickActions,
NoUnblockToJump, PermissionsViewer, PictureInPicture, PreviewMessage,
QuickMention, QuickReply, RadialStatus, ReplyTimestamp,
RoleColorEverywhere, ServerListIndicators, ShikiCodeblocks, ShowMeYourName,
ShowTimeoutDuration, SortFriendRequests, SpotifyControls,
StreamerModeOnStream, TypingIndicator, UserMessagesPronouns,
VoiceChatDoubleClick, VoiceMessages.

Each needs Discord's drawing code for that screen found by signature and
tried in a running client, so they come a few at a time, most-wanted first.

## Planned: from PhoeCord's list

Not Vencord plugins, but PhoeCord has them: SendAndForget (stay in the
channel after forwarding), InstantScreenshare, StreamCodecSelector,
ShowVoiceInMutedServers, the quest card and Nitro upsell
banners, BetterActivities, GifNames, ShowHiddenThings' paused-invites badge and
ChannelTabs.

## Won't build

| Plugin | Why |
|---|---|
| FakeNitro, SpotifyCrack, TrustMeBro | Unlock paid features or bypass checks. |
| QuestMaster | Fakes quest progress. |
| Experiments, localDevBadges | Pretend the account is staff. |
| PermissionFreeWill, ShowHiddenChannels | Work around permissions. |
| FakeDeafen, SilentDelete | Mislead other people. |
| YoutubeAdblock | Against YouTube's terms. |
| FollowUser, VoiceChatUtilities, rmcord, AutoDNDWhilePlaying | Automate the account. |
| FriendInvites, GameActivityToggle, MessageLinkEmbeds, NewGuildSettings, PauseInvitesForever, ReadAllNotificationsButton, UnsuppressEmbeds, ValidReply, ValidUser, WhoReacted (the reactor lists) | Send requests to Discord's API with your account. Ashcord only reacts to what Discord already does. |

## Already in Phoenix

Phoenix does these itself, so there is nothing to build:

- PinDMs: right-click a DM, then Pin. Pins sync with your account and pinned DMs sort first.
- WebScreenShare: Go Live already offers resolution, frame rate, a quality preset and system audio. The higher tiers need Nitro.
- BetterGifAltText: Phoenix labels GIFs for screen readers from the file name, skipping ids and provider names.
- NoAnimations (PhoeCord): Accessibility, Reduced Motion.

## Not applicable

Web or Electron only, or Vencord's own internals, with nothing to port to a
native client: ConsoleJanitor, ConsoleShortcuts, CrashHandler, DevCompanion,
DisableDeepLinks, F8Break, KeepCurrentChannel, NoDevtoolsWarning,
NoMiddleClickPaste, ReactErrorDecoder, Settings, StartupTimings,
SupportHelper, ThemeAttributes, VencordToolbox (Ashcord has its command
palette), VesktopPatches, WebContextMenus, WebKeybinds, WebPWA,
WebRichPresence, WebScreenShareFixes, XSOverlay.
