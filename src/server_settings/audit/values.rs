// What a changed field is called, and its value in words.
use serde_json::Value;

use super::{Directory, count};

const DAY: u64 = 24 * 3600;

pub(super) fn label(key: &str, action: u16) -> String {
    let known = match key {
        "name" => "Name",
        "topic" => "Topic",
        "description" => "Description",
        "nsfw" => "Age-restricted",
        "rate_limit_per_user" => "Slowmode",
        "default_thread_rate_limit_per_user" => "Post slowmode",
        "color" => "Color",
        "colors" => "Colors",
        "hoist" => "Shown separately",
        "mentionable" => "Mentionable",
        "nick" => "Nickname",
        "owner_id" => "Owner",
        "code" => "Code",
        "inviter_id" => "Made by",
        "afk_timeout" => "Inactive timeout",
        "afk_channel_id" => "Inactive channel",
        "system_channel_id" => "System messages channel",
        "rules_channel_id" => "Rules channel",
        "public_updates_channel_id" => "Community updates channel",
        "safety_alerts_channel_id" => "Safety alerts channel",
        "widget_channel_id" => "Widget channel",
        "widget_enabled" => "Widget",
        "channel_id" => "Channel",
        "role_ids" => "Roles",
        "communication_disabled_until" => "Timed out until",
        "verification_level" => "Verification level",
        "explicit_content_filter" => "Media content filter",
        "default_message_notifications" => "Default notifications",
        "mfa_level" => "2FA for moderator actions",
        "preferred_locale" => "Main language",
        "premium_progress_bar_enabled" => "Boost progress bar",
        "prune_delete_days" => "Inactive for",
        "max_uses" => "Max uses",
        "uses" => "Uses",
        "max_age" => "Expires after",
        "temporary" => "Temporary membership",
        "bitrate" => "Bitrate",
        "rtc_region" => "Region",
        "video_quality_mode" => "Video quality",
        "user_limit" => "User limit",
        "position" => "Position",
        "icon_hash" | "avatar_hash" | "image_hash" => "Image",
        "banner_hash" => "Banner",
        "splash_hash" => "Invite background",
        "unicode_emoji" => "Icon emoji",
        "vanity_url_code" => "Custom invite link",
        "mute" => "Server muted",
        "deaf" => "Server deafened",
        "archived" => "Closed",
        "locked" => "Locked",
        "invitable" => "Anyone can invite",
        "auto_archive_duration" | "default_auto_archive_duration" => "Hide after",
        "applied_tags" | "available_tags" => "Tags",
        "tags" => "Related emoji",
        "privacy_level" => "Who can listen",
        "scheduled_start_time" => "Starts",
        "scheduled_end_time" => "Ends",
        "status" => "Status",
        "entity_type" => "Where it happens",
        "recurrence_rule" => "Repeats",
        "location" => "Location",
        "enabled" => "Enabled",
        "event_type" => "Checks",
        "trigger_type" => "Filter",
        "trigger_metadata" => "What it catches",
        "actions" => "What it does",
        "exempt_roles" => "Allowed roles",
        "exempt_channels" => "Allowed channels",
        "volume" => "Volume",
        "emoji_name" | "emoji_id" => "Emoji",
        "enable_emoticons" => "Subscriber emoji",
        "expire_behavior" => "When a subscription ends",
        "expire_grace_period" => "Grace period",
        "type" if (10..=12).contains(&action) => "Channel type",
        "type" => "Type",
        "flags" => "Settings",
        _ => "",
    };
    if !known.is_empty() {
        return known.into();
    }
    let words = key.trim_start_matches('$').replace('_', " ");
    let words = words.strip_suffix(" id").unwrap_or(&words);
    let mut chars = words.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

fn duration(seconds: u64) -> String {
    match seconds {
        0 => "Off".into(),
        s if s % DAY == 0 => count(s / DAY, "day", "days"),
        s if s % 3600 == 0 => count(s / 3600, "hour", "hours"),
        s if s % 60 == 0 => count(s / 60, "minute", "minutes"),
        s => count(s, "second", "seconds"),
    }
}

fn listed(words: &[&'static str], at: u64) -> Option<String> {
    words.get(usize::try_from(at).ok()?).filter(|w| !w.is_empty()).map(|w| (*w).to_owned())
}

// The numbers Discord keeps for choices, as the choice.
fn choice(key: &str, action: u16, n: u64) -> Option<String> {
    match key {
        "verification_level" => listed(&["None", "Low", "Medium", "High", "Highest"], n),
        "explicit_content_filter" => listed(&["Don't scan", "Members without roles", "All members"], n),
        "default_message_notifications" => listed(&["All messages", "Only @mentions"], n),
        "mfa_level" => listed(&["Off", "On"], n),
        "video_quality_mode" => listed(&["", "Auto", "720p"], n),
        "expire_behavior" => listed(&["Remove role", "Kick"], n),
        "event_type" => listed(&["", "Messages", "Profiles"], n),
        "trigger_type" => listed(&["", "Custom words", "", "Spam", "Commonly flagged words", "Mentions", "Member profiles"], n),
        "privacy_level" => listed(&["", "Public", "Closed"], n),
        "entity_type" => listed(&["", "Stage channel", "Voice channel", "Somewhere else"], n),
        "status" if (100..=102).contains(&action) => listed(&["", "Scheduled", "Active", "Completed", "Canceled"], n),
        "type" if (10..=12).contains(&action) => match n {
            0 => Some("Text"),
            2 => Some("Voice"),
            4 => Some("Category"),
            5 => Some("Announcement"),
            13 => Some("Stage"),
            15 => Some("Forum"),
            16 => Some("Media"),
            _ => None,
        }
        .map(str::to_owned),
        _ => None,
    }
}

fn number(key: &str, action: u16, n: u64, raw: String) -> String {
    if let Some(words) = choice(key, action, n) {
        return words;
    }
    match key {
        "color" => format!("#{n:06X}"),
        "max_age" if n == 0 => "Never".into(),
        "max_uses" | "user_limit" if n == 0 => "No limit".into(),
        "afk_timeout" | "rate_limit_per_user" | "default_thread_rate_limit_per_user" | "max_age" => duration(n),
        "auto_archive_duration" | "default_auto_archive_duration" => duration(n * 60),
        "prune_delete_days" | "expire_grace_period" => count(n, "day", "days"),
        "bitrate" => format!("{} kbps", n / 1000),
        _ => raw,
    }
}

// An id, by the name of what it stands for.
fn named(key: &str, id: &str, d: &Directory) -> Option<String> {
    if key.contains("channel") {
        return Some(d.channel(Some(id), None));
    }
    if key.contains("role") {
        return Some(d.roles.get(id).cloned().unwrap_or_else(|| "Deleted role".into()));
    }
    matches!(key, "owner_id" | "inviter_id" | "user_id").then(|| d.users.get(id).cloned().unwrap_or_else(|| "Unknown user".into()))
}

fn moment(text: &str) -> Option<String> {
    let at = chrono::DateTime::parse_from_rfc3339(text).ok()?;
    Some(at.with_timezone(&chrono::Local).format(&format!("%b %-d, %Y at {}", crate::chat::time_format(false))).to_string())
}

// AutoMod's lists, an event's repeat: too much for one line, so how much of it there is.
fn summary(key: &str, items: usize) -> String {
    match key {
        "actions" => count(items as u64, "response", "responses"),
        _ => count(items as u64, "setting", "settings"),
    }
}

pub(super) fn value(key: &str, v: &Value, action: u16, d: &Directory) -> Option<String> {
    Some(match v {
        Value::Null => return None,
        Value::Bool(b) => if *b { "On" } else { "Off" }.into(),
        Value::Number(num) => num.as_u64().map_or_else(|| num.to_string(), |n| number(key, action, n, num.to_string())),
        Value::String(s) if s.is_empty() => return None,
        Value::String(_) if key.ends_with("_hash") => "An image".into(),
        Value::String(s) => named(key, s, d).or_else(|| moment(s)).unwrap_or_else(|| s.clone()),
        Value::Object(o) if key == "colors" => o.values().filter_map(Value::as_u64).map(|c| format!("#{c:06X}")).collect::<Vec<_>>().join(", "),
        Value::Object(o) => summary(key, o.values().filter(|v| !v.is_null() && v.as_array().is_none_or(|a| !a.is_empty())).count()),
        Value::Array(items) if items.is_empty() => "None".into(),
        Value::Array(items) => {
            let names: Vec<String> = items.iter().filter_map(|i| i["name"].as_str().map(str::to_owned).or_else(|| i.as_str().map(|id| named(key, id, d).unwrap_or_else(|| id.to_owned())))).collect();
            if names.is_empty() { summary(key, items.len()) } else { names.join(", ") }
        }
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn say(key: &str, v: Value, action: u16) -> Option<String> {
        let mut d = Directory::default();
        d.roles.insert("r1".into(), "Moderators".into());
        d.users.insert("u1".into(), "Mika".into());
        value(key, &v, action, &d)
    }

    #[test]
    fn choices_read_as_words() {
        assert_eq!(say("verification_level", json!(3), 1).as_deref(), Some("High"));
        assert_eq!(say("type", json!(13), 10).as_deref(), Some("Stage"));
        assert_eq!(say("max_age", json!(86400), 40).as_deref(), Some("1 day"));
        assert_eq!(say("max_age", json!(0), 40).as_deref(), Some("Never"));
        assert_eq!(say("bitrate", json!(64000), 11).as_deref(), Some("64 kbps"));
    }

    #[test]
    fn ids_read_as_names_and_never_as_json() {
        assert_eq!(say("exempt_roles", json!(["r1", "gone"]), 141).as_deref(), Some("Moderators, Deleted role"));
        assert_eq!(say("owner_id", json!("u1"), 1).as_deref(), Some("Mika"));
        assert_eq!(say("trigger_metadata", json!({ "keyword_filter": ["a"], "regex_patterns": [] }), 141).as_deref(), Some("1 setting"));
        assert_eq!(say("actions", json!([{ "type": 1 }, { "type": 2 }]), 141).as_deref(), Some("2 responses"));
        assert_eq!(say("icon_hash", json!("a1b2"), 1).as_deref(), Some("An image"));
    }

    #[test]
    fn unknown_fields_still_have_a_readable_name() {
        assert_eq!(label("some_new_thing_id", 1), "Some new thing");
    }
}
