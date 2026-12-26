// What an audit entry changed, one sentence per change in Discord's words.
use serde_json::Value;

use super::{Change, Directory, Entry, Seg, count, role_names, values};
use crate::server_settings::perms;

/// One change as a sentence, and what it lists under itself (the permissions, by name).
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub words: Vec<Seg>,
    pub under: Vec<String>,
}

// `{n}` is the new value and `{o}` the old one, both drawn strong.
fn fill(template: &str, old: &str, new: &str) -> Vec<Seg> {
    let mut out = Vec::new();
    let mut rest = template;
    while let Some(at) = rest.find('{') {
        if at > 0 {
            out.push(Seg::Text(rest[..at].to_owned()));
        }
        out.push(Seg::Name(if rest[at..].starts_with("{n}") { new } else { old }.to_owned()));
        rest = &rest[at + "{n}".len()..];
    }
    if !rest.is_empty() {
        out.push(Seg::Text(rest.to_owned()));
    }
    out
}

// Fields whose sentence depends on being switched on or off.
fn switched(key: &str, action: u16) -> Option<(&'static str, &'static str)> {
    Some(match key {
        "nsfw" => ("Marked the channel as age-restricted", "Unmarked the channel as age-restricted"),
        "hoist" => ("Hoisted", "Not hoisted"),
        "mentionable" => ("Mentionable", "Not mentionable"),
        "mute" => ("Muted them", "Unmuted them"),
        "deaf" => ("Deafened them", "Undeafened them"),
        "temporary" => ("With temporary on", "With temporary off"),
        "widget_enabled" => ("Enabled the widget", "Disabled the widget"),
        "premium_progress_bar_enabled" => ("Turned on the Boost progress bar", "Turned off the Boost progress bar"),
        "enable_emoticons" => ("Enabled emoticons", "Disabled custom emoticons"),
        "archived" => ("Closed the thread", "Reopened the thread"),
        "locked" => ("Locked the thread, restricting it to only be opened by moderators", "Unlocked the thread, allowing it to be opened by non-moderators"),
        "invitable" => ("Allowed non-moderators to add members to the thread", "Disallowed non-moderators from adding members to the thread"),
        "enabled" if action == 166 || action == 167 => ("Enabled Onboarding", "Disabled Onboarding"),
        "enabled" => ("Enabled rule", "Disabled rule"),
        "required" => ("Set the customization question to required", "Set the customization question to optional"),
        "single_select" => ("Set the customization question to single select", "Set the customization question to multi select"),
        _ => return None,
    })
}

// Set where there was nothing, changed, and cleared.
fn phrases(key: &str, action: u16) -> Option<[&'static str; 3]> {
    let made = matches!(action, 30..=32 | 50 | 60 | 90 | 100 | 130);
    Some(match key {
        "name" if action == 1 => ["Set the server name to {n}", "Set the server name to {n}", "Removed the server name"],
        "name" if made => ["With the name {n}", "Changed the name from {o} to {n}", "Named {o}"],
        "name" => ["Set the name to {n}", "Changed the name from {o} to {n}", "Named {o}"],
        "nick" => ["Set their nickname to {n}", "Changed their nickname from {o} to {n}", "Removed their nickname of {o}"],
        "description" if action == 1 => ["Set the server description to {n}", "Set the server description to {n}", "Cleared the server description"],
        "description" => ["Set the description to {n}", "Changed the description from {o} to {n}", "Cleared the description"],
        "topic" => ["Set the topic to {n}", "Changed the topic to {n}", "Cleared the topic"],
        "code" => ["With code {n}", "Changed the code from {o} to {n}", "With code {o}"],
        "channel_id" if (40..=42).contains(&action) => ["For channel {n}", "For channel {n}", "For channel {o}"],
        "channel_id" if (50..=52).contains(&action) => ["With channel {n}", "Changed the channel to {n}", "With channel {o}"],
        "channel_id" => ["Set the channel to {n}", "Set the channel to {n}", "Removed the channel"],
        "max_age" => ["Which expires after {n}", "Which expires after {n}", "Which expired after {o}"],
        "max_uses" => ["Which expires after {n} uses", "Which expires after {n} uses", "Which expired after {o} uses"],
        "owner_id" => ["Passed ownership to {n}", "Passed ownership to {n}", "Removed the owner"],
        "afk_channel_id" => ["Set the inactive channel to {n}", "Set the inactive channel to {n}", "Cleared the inactive channel"],
        "afk_timeout" => ["Set the inactive timeout to {n}", "Set the inactive timeout to {n}", "Cleared the inactive timeout"],
        "system_channel_id" => ["Set the welcome notification channel to {n}", "Set the welcome notification channel to {n}", "Disabled the welcome notification messages"],
        "rules_channel_id" => ["Set the rules channel to {n}", "Set the rules channel to {n}", "Cleared the rules channel"],
        "public_updates_channel_id" => ["Set the Community Server updates channel to {n}", "Set the Community Server updates channel to {n}", "Cleared the Community Server updates channel"],
        "widget_channel_id" => ["Set the widget channel to {n}", "Set the widget channel to {n}", "Removed the widget channel"],
        "vanity_url_code" => ["Set the Custom Invite Link to {n}", "Set the Custom Invite Link to {n}", "Removed the Custom Invite Link"],
        "verification_level" => ["Set the server verification level to {n}", "Set the server verification level to {n}", "Cleared the server verification level"],
        "default_message_notifications" => ["Set the default message notification setting to {n}", "Set the default message notification setting to {n}", "Cleared the default message notification setting"],
        "preferred_locale" => ["Set the preferred locale to {n}", "Set the preferred locale to {n}", "Cleared the preferred locale"],
        "bitrate" => ["Set the bitrate to {n}", "Changed the bitrate to {n}", "Cleared the bitrate"],
        "user_limit" => ["Set the user limit to {n}", "Changed the user limit to {n}", "Removed the user limit"],
        "video_quality_mode" => ["Set the video quality mode to {n}", "Set the video quality mode to {n}", "Cleared the video quality mode"],
        "rtc_region" => ["Set the region override to {n}", "Changed the region override from {o} to {n}", "Removed the region override"],
        "position" => ["In position {n}", "Moved from {o} to {n}", "Was in position {o}"],
        "color" => ["Set the color to {n}", "Set the color to {n}", "With no color"],
        "colors" => ["Set the gradient to {n}", "Set the gradient to {n}", "With no gradient"],
        "unicode_emoji" => ["Set the unicode emoji {n}", "Set the unicode emoji {n}", "Removed the unicode emoji {o}"],
        "icon_hash" => ["Set the icon", "Set the icon", "Removed the icon"],
        "banner_hash" => ["Set the server banner", "Set the server banner", "Removed the server banner"],
        "splash_hash" => ["Set the server invite background", "Set the server invite background", "Removed the server invite background"],
        "discovery_splash_hash" => ["Set the Server Discovery background", "Set the Server Discovery background", "Removed the Server Discovery background"],
        "avatar_hash" => ["Changed the avatar", "Changed the avatar", "Removed the avatar"],
        "image_hash" => ["Set the cover image", "Set the cover image", "Removed the cover image"],
        "communication_disabled_until" => ["Set timeout for user until {n}", "Set timeout for user until {n}", "Removed timeout"],
        "prune_delete_days" => ["For {n} of inactivity", "For {n} of inactivity", "For {o} of inactivity"],
        "expire_behavior" => ["Set the expired sub behavior to {n}", "Set the expired sub behavior to {n}", "Cleared the expired sub behavior"],
        "expire_grace_period" => ["Set the expire grace period to {n}", "Set the expire grace period to {n}", "Cleared the expire grace period"],
        "privacy_level" => ["Set the privacy level to {n}", "Set the privacy level to {n}", "Cleared the privacy level"],
        "scheduled_start_time" => ["Set the start time to {n}", "Set the start time to {n}", "Reset the start time"],
        "scheduled_end_time" => ["Set the end time to {n}", "Set the end time to {n}", "Reset the end time"],
        "location" => ["Set the location to {n}", "Set the location to {n}", "Removed the location"],
        "recurrence_rule" => ["Updated the recurrence", "Updated the recurrence", "Removed the recurrence"],
        "tags" => ["With the tags {n}", "Changed the tags from {o} to {n}", "Removed the tags {o}"],
        "volume" => ["With the volume set to {n}", "Changed the volume from {o} to {n}", "With the volume set to {o}"],
        "emoji_name" => ["With the emoji {n}", "Changed the emoji from {o} to {n}", "Removed the emoji {o}"],
        "event_type" => ["Set the event type to {n}", "Set the event type to {n}", "Cleared the event type"],
        "trigger_type" => ["Set the trigger type to {n}", "Set the trigger type to {n}", "Cleared the trigger type"],
        "actions" => ["Set actions to {n}", "Set actions to {n}", "Cleared the actions"],
        "exempt_roles" => ["Set exempt roles to {n}", "Set exempt roles to {n}", "Cleared the exempt roles"],
        "exempt_channels" => ["Set exempt channels to {n}", "Set exempt channels to {n}", "Cleared the exempt channels"],
        "$add_keyword_filter" => ["Added keywords {n}"; 3],
        "$remove_keyword_filter" => ["Removed keywords {n}"; 3],
        "$add_regex_patterns" => ["Added regex patterns {n}"; 3],
        "$remove_regex_patterns" => ["Removed regex patterns {n}"; 3],
        "$add_allow_list" => ["Added allow list keywords {n}"; 3],
        "$remove_allow_list" => ["Removed allow list keywords {n}"; 3],
        _ => return None,
    })
}

fn whole(v: &Option<Value>) -> Option<u64> {
    v.as_ref().and_then(|v| v.as_u64().or_else(|| v.as_str()?.parse().ok()))
}

// Discord's own words for a number that turns something off or lifts a limit.
fn unlimited(key: &str, action: u16, to: u64) -> Option<&'static str> {
    Some(match (key, to) {
        ("max_age", 0) => "Which never expires",
        ("max_uses", 0) => "Which has unlimited uses",
        ("color", 0) => "With no color",
        ("rate_limit_per_user", 0) => "Disabled slowmode",
        ("default_thread_rate_limit_per_user", 0) => "Disabled default thread slowmode",
        ("mfa_level", 0) => "Disabled two-factor authentication requirement",
        ("mfa_level", 1) => "Enabled two-factor authentication requirement",
        ("explicit_content_filter", 0) => "Disabled the explicit content filter",
        ("explicit_content_filter", 1) => "Set the explicit content filter to scan messages from members without a role",
        ("explicit_content_filter", 2) => "Set the explicit content filter to scan messages from all members",
        ("status", 4) if (100..=102).contains(&action) => "Canceled this event",
        _ => return None,
    })
}

fn plain(text: impl Into<String>) -> Line {
    Line { words: vec![Seg::Text(text.into())], under: Vec::new() }
}

// "Granted 3 permissions for Moderators", with the three under it.
fn permissions(verb: &str, bits: u64, who: Option<&str>) -> Option<Line> {
    let names: Vec<String> = perms::names(bits).into_iter().map(str::to_owned).collect();
    if bits == 0 {
        return None;
    }
    // A bit newer than the list still counts.
    let mut words = vec![Seg::Name(verb.to_owned()), Seg::Text(format!(" {}", count(u64::from(bits.count_ones()), "permission", "permissions")))];
    if let Some(who) = who {
        words.extend([Seg::Text(" for ".into()), Seg::Name(who.to_owned())]);
    }
    Some(Line { words, under: names })
}

// Allow and deny together: what was granted, denied, or put back to the role's own.
fn overrides(e: &Entry, who: &str) -> Vec<Line> {
    let bits = |key: &str| e.changes.iter().filter(|c| c.key == key).fold(None, |all: Option<(u64, u64)>, c| Some((all.map_or(whole(&c.old).unwrap_or(0), |a| a.0), whole(&c.new).unwrap_or(0)))).unwrap_or((0, 0));
    let ((allowed, allow), (denied, deny)) = (bits("allow"), bits("deny"));
    let reset = ((allowed & !allow) | (denied & !deny)) & !(allow | deny);
    [permissions("Granted", allow & !allowed, Some(who)), permissions("Denied", deny & !denied, Some(who)), permissions("Reset", reset, Some(who))].into_iter().flatten().collect()
}

// A command's permission for one role, member or channel; the change's key is that id.
fn command_permission(c: &Change, d: &Directory) -> Line {
    let v = c.new.as_ref().or(c.old.as_ref()).unwrap_or(&Value::Null);
    let id = v["id"].as_str().or(Some(c.key.as_str()));
    let who = match v["type"].as_u64() {
        Some(1) => d.role(id, None),
        Some(3) => d.channel(id, None),
        _ => d.user(id),
    };
    let verb = match c.new.as_ref().filter(|n| !n.is_null()) {
        None => "Removed override for ",
        Some(n) if n["permission"].as_bool() == Some(true) => "Granted permission for ",
        Some(_) => "Denied permission for ",
    };
    Line { words: vec![Seg::Text(verb.into()), Seg::Name(who)], under: Vec::new() }
}

fn one(c: &Change, action: u16, d: &Directory) -> Line {
    if let (Some(on), Some((yes, no))) = (c.new.as_ref().or(c.old.as_ref()).and_then(Value::as_bool), switched(&c.key, action)) {
        return plain(if on { yes } else { no });
    }
    if let Some(words) = whole(&c.new).and_then(|to| unlimited(&c.key, action, to)) {
        return plain(words);
    }
    let say = |v: &Option<Value>| v.as_ref().and_then(|v| values::value(&c.key, v, action, d));
    let (old, new) = (say(&c.old), say(&c.new));
    let label = values::label(&c.key, action);
    // Only a label that starts a sentence of ours loses its capital: "2FA" and the like keep theirs.
    let label = if label.chars().nth(1).is_some_and(char::is_lowercase) { label.to_lowercase() } else { label };
    let generic = [format!("Set the {label} to {{n}}"), format!("Changed the {label} from {{o}} to {{n}}"), format!("Cleared the {label}")];
    let known = phrases(&c.key, action);
    let at = match (&old, &new) {
        (None, Some(_)) => 0,
        (Some(_), Some(_)) => 1,
        (_, None) => 2,
    };
    let template = known.map_or(generic[at].as_str(), |k| k[at]);
    Line { words: fill(template, old.as_deref().unwrap_or_default(), new.as_deref().unwrap_or_default()), under: Vec::new() }
}

pub fn lines(e: &Entry, d: &Directory) -> Vec<Line> {
    let mut out = Vec::new();
    if (13..=15).contains(&e.action) {
        out.extend(overrides(e, &e.override_target(d)));
    }
    for c in &e.changes {
        match c.key.as_str() {
            "id" | "guild_id" => {}
            _ if e.action == 121 => out.push(command_permission(c, d)),
            "allow" | "deny" | "type" if (13..=15).contains(&e.action) => {}
            "permissions" => {
                let (old, new) = (whole(&c.old).unwrap_or(0), whole(&c.new).unwrap_or(0));
                out.extend([permissions("Granted", new & !old, None), permissions("Denied", old & !new, None)].into_iter().flatten());
            }
            "$add" | "$remove" => {
                let names = role_names(c);
                let verb = if c.key == "$add" { "Added" } else { "Removed" };
                out.push(Line { words: vec![Seg::Name(verb.into()), Seg::Text(format!(" {}", count(names.len() as u64, "role", "roles")))], under: names });
            }
            _ => out.push(one(c, e.action, d)),
        }
    }
    if let Some(status) = e.option("status").filter(|s| e.action == 192 && !s.is_empty()) {
        out.push(Line { words: fill("Set to {n}", "", status), under: Vec::new() });
    }
    if let Some(rule) = e.option("auto_moderation_rule_name").filter(|_| (143..=146).contains(&e.action)) {
        out.push(Line { words: fill("Detected by rule {n}", "", rule), under: Vec::new() });
    }
    if let Some(reason) = &e.reason {
        out.push(Line { words: fill("With reason {n}", "", reason), under: Vec::new() });
    }
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn said(action: u16, changes: Value, options: Value) -> Vec<(String, Vec<String>)> {
        let mut d = Directory::default();
        d.roles.insert("r1".into(), "Moderators".into());
        d.channels.insert("c1".into(), "general".into());
        let entry = super::super::parse_entry(&json!({ "id": "9", "action_type": action, "user_id": "u1", "changes": changes, "options": options, "reason": "cleanup" })).unwrap();
        let text = |l: Line| (l.words.iter().map(|s| match s { Seg::Text(t) | Seg::Name(t) => t.as_str() }).collect::<String>(), l.under);
        lines(&entry, &d).into_iter().map(text).collect()
    }

    fn first(action: u16, change: Value) -> String {
        said(action, json!([change]), json!({})).remove(0).0
    }

    #[test]
    fn a_change_reads_as_discords_sentence() {
        assert_eq!(first(1, json!({ "key": "name", "old_value": "A", "new_value": "Night Shift" })), "Set the server name to Night Shift");
        assert_eq!(first(11, json!({ "key": "name", "old_value": "a", "new_value": "b" })), "Changed the name from a to b");
        assert_eq!(first(11, json!({ "key": "topic", "old_value": "a" })), "Cleared the topic");
        assert_eq!(first(40, json!({ "key": "max_age", "new_value": 86400 })), "Which expires after 1 day");
        assert_eq!(first(40, json!({ "key": "max_age", "new_value": 0 })), "Which never expires");
        assert_eq!(first(40, json!({ "key": "temporary", "new_value": true })), "With temporary on");
        assert_eq!(first(1, json!({ "key": "system_channel_id", "new_value": "c1" })), "Set the welcome notification channel to #general");
        assert_eq!(first(1, json!({ "key": "some_new_thing", "old_value": 1, "new_value": 2 })), "Changed the some new thing from 1 to 2");
    }

    #[test]
    fn overrides_say_who_and_list_the_permissions() {
        let got = said(14, json!([{ "key": "allow", "old_value": "2", "new_value": "4" }, { "key": "deny", "old_value": "8", "new_value": "2048" }]), json!({ "id": "r1", "type": "0" }));
        assert_eq!(got[0], ("Granted 1 permission for Moderators".into(), vec!["Ban members".into()]));
        assert_eq!(got[1].0, "Denied 1 permission for Moderators");
        assert_eq!(got[2].0, "Reset 2 permissions for Moderators");
        assert_eq!(got[3].0, "With reason cleanup");
        // Moved from allowed to denied is a denial, not a reset too.
        let moved = said(14, json!([{ "key": "allow", "old_value": "4", "new_value": "0" }, { "key": "deny", "old_value": "0", "new_value": "4" }]), json!({ "id": "r1", "type": "0" }));
        assert_eq!(moved.len(), 2);
    }

    #[test]
    fn a_commands_permissions_name_the_role() {
        assert_eq!(first(121, json!({ "key": "r1", "new_value": { "id": "r1", "type": 1, "permission": false } })), "Denied permission for Moderators");
        assert_eq!(first(121, json!({ "key": "r1", "old_value": { "id": "r1", "type": 1, "permission": true } })), "Removed override for Moderators");
    }
}
