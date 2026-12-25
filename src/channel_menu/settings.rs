//! Your notification settings for a server, its channels and its categories: saving a change, showing it at once, and
//! what a "use the default" choice comes to.
use gpui_kit::Context;
use serde_json::{Value, json};

use crate::{
    Waffle,
    discord::{Channel, ChannelKind, GuildSettings, Method, channel_flag, guild_flag, parse_guild_settings},
};

impl Waffle {
    // Our settings for a server, with "use the server's default" resolved to that default, as
    // Discord shows it when we've never changed anything there.
    pub(crate) fn settings_for(&self, guild_key: &str) -> GuildSettings {
        let default = self.guilds.iter().find(|g| g.id == guild_key).map_or(0, |g| g.default_notifications);
        match self.guild_settings.get(guild_key).cloned() {
            Some(mut settings) => {
                if settings.notifications == 3 {
                    settings.notifications = default;
                }
                settings
            }
            None => GuildSettings { notifications: default, ..Default::default() },
        }
    }

    // Saves part of our notification settings for a server ("@me" for DMs). The change shows at
    // once; Discord's answer then replaces it, or a refusal puts the old settings back.
    pub(crate) fn patch_guild_settings(&mut self, guild_key: String, body: Value, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        let before = self.settings_for(&guild_key);
        let mut tried = before.clone();
        merge_settings(&mut tried, &body);
        self.guild_settings.insert(guild_key.clone(), tried.clone());
        cx.notify(); // lint-allow(global-notify): mute and notification settings show in the rail, the channel list and the chat
        cx.spawn(async move |this, cx| {
            let (path, body) = settings_patch(&guild_key, body);
            let result = client.call(Method::PATCH, path, Some(body)).await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(updated) => {
                        if let Some(updated) = settings_answer(&guild_key, &updated) {
                            let (key, settings) = parse_guild_settings(updated);
                            this.guild_settings.insert(key, settings);
                        }
                    }
                    Err(error) => {
                        // Only what this change touched goes back: another may have been made since.
                        let settings = this.guild_settings.entry(guild_key.clone()).or_default();
                        take_back(settings, &before, &tried);
                        this.show_toast(error, cx);
                    }
                }
                cx.notify(); // lint-allow(global-notify): mute and notification settings show in the rail, the channel list and the chat
            })
            .ok();
        })
        // lint-allow(detached-task): ends when Discord answers the request, and holds only a WeakEntity.
        .detach();
    }

    // Saves part of one channel's or category's override in a server.
    pub(crate) fn patch_channel_override(&mut self, guild_id: String, channel_id: &str, body: Value, cx: &mut Context<Self>) {
        let mut overrides = serde_json::Map::new();
        overrides.insert(channel_id.to_owned(), body);
        self.patch_guild_settings(guild_id, json!({ "channel_overrides": overrides }), cx);
    }

    // One channel override's flags, for a server or (under "@me") a DM.
    pub(crate) fn set_channel_flags(&mut self, guild_key: String, channel_id: &str, flags: u64, cx: &mut Context<Self>) {
        let mut overrides = serde_json::Map::new();
        overrides.insert(channel_id.to_owned(), json!({ "flags": flags }));
        self.patch_guild_settings(guild_key, json!({ "channel_overrides": overrides }), cx);
    }

    pub(super) fn toggle_show_all_channels(&mut self, guild_id: &str, cx: &mut Context<Self>) {
        let Some(guild) = self.guilds.iter().find(|g| g.id == guild_id) else { return };
        let body = show_all_channels_body(&self.settings_for(guild_id), &guild.channels);
        self.patch_guild_settings(guild_id.to_owned(), body, cx);
    }
}

// Discord saves DMs' settings on their own route and every server's through one that takes several at once.
fn settings_patch(guild_key: &str, body: Value) -> (String, Value) {
    match guild_key {
        "@me" => ("/users/@me/guilds/@me/settings".into(), body),
        _ => ("/users/@me/guilds/settings".into(), json!({ "guilds": { guild_key: body } })),
    }
}

// The settings in what comes back: DMs' alone, or a list with the server's among it. What we already show stands when
// it isn't there.
fn settings_answer<'a>(guild_key: &str, answer: &'a Value) -> Option<&'a Value> {
    match guild_key {
        "@me" => Some(answer),
        _ => answer.as_array()?.iter().find(|s| s["guild_id"].as_str() == Some(guild_key)),
    }
}

// Applies a settings PATCH body to our local copy, field by field, as Discord will.
fn merge_settings(settings: &mut GuildSettings, body: &Value) {
    let end = |v: &Value| v["mute_config"]["end_time"].as_str().map(str::to_owned);
    if let Some(muted) = body["muted"].as_bool() {
        settings.muted = muted;
        settings.mute_end = end(body);
        settings.mute_window = body["mute_config"]["selected_time_window"].as_i64();
    }
    if let Some(level) = body["message_notifications"].as_u64() {
        settings.notifications = level as u8;
    }
    if let Some(on) = body["suppress_everyone"].as_bool() {
        settings.suppress_everyone = on;
    }
    if let Some(on) = body["suppress_roles"].as_bool() {
        settings.suppress_roles = on;
    }
    if let Some(value) = body["notify_highlights"].as_u64() {
        settings.notify_highlights = value as u8;
    }
    if let Some(on) = body["mute_scheduled_events"].as_bool() {
        settings.mute_scheduled_events = on;
    }
    if let Some(on) = body["mobile_push"].as_bool() {
        settings.mobile_push = on;
    }
    if let Some(on) = body["hide_muted_channels"].as_bool() {
        settings.hide_muted = on;
    }
    if let Some(flags) = body["flags"].as_u64() {
        settings.flags = flags;
    }
    for (id, change) in body["channel_overrides"].as_object().into_iter().flatten() {
        let channel = settings.channels.entry(id.clone()).or_insert_with(untouched);
        if let Some(muted) = change["muted"].as_bool() {
            channel.muted = muted;
            channel.mute_end = end(change);
        }
        if let Some(level) = change["message_notifications"].as_u64() {
            channel.notifications = level as u8;
        }
        if let Some(flags) = change["flags"].as_u64() {
            channel.flags = flags;
        }
    }
}

// A mute for `seconds` (-1 until turned back on), as a settings PATCH body.
pub(crate) fn mute_body(seconds: i64) -> Value {
    let end = (seconds > 0).then(|| (chrono::Utc::now() + chrono::Duration::seconds(seconds)).to_rfc3339());
    json!({ "muted": true, "mute_config": { "selected_time_window": seconds, "end_time": end } })
}

// What a refused PATCH changed goes back to what it was, except where something newer has changed it again.
fn take_back(now: &mut GuildSettings, before: &GuildSettings, tried: &GuildSettings) {
    macro_rules! back {
        ($now:expr, $before:expr, $tried:expr, $($field:ident),+) => {
            $(if $now.$field == $tried.$field {
                $now.$field = $before.$field.clone();
            })+
        };
    }
    back!(now, before, tried, muted, mute_end, mute_window, notifications, suppress_everyone, suppress_roles, notify_highlights, mute_scheduled_events, mobile_push, hide_muted, flags);
    for (id, tried) in &tried.channels {
        let Some(channel) = now.channels.get_mut(id) else { continue };
        let before = before.channels.get(id).cloned().unwrap_or_else(untouched);
        back!(channel, before, tried, muted, mute_end, notifications, flags);
    }
}

// A channel we've never changed: no mute, and its level inherited.
fn untouched() -> crate::discord::ChannelSettings {
    crate::discord::ChannelSettings { notifications: 3, ..Default::default() }
}

// What a "use the default" level resolves to.
pub(crate) fn effective(level: u8, inherited: u8) -> u8 {
    if level == 3 { inherited } else { level }
}

/// The level a channel takes from its category or the server as "use the default". `settings` come from
/// `settings_for`, whose own level is never "use the default".
pub(crate) fn inherited_level(settings: &GuildSettings, channel: &Channel) -> u8 {
    let category = channel.parent_id.as_ref().and_then(|p| settings.channels.get(p));
    effective(category.map_or(3, |c| c.notifications), settings.notifications)
}

/// A channel's notification level with its own choice, its category's and the server's resolved.
pub(crate) fn resolved_level(settings: &GuildSettings, channel: &Channel) -> u8 {
    effective(settings.channels.get(&channel.id).map_or(3, |c| c.notifications), inherited_level(settings, channel))
}

// A channel's flags once pinned or unpinned. Pinning a channel outside our list while the server
// has opt-in on also adds it to the list, as Discord's toggle does.
pub(super) fn pin_flags(settings: &GuildSettings, channel: &Channel, pin: bool) -> u64 {
    let flags = settings.channel_flags(&channel.id);
    if !pin {
        return flags & !channel_flag::FAVORITED;
    }
    let listed = settings.opted_in(&channel.id) || channel.parent_id.as_ref().is_some_and(|p| settings.opted_in(p));
    match settings.opt_in() && !listed {
        true => flags | channel_flag::FAVORITED | channel_flag::OPT_IN_ENABLED,
        false => flags | channel_flag::FAVORITED,
    }
}

// Removing a channel from the list also unpins it, as Discord's opt-out does.
pub(super) fn opt_in_flags(flags: u64, on: bool) -> u64 {
    match on {
        true => flags | channel_flag::OPT_IN_ENABLED,
        false => flags & !(channel_flag::OPT_IN_ENABLED | channel_flag::FAVORITED),
    }
}

// The PATCH for ticking or unticking Show all channels. Unticking it (opt-in on) with nothing in the
// list yet also adds every text and voice channel, so nothing vanishes at once.
pub(super) fn show_all_channels_body(settings: &GuildSettings, channels: &[Channel]) -> Value {
    if settings.opt_in() {
        // Not verified: that Discord sets OPT_IN_CHANNELS_OFF when ticking it back, rather than only clearing ON.
        return json!({ "flags": (settings.flags & !guild_flag::OPT_IN_CHANNELS_ON) | guild_flag::OPT_IN_CHANNELS_OFF });
    }
    let mut body = json!({ "flags": (settings.flags & !guild_flag::OPT_IN_CHANNELS_OFF) | guild_flag::OPT_IN_CHANNELS_ON });
    if settings.channels.values().any(|c| c.flags & channel_flag::OPT_IN_ENABLED != 0) {
        return body;
    }
    // Not verified: Discord does this first opt-in through onboardExistingMember (POST
    // /guilds/{id}/onboarding-responses); setting OPT_IN_ENABLED on each channel is assumed equivalent.
    let overrides: serde_json::Map<String, Value> = channels
        .iter()
        .filter(|c| matches!(c.kind, ChannelKind::Text | ChannelKind::Voice))
        .map(|c| (c.id.clone(), json!({ "flags": settings.channel_flags(&c.id) | channel_flag::OPT_IN_ENABLED })))
        .collect();
    body["channel_overrides"] = Value::Object(overrides);
    body
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_servers_settings_go_through_the_shared_route() {
        let body = json!({ "muted": true });
        assert_eq!(settings_patch("7", body.clone()), ("/users/@me/guilds/settings".into(), json!({ "guilds": { "7": { "muted": true } } })));
        assert_eq!(settings_patch("@me", body.clone()), ("/users/@me/guilds/@me/settings".into(), body));
        let answer = json!([{ "guild_id": "5" }, { "guild_id": "7", "muted": true }]);
        assert_eq!(settings_answer("7", &answer), Some(&answer[1]));
        assert_eq!(settings_answer("9", &answer), None);
        assert_eq!(settings_answer("@me", &answer[0]), Some(&answer[0]));
    }

    fn channel(id: &str, kind: u8, parent: Option<&str>) -> Channel {
        crate::discord::parse_channel(&json!({ "id": id, "type": kind, "parent_id": parent }), "g").unwrap()
    }

    fn with_flags(guild: u64, channels: &[(&str, u64)]) -> GuildSettings {
        let mut settings = GuildSettings { flags: guild, ..Default::default() };
        for &(id, flags) in channels {
            settings.channels.insert(id.into(), crate::discord::ChannelSettings { flags, ..Default::default() });
        }
        settings
    }

    #[test]
    fn pinning_adds_to_the_list_only_under_opt_in() {
        let text = channel("t", 0, Some("cat"));
        assert_eq!(pin_flags(&with_flags(0, &[]), &text, true), channel_flag::FAVORITED);
        assert_eq!(pin_flags(&with_flags(guild_flag::OPT_IN_CHANNELS_ON, &[]), &text, true), channel_flag::FAVORITED | channel_flag::OPT_IN_ENABLED);
        let under_listed_category = with_flags(guild_flag::OPT_IN_CHANNELS_ON, &[("cat", channel_flag::OPT_IN_ENABLED)]);
        assert_eq!(pin_flags(&under_listed_category, &text, true), channel_flag::FAVORITED);
        let pinned = with_flags(guild_flag::OPT_IN_CHANNELS_ON, &[("t", channel_flag::FAVORITED | channel_flag::OPT_IN_ENABLED | 1024)]);
        assert_eq!(pin_flags(&pinned, &text, false), channel_flag::OPT_IN_ENABLED | 1024);
        assert_eq!(opt_in_flags(channel_flag::FAVORITED | channel_flag::OPT_IN_ENABLED | 1024, false), 1024);
    }

    #[test]
    fn first_opt_in_lists_every_text_and_voice_channel() {
        let channels = [channel("t", 0, None), channel("v", 2, None), channel("c", 4, None)];
        let body = show_all_channels_body(&with_flags(0, &[("t", channel_flag::FAVORITED)]), &channels);
        assert_eq!(body["flags"], guild_flag::OPT_IN_CHANNELS_ON);
        assert_eq!(body["channel_overrides"]["t"]["flags"], channel_flag::FAVORITED | channel_flag::OPT_IN_ENABLED);
        assert_eq!(body["channel_overrides"]["v"]["flags"], channel_flag::OPT_IN_ENABLED);
        assert!(body["channel_overrides"].get("c").is_none());
        let again = show_all_channels_body(&with_flags(guild_flag::OPT_IN_CHANNELS_OFF, &[("t", channel_flag::OPT_IN_ENABLED)]), &channels);
        assert_eq!(again, json!({ "flags": guild_flag::OPT_IN_CHANNELS_ON }));
        let back = show_all_channels_body(&with_flags(guild_flag::OPT_IN_CHANNELS_ON, &[]), &channels);
        assert_eq!(back, json!({ "flags": guild_flag::OPT_IN_CHANNELS_OFF }));
    }

    #[test]
    fn flag_patches_apply_locally() {
        let mut settings = GuildSettings::default();
        merge_settings(&mut settings, &json!({ "flags": guild_flag::OPT_IN_CHANNELS_ON, "channel_overrides": { "9": { "flags": channel_flag::FAVORITED } } }));
        assert!(settings.opt_in() && settings.pinned("9"));
    }

    #[test]
    fn settings_patches_apply_locally() {
        let mut settings = GuildSettings::default();
        merge_settings(&mut settings, &json!({ "muted": true, "mute_config": { "end_time": "2030-01-01T00:00:00Z" }, "suppress_everyone": true }));
        assert!(settings.muted && settings.suppress_everyone);
        assert_eq!(settings.mute_end.as_deref(), Some("2030-01-01T00:00:00Z"));
        merge_settings(&mut settings, &json!({ "channel_overrides": { "9": { "message_notifications": 2 } } }));
        assert_eq!(settings.channels["9"].notifications, 2);
        assert!(!settings.channels["9"].muted);
    }

    #[test]
    fn notification_dialog_fields_apply_locally() {
        let mut settings = GuildSettings::default();
        assert!(settings.mobile_push);
        merge_settings(&mut settings, &json!({ "notify_highlights": 1, "mute_scheduled_events": true, "mobile_push": false }));
        assert_eq!(settings.notify_highlights, 1);
        assert!(settings.mute_scheduled_events && !settings.mobile_push);
        merge_settings(&mut settings, &mute_body(3600));
        assert_eq!(settings.mute_window, Some(3600));
        assert!(settings.muted && settings.mute_end.is_some());
        merge_settings(&mut settings, &json!({ "muted": false }));
        assert_eq!((settings.muted, settings.mute_window, settings.mute_end.as_deref()), (false, None, None));
    }

    #[test]
    fn a_refused_change_leaves_a_newer_one() {
        let before = GuildSettings { mobile_push: false, ..Default::default() };
        let mut tried = before.clone();
        merge_settings(&mut tried, &json!({ "message_notifications": 2, "channel_overrides": { "9": { "muted": true } } }));
        let mut now = tried.clone();
        merge_settings(&mut now, &json!({ "suppress_everyone": true, "channel_overrides": { "9": { "message_notifications": 1 } } }));
        take_back(&mut now, &before, &tried);
        assert_eq!((now.notifications, now.suppress_everyone, now.mobile_push), (0, true, false));
        assert_eq!((now.channels["9"].muted, now.channels["9"].notifications), (false, 1));
        let mut changed_again = tried.clone();
        merge_settings(&mut changed_again, &json!({ "message_notifications": 1 }));
        take_back(&mut changed_again, &before, &tried);
        assert_eq!(changed_again.notifications, 1);
    }

    #[test]
    fn a_channel_inherits_its_categorys_level_before_the_servers() {
        let mut settings = GuildSettings { notifications: 1, ..Default::default() };
        let text = channel("t", 0, Some("cat"));
        assert_eq!(resolved_level(&settings, &text), 1);
        merge_settings(&mut settings, &json!({ "channel_overrides": { "cat": { "message_notifications": 2 } } }));
        assert_eq!((inherited_level(&settings, &text), resolved_level(&settings, &text)), (2, 2));
        merge_settings(&mut settings, &json!({ "channel_overrides": { "t": { "message_notifications": 0 } } }));
        assert_eq!((inherited_level(&settings, &text), resolved_level(&settings, &text)), (2, 0));
    }
}
