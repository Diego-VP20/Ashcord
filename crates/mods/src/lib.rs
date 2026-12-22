//! The Ashcord patch catalogue and the code that runs it.
//!
//! - [`catalogue`]: every patch, the builds Ashcord has been checked against,
//!   and the [`ModPatch`] type that ties a patch's signatures to its code.
//! - [`runtime`]: what the loader calls from `DllMain`. It reads the settings,
//!   decides whether this build is safe to mod, and applies the patches.
//! - [`updates`]: pausing Discord's updater for a few days at most.
//! - [`theme`]: overriding the built-in colour tokens.
//! - [`config`], [`state`], [`paths`]: settings, persistent state and where
//!   they live on disk.
//!
//! The pattern checker uses the same catalogue to verify a new build offline.

// The hooks run on Windows only for now; elsewhere their helpers go unused.
#![cfg_attr(not(windows), allow(dead_code, unused_imports))]

pub mod always_animate;
pub mod always_expand_roles;
pub mod always_trust;
pub mod anti_rickroll;
pub mod api;
pub mod badge;
pub mod better_folders;
pub mod better_gif_picker;
pub mod better_role_dot;
pub mod better_settings;
pub mod better_upload_button;
pub mod block_keywords;
pub mod blur_nsfw;
pub mod call_timer;
pub mod catalogue;
pub mod channel_menu;
pub mod character_counter;
pub mod clipboard;
pub mod code;
pub mod color_sighted;
pub mod com;
pub mod companion;
pub mod config;
pub mod context_menu;
pub mod copy_emoji_markdown;
pub mod copy_file_contents;
pub mod copy_user_urls;
pub mod ctrl_enter_send;
pub mod data;
pub mod dearrow;
pub mod direct_file_download;
pub mod disable_call_idle;
pub mod dont_round_timestamps;
pub mod fix_codeblock_gap;
pub mod fix_images_quality;
pub mod fix_spotify_embeds;
pub mod friends_since;
pub mod gateway;
pub mod ghost_ping;
pub mod gif_paste;
pub mod global_badges;
pub mod heap;
pub mod hide_composer_buttons;
pub mod hide_media;
pub mod hide_nitro_clutter;
pub mod history;
pub mod hooks;
pub mod http;
pub mod idle;
pub mod ignore_calls;
pub mod ilovespam;
pub mod image_filename;
pub mod image_zoom;
pub mod irc_colors;
pub mod jump_to_top;
pub mod keyword_notify;
pub mod links;
pub mod loading_quotes;
pub mod message_groups;
pub mod message_latency;
pub mod message_logger;
pub mod message_menu;
pub mod message_set;
pub mod message_tags;
pub mod messages;
pub mod more_quick_reactions;
pub mod music_rpc;
pub mod muted_servers_activity_badge;
pub mod mutual_group_dms;
pub mod native_page;
pub mod no_accidental_calls;
pub mod no_blocked_messages;
pub mod no_blocked_typing;
pub mod no_f1;
pub mod no_masked_url_paste;
pub mod no_mosaic;
pub mod no_onboarding_delay;
pub mod no_pending_count;
pub mod no_profile_themes;
pub mod no_server_emojis;
pub mod no_typing_animation;
pub mod notrack;
pub mod one_ping_per_dm;
pub mod oneko;
pub mod online_notify;
pub mod outgoing;
pub mod overlay;
pub mod override_forum_defaults;
pub mod paths;
pub mod people;
pub mod phoenix;
pub mod plain_folder_icon;
pub mod platform_indicators;
pub mod presence;
pub mod reaction_notify;
pub mod relationship_notifier;
pub mod relaunch;
pub mod reveal_all_spoilers;
pub mod reverse_image_search;
pub mod review_db;
pub mod rpc;
pub mod runtime;
pub mod secret_ringtone;
pub mod send_more;
pub mod send_timestamps;
pub mod send_tweaks;
pub mod server_info;
pub mod server_menu;
pub mod session_alert;
pub mod settings_doc;
pub mod settings_entry;
pub mod shell;
pub mod show_all_message_buttons;
pub mod show_hidden_things;
pub mod silent_typing;
pub mod spoiler_mode;
pub mod spotify_keep_playing;
pub mod spotify_share;
pub mod state;
pub mod sticker_paste;
pub mod super_reaction_tweaks;
pub mod theme;
pub mod time;
pub mod timezones;
pub mod toast;
pub mod trace;
pub mod translate;
pub mod tray_menu;
pub mod typing_tweaks;
pub mod unlocked_avatar_zoom;
pub mod updates;
pub mod user_menu;
pub mod user_voice_show;
pub mod usrbg;
pub mod view_icons;
pub mod view_raw;
pub mod voice_download;
pub mod voice_notify;
pub mod volume_booster;

pub use catalogue::{Applied, ApplyCtx, KNOWN_BUILDS, ModPatch, PATCHES};
