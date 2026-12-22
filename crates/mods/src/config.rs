//! `settings.toml`.
//!
//! The file is created with commented defaults on first run. A file that
//! doesn't parse is left alone; Ashcord logs why and runs with defaults.
//! Sections missing from an older file take their defaults, so every mod added
//! later starts switched off.

use std::path::Path;

use ashcord_ui::settings::{Field, Kind, Section, page};
use serde::Deserialize;

pub const DEFAULT_SETTINGS: &str = r##"# Ashcord settings. Changes apply the next time Discord starts.
# Tip: right-click Discord's tray icon and pick "Ashcord Settings", or run
# ashcord.exe --settings, to change these in a window instead.

# What to do on a Discord build Ashcord hasn't been checked against:
#   "unmodded"  run Discord without any mods and show a warning (default)
#   "try"       apply the mods that don't depend on the build, after their
#               signatures check out, and show a warning
unknown_build = "unmodded"

# Show the unknown-build warning (once per build).
warn_unknown_build = true

# Patch ids to switch off, e.g. ["theme"].
disabled_patches = []

[ashcord]
# When Discord restarts itself (after an update, for example), load Ashcord
# into the new process too.
keep_on_restart = true
# Add "Ashcord Settings" to the menu of Discord's tray icon.
tray_menu = true

[ui]
# Ashcord's overlay in Discord's window: toasts, panels from mods, and a
# command palette with every mod's commands.
enabled = true
# The command palette's shortcut while Discord is in front. Empty for none.
palette_hotkey = "Ctrl+Shift+P"
# Show a toast when Ashcord has loaded.
startup_toast = true

[updates]
# Pause Discord's updater, so a new build can't replace one that Ashcord
# supports before Ashcord has caught up. Discord shows "Updates are turned off
# for this run" while the pause holds.
pause = false
# The pause lifts by itself after this many days (1 to 7) on the same build.
max_pause_days = 3

[theme]
# A theme file in the themes folder next to this file, or a full path.
# Empty means no theme. See themes/example.toml.
file = ""

[client_theme]
# Tint Discord's backgrounds with one colour. A theme file still wins for the
# colours it sets.
enabled = false
color = "#5865f2"
# How strongly to tint, in percent (1 to 60).
strength = 12

[no_track]
# Stop crash reports and analytics from being sent: Sentry's addresses are
# pointed at a domain that never resolves, and the analytics routes at paths
# that don't exist.
enabled = false

[silent_typing]
# Don't tell other people when you're typing.
enabled = false

[secret_ringtone]
# Calls always ring with Discord's secret ringtone.
enabled = false

[always_trust]
# Masked links open without the "Leaving Discord" warning.
enabled = false

[dearrow]
# "DeArrow Titles" in a message's menu. Sends DeArrow the videos' IDs.
enabled = false

[global_badges]
# "View Badges" in a user's menu. Downloads the whole badge list.
enabled = false
custom = false

[usrbg]
# "Open USRBG Banner" in a user's menu. Downloads USRBG's whole list.
enabled = false

[loading_quotes]
# Your own lines on the loading screen. quotes: separated by |, empty for
# Ashcord's own; keep_tips: Discord's tips about half the time.
enabled = false
quotes = ""
keep_tips = false

[always_expand_roles]
# Profile popouts list every role, with no "View N more".
enabled = false

[show_all_message_buttons]
# The message hover bar always shows the buttons Shift reveals.
enabled = false

[ctrl_enter_send]
# Enter starts a new line; Ctrl+Enter sends.
enabled = false

[no_mosaic]
# Images in a message are shown one under another, not cropped into a grid.
enabled = false

[always_animate]
# Animated avatars, banners, server icons and emojis always play.
enabled = false

[fix_images_quality]
# Images load at their original size instead of a resized copy.
enabled = false

[plain_folder_icon]
# Closed server folders show the folder icon, not tiny server icons.
enabled = false

[no_pending_count]
# No counts on Friends and Message Requests in the DM list. Each can be
# turned off on its own.
enabled = false
friend_requests = true
message_requests = true

[no_profile_themes]
# Profiles show Discord's own colours, not their owner's theme.
enabled = false

[no_typing_animation]
# The "is typing" dots stand still.
enabled = false

[more_quick_reactions]
# More quick reactions in the message hover bar.
enabled = false
count = 5

[super_reaction_tweaks]
# How many super reactions play at once on a message (0 = no limit).
enabled = false
limit = 20

[fix_spotify_embeds]
# Spotify embeds play at this share of their volume, in percent.
enabled = false
volume = 10

[character_counter]
# The message box always shows how many characters are left.
enabled = false

[no_server_emojis]
# Emoji autocomplete suggests only standard emojis.
enabled = false

[no_masked_url_paste]
# Pasting a link over selected text doesn't make a masked link.
enabled = false

[better_folders]
# Opening a server folder closes the others.
enabled = false

[better_role_dot]
# Role dots and coloured names at the same time.
enabled = false

[better_settings]
# Settings opens without zooming in.
enabled = false

[no_accidental_calls]
# No call buttons in DM headers.
enabled = false

[hide_composer_buttons]
# Hide message box buttons you don't use.
enabled = false
gift = true
gif = false
sticker = false
apps = false

[muted_servers_activity_badge]
# Muted servers still show their activity badge.
enabled = false

[unlocked_avatar_zoom]
# How far the avatar and banner crop can zoom (Discord: 2x).
enabled = false
max = 10

[no_onboarding_delay]
# How long onboarding's welcome screen waits (Discord: 3 seconds).
enabled = false
seconds = 0

[color_sighted]
# Statuses as plain coloured dots, without shapes.
enabled = false

[better_gif_picker]
# The GIF picker opens on your favourites.
enabled = false

[gif_paste]
# Clicking a GIF puts its link in the message box; Shift-click sends.
enabled = false

[sticker_paste]
# Picking a sticker adds it to your message instead of sending it.
enabled = false

[override_forum_defaults]
# Forum layout and sort: server, list or gallery; server, activity or created.
enabled = false
layout = "server"
sort = "server"

[typing_tweaks]
# Name two typers and count the rest, instead of "Several people".
enabled = false

[irc_colors]
# Names coloured by user ID. Lightness in percent: about 70 on dark themes.
enabled = false
lightness = 70
over_roles = false

[image_zoom]
# Image viewer tweaks.
enabled = false
# The scroll wheel zooms without Ctrl.
wheel = true
# Most zoom: "native" (2.5x), or "4", "5", "8", "10", "16".
max = "native"

[better_upload_button]
# Clicking "+" opens the file picker; Shift-click opens the menu.
enabled = false

[jump_to_top]
# "Jump To Top" in the message menu. Needs [message_menu] on.
enabled = false

[hide_media]
# "Hide or Show Media" in the message menu. Needs [message_menu] on.
enabled = false

[spotify_keep_playing]
# Talking in voice no longer pauses your Spotify.
enabled = false

[hide_nitro_clutter]
# Hide rows from the top of the DM list.
enabled = false
nitro = true
shop = true
quests = true

[show_hidden_things]
# Show timeout icons to everyone, not only moderators.
enabled = false

[direct_file_download]
# Saves go straight to a folder, without the Save dialog. Hold Shift to choose.
enabled = false
# Empty: your Downloads folder.
folder = ""
# A toast with the file's name and folder.
toast = true

[fix_codeblock_gap]
# No extra space above code blocks in messages.
enabled = false

[reveal_all_spoilers]
# "Reveal All Spoilers" in the message menu. Needs [message_menu] on.
enabled = false

[image_filename]
# An image's file name shows behind its ALT button.
enabled = false
# Keep the sender's alt text after the name.
keep = true

[oneko]
# A cat chases the mouse over Discord's window (needs the overlay).
enabled = false
# Points it runs a step, ten steps a second.
speed = 10
# Its size in points.
size = 32

[blur_nsfw]
# Media in NSFW channels and their threads is covered like a spoiler.
enabled = false

[dont_round_timestamps]
# Relative timestamps round down instead of to the nearest unit.
enabled = false

[disable_call_idle]
# Discord no longer disconnects you from a call you're alone in.
enabled = false

[volume_booster]
# User volume goes up to 400%.
enabled = false

[clear_urls]
# Remove tracking parameters (utm_*, fbclid, si, ...) from links you open.
enabled = false
# Also from links in the messages you send.
sent = false

[search]
# Send "Search with Google" to another search engine: "duckduckgo", "bing",
# "brave", "startpage", "ecosia", "kagi", or any URL with %s for the query.
enabled = false
engine = "duckduckgo"

[open_in_app]
# Open links in their desktop apps instead of the browser, when the app is
# installed.
enabled = false
spotify = true
steam = true
epic = true
tidal = true
deezer = true

[idle]
# Change when Discord sets you to Idle on its own.
enabled = false
# 0 means never go idle automatically; otherwise after this many minutes
# without input.
minutes = 0

[badge]
# Hide the unread badge Discord draws on its icons.
enabled = false
taskbar = true
tray = true

[no_f1]
# Stop F1 from opening Discord's help centre.
enabled = false

[settings_entry]
# Add an Ashcord entry to Discord's own settings, above Log Out.
# Experimental: it changes one instruction in Discord.
enabled = false

[message_menu]
# Let mods add items to the message context menu. Experimental: it changes
# one instruction in Discord.
enabled = false
# Also add an "Ashcord" item that opens the command palette.
ashcord_item = true

[user_menu]
# Let mods add items to the user context menu. Experimental: it changes two
# instructions in Discord.
enabled = false

[channel_menu]
# Let mods add items to the channel list's context menu. Experimental: it
# changes one instruction in Discord.
enabled = false

[server_menu]
# Let mods add items to the server list's context menu. Experimental: it
# changes Discord's code.
enabled = false

[message_logger]
# Keep deleted messages, marked as deleted, and what edited messages said
# before. Only messages seen while Discord was open (with history, also ones
# loaded as you scroll back); nothing leaves this PC.
enabled = false
log_edits = true
history = true
ignore_self = true
ignore_bots = false

[no_blocked_messages]
# Hide new messages from people you blocked entirely, not even "Blocked
# message".
enabled = false
# Also people you ignored.
ignored = false

[relationship_notifier]
# A notification when a friend, a friend request, a server or a group DM goes
# away.
enabled = false
friends = true
requests = true
servers = true
groups = true

[session_alert]
# A notification when your account signs in somewhere new.
enabled = false

[no_reply_mention]
# Replies never ping the person you reply to.
enabled = false

[text_replace]
# Replace text in the messages you send. Rules are "from => to", separated by
# semicolons; whole words, outside code.
enabled = false
rules = ""

[unindent]
# Remove the indentation all lines of a ``` code block share, in messages you
# send.
enabled = false

[voice_notify]
# A notification when someone joins or leaves the voice channel or call you're
# in.
enabled = false
joins = true
leaves = true

[online_notify]
# A notification when a friend comes online. `users`: only these user IDs
# (comma separated); empty means every friend.
enabled = false
users = ""
offline = false

[reaction_notify]
# A notification when someone reacts to one of your messages.
enabled = false

[ghost_ping]
# A notification when someone mentions you and deletes the message.
enabled = false

[no_blocked_typing]
# People you blocked never show as typing.
enabled = false
# Also people you ignored.
ignored = false

[call_timer]
# When you leave a voice channel or call, say how long you were in it.
enabled = false

[send_timestamps]
# Turn <t:18:30>, <t:6:30 pm> or <t:2026-12-24 18:30> in messages you send
# into timestamps everyone sees in their own time zone.
enabled = false
# Send "in 2 hours" style timestamps instead.
relative = false

[fix_embeds]
# Rewrite links you send to sites with poor embeds. "site => replacement",
# separated by semicolons.
enabled = false
sites = "x.com => fixupx.com; twitter.com => fxtwitter.com; bsky.app => fxbsky.app; reddit.com => rxddit.com; tiktok.com => tnktok.com"

[always_silent]
# Every message you send is silent, as if it started with @silent.
enabled = false

[anonymise_file_names]
# Files you upload get random names, keeping their extension.
enabled = false

[block_keywords]
# Hide new messages that say one of these words (comma separated, whole
# words, any case). Your own messages always show.
enabled = false
words = ""
# Also look in link previews.
embeds = false

[spoiler_mode]
# Everything you send goes behind a spoiler.
enabled = false
text = true
files = true

[message_tags]
# Send a saved text by its name: a message that is only `prefix` and a tag's
# name is sent as the tag. Tags are "name => text", separated by
# semicolons; \n starts a new line.
enabled = false
tags = ""
prefix = ";"

[anti_rickroll]
# Opening a known Rickroll link asks first: open it again within 30 seconds
# to watch anyway.
enabled = false

[message_latency]
# A notification when a message you sent took longer than `seconds` to reach
# Discord.
enabled = false
seconds = 3

[one_ping_per_dm]
# A DM pings you once until you read it; later messages arrive silently.
enabled = false
# Group DMs too.
groups = false

[view_icons]
# "Open Avatar" in a user's menu opens their avatar full size: png, webp or
# jpg (animated avatars always open as GIF).
enabled = false
format = "png"

[view_raw]
# "Copy Raw Message" in a message's menu copies it as Discord's JSON.
enabled = false

[reverse_image_search]
# "Search Image" in a message's menu: google, bing, yandex or tineye.
enabled = false
engine = "google"

[copy_emoji_markdown]
# "Copy Emoji Markdown" in a message's menu copies its custom emojis.
enabled = false

[friends_since]
# "Friends Since" in a friend's menu says when you became friends.
enabled = false

[platform_indicators]
# "Online On" in a user's menu: which devices they're online on.
enabled = false

[timezones]
# "Local Time" in a user's menu. zones: your own list of
# user_id=Area/City; database: also ask TimezoneDB (sends the user's ID).
enabled = false
zones = ""
database = false

[server_info]
# "Server Info" in a server's menu: when it was made, when you joined,
# members, boosts and who's in voice. Needs [server_menu].
enabled = false

[mutual_group_dms]
# "Mutual Group DMs" in a user's menu lists the group DMs you share.
enabled = false

[user_voice_show]
# "Find in Voice" in a user's menu says which voice channel they're in.
enabled = false

[review_db]
# "View Reviews" in a user's menu shows their ReviewDB reviews.
enabled = false

[translate]
# "Translate" in a message's menu: its text goes to Google Translate when
# you click it. `language` is the code to translate to.
enabled = false
language = "en"

[copy_file_contents]
# "Copy File Contents" in a message's menu copies its first text file.
enabled = false

[spotify_share]
# Send a message that is only ;track, ;album or ;artist to share what you're
# playing on Spotify.
enabled = false
prefix = ";"

[voice_download]
# "Download Voice Message" in a voice message's menu.
enabled = false

[music_rpc]
# What you scrobble on Last.fm shows as "Listening to" on your profile.
# `application_id` is from discord.com/developers/applications; the Last.fm
# API key from last.fm/api/account/create.
enabled = false
application_id = ""
user = ""
api_key = ""

[ilovespam]
# Show messages and friend requests from accounts Discord thinks are spammers.
enabled = false

[ignore_calls]
# Incoming calls don't ring. `users`: only calls from these user IDs (comma
# separated); empty means everyone.
enabled = false
users = ""

[keyword_notify]
# A notification when a message says one of your words (comma separated,
# whole words, any case).
enabled = false
words = ""
ignore_bots = true

[copy_user_urls]
# "Copy User URL" in the user menu (needs [user_menu] enabled).
enabled = false
# Also "Copy Mention".
mention = true

[rich_presence]
# Show your own Rich Presence ("Playing ...") on your profile.
# Create an application at https://discord.com/developers/applications; its
# name is what people see after "Playing". Paste its Application ID here.
enabled = false
application_id = ""
# "playing", "listening", "watching" or "competing".
type = "playing"
details = ""
state = ""
# Image keys from the application's Rich Presence art assets, or https URLs.
large_image = ""
large_text = ""
small_image = ""
small_text = ""
# Up to two buttons. Other people see them; you can't click your own.
button1_label = ""
button1_url = ""
button2_label = ""
button2_url = ""
# Show how long you've been "playing" since Discord started.
show_elapsed = true
"##;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum UnknownBuild {
    #[default]
    Unmodded,
    Try,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub unknown_build: UnknownBuild,
    pub warn_unknown_build: bool,
    pub disabled_patches: Vec<String>,
    pub ashcord: CoreSettings,
    pub ui: UiSettings,
    pub updates: UpdateSettings,
    pub theme: ThemeSettings,
    pub client_theme: ClientThemeSettings,
    pub no_track: Toggle,
    pub silent_typing: Toggle,
    pub clear_urls: Toggle,
    pub search: SearchSettings,
    pub open_in_app: OpenInAppSettings,
    pub idle: IdleSettings,
    pub badge: BadgeSettings,
    pub no_f1: Toggle,
    pub settings_entry: Toggle,
    pub message_menu: MessageMenuSettings,
    pub user_menu: Toggle,
    pub channel_menu: Toggle,
    pub rich_presence: RichPresenceSettings,
    /// The whole file, for mods that read their keys with [`Settings::flag`]
    /// and friends instead of a struct of their own.
    #[serde(skip)]
    pub raw: Raw,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            unknown_build: UnknownBuild::Unmodded,
            warn_unknown_build: true,
            disabled_patches: Vec::new(),
            ashcord: CoreSettings::default(),
            ui: UiSettings::default(),
            updates: UpdateSettings::default(),
            theme: ThemeSettings::default(),
            client_theme: ClientThemeSettings::default(),
            no_track: Toggle::default(),
            silent_typing: Toggle::default(),
            clear_urls: Toggle::default(),
            search: SearchSettings::default(),
            open_in_app: OpenInAppSettings::default(),
            idle: IdleSettings::default(),
            badge: BadgeSettings::default(),
            no_f1: Toggle::default(),
            settings_entry: Toggle::default(),
            message_menu: MessageMenuSettings::default(),
            user_menu: Toggle::default(),
            channel_menu: Toggle::default(),
            rich_presence: RichPresenceSettings::default(),
            raw: Raw(defaults().clone()),
        }
    }
}

/// A parsed settings file. Equal when the tables are.
#[derive(Clone, Default, PartialEq)]
pub struct Raw(pub toml::Table);

impl std::fmt::Debug for Raw {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Raw({} tables)", self.0.len())
    }
}

// The settings hold no floats, so equality is total.
impl Eq for Raw {}

/// [`DEFAULT_SETTINGS`], parsed once.
fn defaults() -> &'static toml::Table {
    static DEFAULTS: std::sync::OnceLock<toml::Table> = std::sync::OnceLock::new();
    DEFAULTS.get_or_init(|| toml::from_str(DEFAULT_SETTINGS).expect("default settings parse"))
}

/// A mod with nothing to configure but its switch. Off by default.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Toggle {
    pub enabled: bool,
}

/// The message menu hook, and whether it adds Ashcord's own item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct MessageMenuSettings {
    pub enabled: bool,
    pub ashcord_item: bool,
}

impl Default for MessageMenuSettings {
    fn default() -> Self {
        MessageMenuSettings {
            enabled: false,
            ashcord_item: true,
        }
    }
}

/// Ashcord's own features. On by default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct CoreSettings {
    pub keep_on_restart: bool,
    pub tray_menu: bool,
}

impl Default for CoreSettings {
    fn default() -> Self {
        CoreSettings {
            keep_on_restart: true,
            tray_menu: true,
        }
    }
}

/// The overlay. On by default.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct UiSettings {
    pub enabled: bool,
    pub palette_hotkey: String,
    pub startup_toast: bool,
}

impl Default for UiSettings {
    fn default() -> Self {
        UiSettings {
            enabled: true,
            palette_hotkey: "Ctrl+Shift+P".into(),
            startup_toast: true,
        }
    }
}

/// The top-level settings, in the settings window.
pub static CORE_SETTINGS: Section = Section {
    table: "",
    title: "New Discord builds",
    about: "What to do on a Discord build Ashcord hasn't been checked against.",
    page: page::GENERAL,
    switch: None,
    link: None,
    fields: &[
        Field {
            key: "unknown_build",
            label: "On a new build",
            help: "\"Try\" applies the mods that don't depend on the build, after their patterns check out.",
            kind: Kind::Choice {
                options: &[
                    ("unmodded", "Run Discord without mods"),
                    ("try", "Try the mods that still match"),
                ],
                custom: None,
            },
        },
        Field {
            key: "warn_unknown_build",
            label: "Tell me when that happens",
            help: "",
            kind: Kind::Toggle,
        },
    ],
};

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct UpdateSettings {
    pub pause: bool,
    pub max_pause_days: u32,
}

impl Default for UpdateSettings {
    fn default() -> Self {
        UpdateSettings {
            pause: false,
            max_pause_days: 3,
        }
    }
}

impl UpdateSettings {
    pub const MAX_DAYS: u32 = 7;

    /// The configured pause length, clamped to 1..=7 days.
    pub fn pause_days(&self) -> u32 {
        self.max_pause_days.clamp(1, Self::MAX_DAYS)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct ThemeSettings {
    pub file: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct ClientThemeSettings {
    pub enabled: bool,
    pub color: String,
    pub strength: u32,
}

impl Default for ClientThemeSettings {
    fn default() -> Self {
        ClientThemeSettings {
            enabled: false,
            color: "#5865f2".into(),
            strength: 12,
        }
    }
}

impl ClientThemeSettings {
    pub const MAX_STRENGTH: u32 = 60;

    /// The tint strength as a fraction, clamped to 1..=60 percent.
    pub fn amount(&self) -> f32 {
        self.strength.clamp(1, Self::MAX_STRENGTH) as f32 / 100.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct SearchSettings {
    pub enabled: bool,
    pub engine: String,
}

impl Default for SearchSettings {
    fn default() -> Self {
        SearchSettings {
            enabled: false,
            engine: "duckduckgo".into(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct OpenInAppSettings {
    pub enabled: bool,
    pub spotify: bool,
    pub steam: bool,
    pub epic: bool,
    pub tidal: bool,
    pub deezer: bool,
}

impl Default for OpenInAppSettings {
    fn default() -> Self {
        OpenInAppSettings {
            enabled: false,
            spotify: true,
            steam: true,
            epic: true,
            tidal: true,
            deezer: true,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct IdleSettings {
    pub enabled: bool,
    /// 0 = never go idle automatically.
    pub minutes: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct BadgeSettings {
    pub enabled: bool,
    pub taskbar: bool,
    pub tray: bool,
}

impl Default for BadgeSettings {
    fn default() -> Self {
        BadgeSettings {
            enabled: false,
            taskbar: true,
            tray: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct RichPresenceSettings {
    pub enabled: bool,
    pub application_id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub details: String,
    pub state: String,
    pub large_image: String,
    pub large_text: String,
    pub small_image: String,
    pub small_text: String,
    pub button1_label: String,
    pub button1_url: String,
    pub button2_label: String,
    pub button2_url: String,
    pub show_elapsed: bool,
}

impl Default for RichPresenceSettings {
    fn default() -> Self {
        RichPresenceSettings {
            enabled: false,
            application_id: String::new(),
            kind: "playing".into(),
            details: String::new(),
            state: String::new(),
            large_image: String::new(),
            large_text: String::new(),
            small_image: String::new(),
            small_text: String::new(),
            button1_label: String::new(),
            button1_url: String::new(),
            button2_label: String::new(),
            button2_url: String::new(),
            show_elapsed: true,
        }
    }
}

impl Settings {
    pub fn parse(text: &str) -> Result<Settings, String> {
        let mut s: Settings = toml::from_str(text).map_err(|e| e.to_string())?;
        s.raw = Raw(toml::from_str(text).map_err(|e| e.to_string())?);
        Ok(s)
    }

    /// `key` in `[table]`, from the file or else from the defaults.
    pub fn value(&self, table: &str, key: &str) -> Option<&toml::Value> {
        fn find<'a>(t: &'a toml::Table, table: &str, key: &str) -> Option<&'a toml::Value> {
            t.get(table)?.as_table()?.get(key)
        }
        find(&self.raw.0, table, key).or_else(|| find(defaults(), table, key))
    }

    pub fn flag(&self, table: &str, key: &str) -> bool {
        self.value(table, key)
            .and_then(toml::Value::as_bool)
            .unwrap_or(false)
    }

    pub fn int(&self, table: &str, key: &str) -> i64 {
        self.value(table, key)
            .and_then(toml::Value::as_integer)
            .unwrap_or(0)
    }

    pub fn text(&self, table: &str, key: &str) -> String {
        self.value(table, key)
            .and_then(toml::Value::as_str)
            .unwrap_or_default()
            .to_owned()
    }

    pub fn is_disabled(&self, id: &str) -> bool {
        self.disabled_patches
            .iter()
            .any(|d| d.eq_ignore_ascii_case(id))
    }

    /// Reads `path`, creating it with the defaults if it doesn't exist. Problems
    /// are returned as warnings next to the settings in effect.
    pub fn load_or_create(path: &Path) -> (Settings, Vec<String>) {
        let mut warnings = Vec::new();
        match std::fs::read_to_string(path) {
            Ok(text) => match Settings::parse(&text) {
                Ok(s) => {
                    if s.updates.max_pause_days != s.updates.pause_days() {
                        warnings.push(format!(
                            "updates.max_pause_days = {} is out of range; using {}",
                            s.updates.max_pause_days,
                            s.updates.pause_days()
                        ));
                    }
                    (s, warnings)
                }
                Err(e) => {
                    warnings.push(format!(
                        "{} doesn't parse, using defaults: {e}",
                        path.display()
                    ));
                    (Settings::default(), warnings)
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if let Some(dir) = path.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                if let Err(e) = std::fs::write(path, DEFAULT_SETTINGS) {
                    warnings.push(format!("couldn't create {}: {e}", path.display()));
                }
                (Settings::default(), warnings)
            }
            Err(e) => {
                warnings.push(format!("couldn't read {}: {e}", path.display()));
                (Settings::default(), warnings)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_file_matches_defaults() {
        assert_eq!(
            Settings::parse(DEFAULT_SETTINGS).unwrap(),
            Settings::default()
        );
    }

    #[test]
    fn parses_overrides() {
        let s = Settings::parse(
            "unknown_build = \"try\"\ndisabled_patches = [\"Theme\"]\n[updates]\npause = true\nmax_pause_days = 30\n[theme]\nfile = \"x.toml\"\n",
        )
        .unwrap();
        assert_eq!(s.unknown_build, UnknownBuild::Try);
        assert!(s.is_disabled("theme"));
        assert!(s.updates.pause);
        assert_eq!(s.updates.pause_days(), 7);
        assert_eq!(s.theme.file, "x.toml");
        assert!(Settings::parse("unknown_build = \"maybe\"").is_err());
    }

    #[test]
    fn old_files_get_new_sections_with_defaults() {
        // A settings file from before these mods existed.
        let s = Settings::parse("unknown_build = \"unmodded\"\n[theme]\nfile = \"\"\n").unwrap();
        assert!(s.ashcord.keep_on_restart && s.ashcord.tray_menu);
        assert!(!s.no_track.enabled && !s.rich_presence.enabled);
        assert_eq!(s.search.engine, "duckduckgo");
        assert!(s.open_in_app.spotify);
    }

    #[test]
    fn parses_mod_sections() {
        let s = Settings::parse(
            "[rich_presence]\nenabled = true\napplication_id = \"123\"\ntype = \"listening\"\n[idle]\nenabled = true\nminutes = 30\n[client_theme]\nenabled = true\nstrength = 500\n",
        )
        .unwrap();
        assert_eq!(s.rich_presence.kind, "listening");
        assert_eq!(s.idle.minutes, 30);
        assert!((s.client_theme.amount() - 0.60).abs() < f32::EPSILON);
    }
}
