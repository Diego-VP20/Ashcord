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
| iLoveSpam | Live messages and friend requests; history needs REST. |
| IgnoreCalls | |
| KeywordNotify | |
| MessageLatency | A notification when your own message was slow; markers on others' messages need UI. |
| MessageLogger | Live messages, in memory. |
| NoBlockedMessages | Live messages; history needs REST. |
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

FakeProfileThemes, GifProviderSwitcher, ImplicitRelationships,
OverrideForumDefaults, ShowConnections, and the history half
of iLoveSpam, NoBlockedMessages and MessageLogger.

## Planned: needs a third-party service

Decor: avatar decorations are drawn in Discord's own avatar code, so it
needs a UI hook. Like the other third-party plugins it will say what it
sends and stay off by default.

## Planned: needs a UI hook

AccountPanelServerProfile, AddAttachments,
BetterFolders, BetterGifAltText, BetterGifPicker,
BetterRoleContext, BetterRoleDot, BetterSearch, BetterSettings,
BetterUploadButton, BetterYouTubeEmbeds, BiggerStreamPreview, BlurNSFW,
CharacterCounter, ColorSighted, ComposerSelect, DirectFileDownload,
ExpressionManager, FavoriteEmojiFirst,
FixSpotifyEmbeds, ForceOwnerCrown, FullSearchContext, GifPaste,
GreetStickerPicker, HideMedia, ImageFilename, ImageLink, ImageZoom,
IrcColors, JumpToTop, MemberCount, MentionAvatars,
MessageClickActions,
MutedServersActivityBadge, NoMaskedUrlPaste,
NoOnboardingDelay, NoServerEmojis,
NoUnblockToJump, oneko, PermissionsViewer, PictureInPicture, PinDMs,
PreviewMessage, QuickMention, QuickReply, RadialStatus, ReplyTimestamp,
RevealAllSpoilers, RoleColorEverywhere, ServerListIndicators, ShikiCodeblocks,
ShowMeYourName, ShowTimeoutDuration, SortFriendRequests, SpotifyControls,
StickerPaste, StreamerModeOnStream, TypingIndicator,
TypingTweaks, UnlockedAvatarZoom, UserMessagesPronouns,
VoiceChatDoubleClick, VoiceMessages, WebScreenShare,
WhoReacted.

Each needs Discord's drawing code for that screen found by signature and
tried in a running client, so they come a few at a time, most-wanted first.

## Won't build

| Plugin | Why |
|---|---|
| FakeNitro, SpotifyCrack, TrustMeBro | Unlock paid features or bypass checks. |
| QuestMaster | Fakes quest progress. |
| Experiments, localDevBadges | Pretend the account is staff. |
| PermissionFreeWill, ShowHiddenChannels | Work around permissions. |
| FakeDeafen, SilentDelete | Mislead other people. |
| FollowUser, VoiceChatUtilities, rmcord, AutoDNDWhilePlaying | Automate the account. |
| FriendInvites, GameActivityToggle, MessageLinkEmbeds, NewGuildSettings, PauseInvitesForever, ReadAllNotificationsButton, UnsuppressEmbeds, ValidReply, ValidUser | Send requests to Discord's API with your account. Ashcord only reacts to what Discord already does. |

## Not applicable

Web or Electron only, or Vencord's own internals, with nothing to port to a
native client: ConsoleJanitor, ConsoleShortcuts, CrashHandler, DevCompanion,
DisableDeepLinks, F8Break, KeepCurrentChannel, NoDevtoolsWarning,
NoMiddleClickPaste, ReactErrorDecoder, Settings, StartupTimings,
SupportHelper, ThemeAttributes, VencordToolbox (Ashcord has its command
palette), VesktopPatches, WebContextMenus, WebKeybinds, WebPWA,
WebRichPresence, WebScreenShareFixes, XSOverlay.
