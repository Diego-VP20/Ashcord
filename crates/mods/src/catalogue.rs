//! Every patch Ashcord knows, and the builds it has been checked against.

use ashcord_patch::patch::Addresses;
use ashcord_patch::{Build, Image, PatchInfo};

use ashcord_ui::settings::Section;

use crate::config::Settings;
use crate::state::State;
use crate::{
    always_animate, always_expand_roles, always_trust, anti_rickroll, badge, better_folders,
    better_gif_picker, better_role_dot, better_settings, better_upload_button, block_keywords,
    blur_nsfw, call_timer, channel_menu, character_counter, color_sighted, copy_emoji_markdown,
    copy_file_contents, copy_user_urls, ctrl_enter_send, dearrow, direct_file_download,
    disable_call_idle, dont_round_timestamps, fix_codeblock_gap, fix_images_quality,
    fix_spotify_embeds, friends_since, gateway, ghost_ping, gif_paste, global_badges,
    hide_composer_buttons, hide_media, hide_nitro_clutter, history, idle, ignore_calls, ilovespam,
    image_filename, image_zoom, irc_colors, jump_to_top, keyword_notify, links, loading_quotes,
    message_groups, message_latency, message_logger, message_menu, message_tags,
    more_quick_reactions, music_rpc, muted_servers_activity_badge, mutual_group_dms,
    no_accidental_calls, no_blocked_messages, no_blocked_typing, no_f1, no_masked_url_paste,
    no_mosaic, no_onboarding_delay, no_pending_count, no_profile_themes, no_server_emojis,
    no_typing_animation, notrack, one_ping_per_dm, oneko, online_notify, outgoing, overlay,
    override_forum_defaults, plain_folder_icon, platform_indicators, reaction_notify,
    relationship_notifier, relaunch, reveal_all_spoilers, reverse_image_search, review_db, rpc,
    secret_ringtone, send_more, send_timestamps, send_tweaks, server_info, server_menu,
    session_alert, settings_entry, show_all_message_buttons, show_hidden_things, silent_typing,
    spoiler_mode, spotify_keep_playing, spotify_share, sticker_paste, super_reaction_tweaks, theme,
    timezones, trace, translate, tray_menu, typing_tweaks, unlocked_avatar_zoom, updates,
    user_menu, user_voice_show, usrbg, view_icons, view_raw, voice_download, voice_notify,
    volume_booster,
};

/// Client builds the whole catalogue has been verified against with
/// `ashcord-check`. On any other build Ashcord runs unmodded unless the user
/// opts in to `unknown_build = "try"`.
pub const KNOWN_BUILDS: &[u32] = &[101652, 101989];

/// Builds the code-hook mods (`settings-entry`, `message-menu`, ...) were
/// checked against, with `ashcord-check` and in a running client. They change
/// Discord's own code, so they never run anywhere else, even with
/// `unknown_build = "try"`. See `docs/updating.md`.
pub const HOOK_BUILDS: &[u32] = &[101989];

/// `true` for the patches that change Discord's own code.
pub fn is_hook(info: &PatchInfo) -> bool {
    info.support == ashcord_patch::Support::Builds(HOOK_BUILDS)
}

pub fn is_known(build: Option<Build>) -> bool {
    build.is_some_and(|b| KNOWN_BUILDS.contains(&b.number))
}

/// What applying a patch did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Applied {
    /// The patch changed something. The text says what, for the log.
    Done(String),
    /// The patch had nothing to do (switched off in settings, no theme, ...).
    Skipped(String),
}

/// What a patch gets to work with.
pub struct ApplyCtx<'a> {
    pub image: &'a Image<'a>,
    pub build: Option<Build>,
    pub settings: &'a Settings,
    pub state: &'a mut State,
    /// The patch's runtime signatures, resolved.
    pub addresses: &'a Addresses,
    /// `true` in a child process of the client (`--type=...`). Patches that
    /// own persistent state or user-facing side effects leave those to the
    /// main process.
    pub helper_process: bool,
    pub now: u64,
}

/// Extra verification for the pattern checker; see [`ModPatch::verify`].
pub type VerifyFn = fn(&Image<'_>) -> Result<String, String>;

pub struct ModPatch {
    pub info: PatchInfo,
    /// Extra checks the pattern checker runs on top of the signatures, for
    /// assumptions a signature can't express. Returns a short description of
    /// what it found.
    pub verify: Option<VerifyFn>,
    /// The settings it shows in the Ashcord Settings window. Every key must
    /// also be in [`DEFAULT_SETTINGS`](crate::config::DEFAULT_SETTINGS).
    pub settings: &'static [&'static Section],
    /// Applies the patch in the running client.
    pub apply: fn(&mut ApplyCtx<'_>) -> Result<Applied, String>,
}

/// Every settings section, in the order the settings window shows them.
pub fn settings_sections() -> Vec<&'static Section> {
    let mut out: Vec<&'static Section> = PATCHES
        .iter()
        .flat_map(|p| p.settings.iter().copied())
        .collect();
    out.push(&crate::config::CORE_SETTINGS);
    out
}

/// Applied in this order.
pub static PATCHES: &[&ModPatch] = &[
    // Ashcord itself.
    &relaunch::PATCH,
    &tray_menu::PATCH,
    &overlay::PATCH,
    &settings_entry::PATCH,
    &message_menu::PATCH,
    &user_menu::PATCH,
    &copy_user_urls::PATCH,
    &channel_menu::PATCH,
    &server_menu::PATCH,
    &updates::PATCH,
    // ClientTheme before the theme file, so the theme file wins.
    &theme::client::PATCH,
    &theme::PATCH,
    &notrack::PATCH,
    &silent_typing::PATCH,
    &secret_ringtone::PATCH,
    &always_trust::PATCH,
    &disable_call_idle::PATCH,
    &volume_booster::PATCH,
    &links::REPLACE_GOOGLE_SEARCH,
    &links::CLEAR_URLS,
    &links::OPEN_IN_APP,
    &idle::PATCH,
    &badge::PATCH,
    &no_f1::PATCH,
    &rpc::PATCH,
    &music_rpc::PATCH,
    // Plugins on the Gateway and sent messages ([`api`](crate::api)). Before
    // the hooks, which install only if a plugin registered a handler.
    &message_logger::PATCH,
    &no_blocked_messages::PATCH,
    &relationship_notifier::PATCH,
    &session_alert::PATCH,
    &keyword_notify::PATCH,
    &ilovespam::PATCH,
    &ignore_calls::PATCH,
    &voice_notify::PATCH,
    &online_notify::PATCH,
    &reaction_notify::PATCH,
    &ghost_ping::PATCH,
    &block_keywords::PATCH,
    &no_blocked_typing::PATCH,
    &call_timer::PATCH,
    &message_latency::PATCH,
    &one_ping_per_dm::PATCH,
    // On sent messages, in the order they run.
    &message_tags::PATCH,
    &spotify_share::PATCH,
    &send_tweaks::UNINDENT_PATCH,
    &send_tweaks::TEXT_REPLACE_PATCH,
    &send_timestamps::PATCH,
    &send_more::FIX_EMBEDS_PATCH,
    &send_tweaks::CLEAR_SENT_URLS_PATCH,
    &send_tweaks::NO_REPLY_MENTION_PATCH,
    &spoiler_mode::PATCH,
    &send_more::ALWAYS_SILENT_PATCH,
    &send_more::ANONYMISE_FILE_NAMES_PATCH,
    // In menus.
    &view_icons::PATCH,
    &view_raw::PATCH,
    &reverse_image_search::PATCH,
    &review_db::PATCH,
    &friends_since::PATCH,
    &server_info::PATCH,
    &platform_indicators::PATCH,
    &timezones::PATCH,
    &dont_round_timestamps::PATCH,
    &always_expand_roles::PATCH,
    &show_all_message_buttons::PATCH,
    &ctrl_enter_send::PATCH,
    &no_mosaic::PATCH,
    &always_animate::PATCH,
    &fix_images_quality::PATCH,
    &plain_folder_icon::PATCH,
    &no_pending_count::PATCH,
    &no_profile_themes::PATCH,
    &no_typing_animation::PATCH,
    &more_quick_reactions::PATCH,
    &super_reaction_tweaks::PATCH,
    &fix_spotify_embeds::PATCH,
    &character_counter::PATCH,
    &no_server_emojis::PATCH,
    &no_masked_url_paste::PATCH,
    &better_folders::PATCH,
    &better_role_dot::PATCH,
    &better_settings::PATCH,
    &no_accidental_calls::PATCH,
    &hide_composer_buttons::PATCH,
    &muted_servers_activity_badge::PATCH,
    &unlocked_avatar_zoom::PATCH,
    &no_onboarding_delay::PATCH,
    &color_sighted::PATCH,
    &better_gif_picker::PATCH,
    &gif_paste::PATCH,
    &sticker_paste::PATCH,
    &override_forum_defaults::PATCH,
    &typing_tweaks::PATCH,
    &irc_colors::PATCH,
    &image_zoom::PATCH,
    &better_upload_button::PATCH,
    &jump_to_top::PATCH,
    &hide_media::PATCH,
    &spotify_keep_playing::PATCH,
    &hide_nitro_clutter::PATCH,
    &show_hidden_things::PATCH,
    &direct_file_download::PATCH,
    &fix_codeblock_gap::PATCH,
    &reveal_all_spoilers::PATCH,
    &image_filename::PATCH,
    &oneko::PATCH,
    &blur_nsfw::PATCH,
    &loading_quotes::PATCH,
    &usrbg::PATCH,
    &global_badges::PATCH,
    &dearrow::PATCH,
    &mutual_group_dms::PATCH,
    &user_voice_show::PATCH,
    &translate::PATCH,
    &copy_file_contents::PATCH,
    &copy_emoji_markdown::PATCH,
    &voice_download::PATCH,
    // On opened links.
    &anti_rickroll::PATCH,
    &links::HOOK,
    &outgoing::PATCH,
    // Last: mods above register their handlers first.
    &gateway::PATCH,
    &history::PATCH,
    &message_groups::PATCH,
    &trace::PATCH,
];

pub fn find(id: &str) -> Option<&'static ModPatch> {
    PATCHES.iter().copied().find(|p| p.info.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_and_signature_names_are_unique() {
        let mut ids: Vec<_> = PATCHES.iter().map(|p| p.info.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), PATCHES.len());
        for p in PATCHES {
            let mut names: Vec<_> = p.info.signatures.iter().map(|s| s.name).collect();
            names.sort_unstable();
            names.dedup();
            assert_eq!(names.len(), p.info.signatures.len(), "{}", p.info.id);
        }
    }

    /// Every setting a mod shows must exist in the default settings file, with
    /// the type the settings window will write.
    #[test]
    fn settings_schema_matches_the_default_file() {
        use ashcord_ui::settings::Kind;
        let doc: toml::Table = toml::from_str(crate::config::DEFAULT_SETTINGS).unwrap();
        let mut seen = std::collections::HashSet::new();
        for s in settings_sections() {
            let table = if s.table.is_empty() {
                &doc
            } else {
                doc[s.table]
                    .as_table()
                    .unwrap_or_else(|| panic!("no [{}]", s.table))
            };
            let keys = s.switch.into_iter().map(|k| (k, "boolean"));
            let fields = s.fields.iter().map(|f| (f.key, f.kind.toml_type()));
            for (key, ty) in keys.chain(fields) {
                assert!(seen.insert((s.table, key)), "{}.{key} shown twice", s.table);
                let value = table
                    .get(key)
                    .unwrap_or_else(|| panic!("{}.{key} isn't in DEFAULT_SETTINGS", s.table));
                assert_eq!(value.type_str(), ty, "{}.{key}", s.table);
            }
            for f in s.fields {
                if let Kind::Int { min, max, .. } = f.kind {
                    let v = table[f.key].as_integer().unwrap();
                    assert!(
                        (min..=max).contains(&v),
                        "{}.{} default out of range",
                        s.table,
                        f.key
                    );
                }
            }
        }
    }

    #[test]
    fn every_setting_is_in_the_window() {
        // Things the window deliberately leaves to the file.
        const FILE_ONLY: &[&str] = &["disabled_patches"];
        let doc: toml::Table = toml::from_str(crate::config::DEFAULT_SETTINGS).unwrap();
        let sections = settings_sections();
        let shown = |table: &str, key: &str| {
            sections.iter().any(|s| {
                s.table == table && (s.switch == Some(key) || s.fields.iter().any(|f| f.key == key))
            })
        };
        for (k, v) in &doc {
            match v.as_table() {
                Some(t) => {
                    for key in t.keys() {
                        assert!(shown(k, key), "[{k}] {key} isn't in the settings window");
                    }
                }
                None if FILE_ONLY.contains(&k.as_str()) => {}
                None => assert!(shown("", k), "{k} isn't in the settings window"),
            }
        }
    }
}
