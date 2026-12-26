// The Profiles page's drafts as plain data: what Discord has, what you've changed (named as the save bar
// names it), and the requests Save sends for exactly those changes, in Discord's order.

use serde_json::{Map, Value, json};

use crate::discord::{CDN, NameEffect, NameStyle};

pub(crate) const DISPLAY_NAME_MAX: usize = 32;
pub(crate) const NICK_MAX: usize = 32;
pub(crate) const PRONOUNS_MAX: usize = 40;
// Discord trials 300 behind an experiment (2026-08-user-bio-max-length); 190 until the server takes more.
pub(crate) const BIO_MAX: usize = 190;
// TODO: Discord's limit on an avatar's description wasn't found; this is the one it has for a picture in a message.
pub(crate) const AVATAR_ABOUT_MAX: usize = 1024;
pub(crate) const RECENT_AVATARS: usize = 6;

// The main profile, as saved or as drafted.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct MainProfile {
    pub display_name: String,
    pub pronouns: String,
    pub bio: String,
    pub accent: Option<u32>,
    // The server whose tag you wear.
    pub tag_guild: Option<String>,
    pub avatar: AvatarChoice,
    // Read out in place of the avatar.
    pub avatar_about: String,
    // The old-username badge is off your profile.
    pub hide_legacy: bool,
    pub looks: Looks,
}

// What you wear, each by the sku or style Discord keys it on.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Looks {
    pub name_style: Option<NameStyle>,
    pub decoration: Option<String>,
    pub effect: Option<String>,
    // Not edited here, but saving the effect sends every collectible you wear, so it is carried along.
    pub frame: Option<String>,
}

// Discord's DisplayNameEffect ids.
pub(crate) fn effect_id(effect: NameEffect) -> u32 {
    match effect {
        NameEffect::Solid => 1,
        NameEffect::Gradient => 2,
        NameEffect::Neon => 3,
        NameEffect::Toon => 4,
        NameEffect::Pop => 5,
        NameEffect::Glow => 6,
        NameEffect::Prism => 7,
        NameEffect::Gummy => 8,
    }
}

// What Save does to your avatar. What Discord has is always `Current`.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum AvatarChoice {
    #[default]
    Current,
    // A recent avatar, put back by its id with no new upload.
    Recent(String),
    Upload { picture: crate::crop_dialog::Picked, data: String },
    Removed,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ServerProfile {
    pub nick: String,
    pub pronouns: String,
    pub bio: String,
    // What Discord has, as an address; never a change.
    pub avatar_url: Option<String>,
    // What Save does to your avatar on this server.
    pub avatar: AvatarChoice,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RecentAvatar {
    pub id: String,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TagGuild {
    pub guild_id: String,
    pub name: String,
    pub tag: String,
    pub badge: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Field {
    DisplayName,
    Pronouns,
    Avatar,
    AvatarAbout,
    BannerColour,
    AboutMe,
    ServerTag,
    LegacyUsername,
    ServerNickname,
    ServerPronouns,
    ServerBio,
    ServerAvatar,
    NameStyle,
    Decoration,
    ProfileEffect,
}

impl Field {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Field::DisplayName => "Display name",
            Field::Pronouns | Field::ServerPronouns => "Pronouns",
            Field::Avatar => "Avatar",
            Field::AvatarAbout => "Avatar description",
            Field::BannerColour => "Banner colour",
            Field::AboutMe => "About me",
            Field::ServerTag => "Server tag",
            Field::LegacyUsername => "Legacy Username Badge",
            Field::ServerNickname => "Server nickname",
            Field::ServerBio => "Server about me",
            Field::ServerAvatar => "Server avatar",
            Field::NameStyle => "Display name style",
            Field::Decoration => "Avatar decoration",
            Field::ProfileEffect => "Profile effect",
        }
    }
}

// One call Save makes. Discord's order: the user, then the profile, then the server tag; on a server, the
// member, then the server profile.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Request {
    User(Value),
    Profile(Value),
    // A change to the account's settings proto.
    Setting(crate::settings::proto::Edit),
    ServerTag(Option<String>),
    Member { guild_id: String, body: Value },
    GuildProfile { guild_id: String, body: Value },
}

pub(crate) fn main_changes(saved: &MainProfile, draft: &MainProfile) -> Vec<Field> {
    [
        (Field::DisplayName, saved.display_name.trim() != draft.display_name.trim()),
        (Field::Pronouns, saved.pronouns.trim() != draft.pronouns.trim()),
        (Field::Avatar, draft.avatar != AvatarChoice::Current),
        (Field::AvatarAbout, saved.avatar_about.trim() != draft.avatar_about.trim()),
        (Field::BannerColour, saved.accent != draft.accent),
        (Field::AboutMe, saved.bio.trim_end() != draft.bio.trim_end()),
        (Field::ServerTag, saved.tag_guild != draft.tag_guild),
        (Field::LegacyUsername, saved.hide_legacy != draft.hide_legacy),
        (Field::NameStyle, saved.looks.name_style != draft.looks.name_style),
        (Field::Decoration, saved.looks.decoration != draft.looks.decoration),
        (Field::ProfileEffect, saved.looks.effect != draft.looks.effect),
    ]
    .into_iter()
    .filter_map(|(field, changed)| changed.then_some(field))
    .collect()
}

pub(crate) fn server_changes(saved: &ServerProfile, draft: &ServerProfile) -> Vec<Field> {
    [
        (Field::ServerNickname, saved.nick.trim() != draft.nick.trim()),
        (Field::ServerAvatar, draft.avatar != AvatarChoice::Current),
        (Field::ServerPronouns, saved.pronouns.trim() != draft.pronouns.trim()),
        (Field::ServerBio, saved.bio.trim_end() != draft.bio.trim_end()),
    ]
        .into_iter()
        .filter_map(|(field, changed)| changed.then_some(field))
        .collect()
}

pub(crate) fn main_requests(saved: &MainProfile, draft: &MainProfile) -> Vec<Request> {
    let changes = main_changes(saved, draft);
    let mut user = Map::new();
    let mut profile = Map::new();
    let mut tag = None;
    let mut setting = None;
    for field in changes {
        match field {
            Field::DisplayName => {
                user.insert("global_name".into(), text_or_null(&draft.display_name));
            }
            Field::Avatar => match &draft.avatar {
                AvatarChoice::Recent(id) => {
                    user.insert("avatar_id".into(), json!(id));
                }
                AvatarChoice::Upload { data, .. } => {
                    user.insert("avatar".into(), json!(data));
                }
                AvatarChoice::Removed => {
                    user.insert("avatar".into(), Value::Null);
                }
                AvatarChoice::Current => {}
            },
            Field::AvatarAbout => {
                user.insert("avatar_description".into(), text_or_null(&draft.avatar_about));
            }
            // Not verified: Discord clearing pronouns and bio with an empty string rather than null.
            Field::Pronouns => {
                profile.insert("pronouns".into(), json!(draft.pronouns.trim()));
            }
            Field::AboutMe => {
                profile.insert("bio".into(), json!(draft.bio.trim_end()));
            }
            Field::BannerColour => {
                profile.insert("accent_color".into(), json!(draft.accent));
            }
            Field::ServerTag => tag = Some(draft.tag_guild.clone()),
            Field::LegacyUsername => setting = Some(crate::settings::proto::hide_legacy_username(draft.hide_legacy)),
            Field::NameStyle => {
                let (font, effect, colors) = match &draft.looks.name_style {
                    Some(s) => (json!(s.font), json!(effect_id(s.effect)), json!(s.colors)),
                    None => (Value::Null, Value::Null, Value::Null),
                };
                user.insert("display_name_font_id".into(), font);
                user.insert("display_name_effect_id".into(), effect);
                user.insert("display_name_colors".into(), colors);
            }
            Field::Decoration => {
                user.insert("avatar_decoration_sku_id".into(), json!(draft.looks.decoration));
            }
            Field::ProfileEffect => {
                let worn: Vec<&String> = [draft.looks.effect.as_ref(), draft.looks.frame.as_ref()].into_iter().flatten().collect();
                profile.insert("collectibles_sku_ids".into(), json!(worn));
            }
            Field::ServerNickname | Field::ServerPronouns | Field::ServerBio | Field::ServerAvatar => {}
        }
    }
    let mut out = Vec::new();
    if !user.is_empty() {
        out.push(Request::User(Value::Object(user)));
    }
    if !profile.is_empty() {
        out.push(Request::Profile(Value::Object(profile)));
    }
    out.extend(setting.map(Request::Setting));
    out.extend(tag.map(Request::ServerTag));
    out
}

pub(crate) fn server_requests(guild_id: &str, saved: &ServerProfile, draft: &ServerProfile) -> Vec<Request> {
    let changes = server_changes(saved, draft);
    let mut out = Vec::new();
    // Not verified: an empty nick sent as null resetting it to your display name.
    let mut member = Map::new();
    if changes.contains(&Field::ServerNickname) {
        member.insert("nick".into(), text_or_null(&draft.nick));
    }
    match &draft.avatar {
        AvatarChoice::Upload { data, .. } => member.insert("avatar".into(), json!(data)),
        AvatarChoice::Removed => member.insert("avatar".into(), Value::Null),
        AvatarChoice::Current | AvatarChoice::Recent(_) => None,
    };
    if !member.is_empty() {
        out.push(Request::Member { guild_id: guild_id.to_owned(), body: Value::Object(member) });
    }
    let mut profile = Map::new();
    if changes.contains(&Field::ServerPronouns) {
        profile.insert("pronouns".into(), json!(draft.pronouns.trim()));
    }
    if changes.contains(&Field::ServerBio) {
        profile.insert("bio".into(), json!(draft.bio.trim_end()));
    }
    if !profile.is_empty() {
        out.push(Request::GuildProfile { guild_id: guild_id.to_owned(), body: Value::Object(profile) });
    }
    out
}

// "Display name, About me": what the save bar says changed.
pub(crate) fn changed_names(fields: &[Field]) -> String {
    fields.iter().map(|f| f.label()).collect::<Vec<_>>().join(", ")
}

fn text_or_null(text: &str) -> Value {
    let text = text.trim();
    if text.is_empty() { Value::Null } else { json!(text) }
}

// From `GET /users/{id}/profile`.
// Not verified: `user.avatar_description`, `user.primary_guild.identity_guild_id` on this endpoint's user, and `user_profile.accent_color`.
pub(crate) fn main_from(body: &Value, hide_legacy: bool) -> MainProfile {
    let (user, profile) = (&body["user"], &body["user_profile"]);
    let guild = &user["primary_guild"];
    let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
    MainProfile {
        display_name: text(&user["global_name"]),
        pronouns: text(&profile["pronouns"]),
        bio: profile["bio"].as_str().or(user["bio"].as_str()).unwrap_or_default().to_owned(),
        accent: profile["accent_color"].as_u64().or(user["accent_color"].as_u64()).map(|c| c as u32),
        tag_guild: guild["identity_guild_id"].as_str().filter(|_| guild["identity_enabled"].as_bool() != Some(false)).map(str::to_owned),
        avatar: AvatarChoice::Current,
        avatar_about: text(&user["avatar_description"]),
        hide_legacy,
        looks: looks_from(body),
    }
}

// What you wear on `GET /users/{id}/profile`: the style and decoration on the user, the effect and frame in
// the profile's `collectibles[]`.
// Not verified: `user.avatar_decoration_data.sku_id` and `user_profile.collectibles` on this endpoint.
fn looks_from(body: &Value) -> Looks {
    let user = &body["user"];
    let worn = |kind: u64| {
        body["user_profile"]["collectibles"].as_array()?.iter().filter(|c| c["type"].as_u64() == Some(kind)).find_map(|c| c["sku_id"].as_str().map(str::to_owned))
    };
    Looks {
        name_style: crate::discord::parse_user(user).name_style,
        decoration: user["avatar_decoration_data"]["sku_id"].as_str().map(str::to_owned),
        effect: worn(COLLECTIBLE_EFFECT),
        frame: worn(COLLECTIBLE_FRAME),
    }
}

// Discord's collectible types.
const COLLECTIBLE_EFFECT: u64 = 1;
const COLLECTIBLE_FRAME: u64 = 3;

// The old username the profile carries, if it has one.
// Not verified: `legacy_username` at the top of this endpoint's body (Discord's client reads it there).
pub(crate) fn legacy_username_from(body: &Value) -> Option<String> {
    body["legacy_username"].as_str().filter(|n| !n.is_empty()).map(str::to_owned)
}

// From `GET /users/{id}/profile?guild_id=…`.
// Not verified: `guild_member.nick`, `guild_member.avatar` and `guild_member_profile.{pronouns,bio}` on this endpoint.
pub(crate) fn server_from(body: &Value, guild_id: &str) -> ServerProfile {
    let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
    let avatar_url = body["guild_member"]["avatar"].as_str().zip(body["user"]["id"].as_str()).map(|(hash, user)| format!("{CDN}/guilds/{guild_id}/users/{user}/avatars/{hash}.png?size=128"));
    ServerProfile { nick: text(&body["guild_member"]["nick"]), pronouns: text(&body["guild_member_profile"]["pronouns"]), bio: text(&body["guild_member_profile"]["bio"]), avatar_url, avatar: AvatarChoice::Current }
}

pub(crate) fn recent_from(body: &Value, user_id: &str) -> Vec<RecentAvatar> {
    body["avatars"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| {
            let (id, hash) = (a["id"].as_str()?, a["storage_hash"].as_str()?);
            Some(RecentAvatar { id: id.to_owned(), url: format!("{CDN}/avatars/{user_id}/archived/{id}/{hash}.png?size=128") })
        })
        .take(RECENT_AVATARS)
        .collect()
}

pub(crate) fn tag_from(body: &Value, guild_id: &str, name: &str) -> Option<TagGuild> {
    let tag = body["tag"].as_str().filter(|t| !t.is_empty())?;
    let badge = body["badge"].as_str().map(|b| format!("{CDN}/clan-badges/{guild_id}/{b}.png?size=32"));
    Some(TagGuild { guild_id: guild_id.to_owned(), name: name.to_owned(), tag: tag.to_owned(), badge })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved() -> MainProfile {
        MainProfile { display_name: "Juno".into(), pronouns: String::new(), bio: "Plays support.".into(), accent: Some(0x3498DB), tag_guild: Some("g1".into()), avatar: AvatarChoice::Current, hide_legacy: false, looks: Looks::default(), avatar_about: String::new() }
    }

    #[test]
    fn only_real_changes_count() {
        let base = saved();
        assert!(main_changes(&base, &base).is_empty());
        let mut draft = base.clone();
        draft.display_name = " Juno ".into();
        draft.bio = "Plays support.\n".into();
        assert!(main_changes(&base, &draft).is_empty(), "whitespace alone isn't a change");
        draft.display_name = "Juniper".into();
        draft.accent = None;
        draft.avatar = AvatarChoice::Recent("a1".into());
        draft.hide_legacy = true;
        assert_eq!(main_changes(&base, &draft), [Field::DisplayName, Field::Avatar, Field::BannerColour, Field::LegacyUsername]);
        assert_eq!(changed_names(&main_changes(&base, &draft)), "Display name, Avatar, Banner colour, Legacy Username Badge");
        let server = ServerProfile { nick: "J".into(), ..Default::default() };
        assert_eq!(server_changes(&server, &ServerProfile { nick: "J".into(), pronouns: "she/her".into(), ..Default::default() }), [Field::ServerPronouns]);
    }

    #[test]
    fn save_sends_only_what_changed_to_its_endpoint_in_discords_order() {
        let base = saved();
        assert!(main_requests(&base, &base).is_empty());
        let mut draft = base.clone();
        draft.tag_guild = None;
        draft.bio = "Heals.".into();
        draft.display_name = "  ".into();
        draft.avatar = AvatarChoice::Recent("a1".into());
        draft.hide_legacy = true;
        assert_eq!(
            main_requests(&base, &draft),
            [Request::User(json!({ "global_name": null, "avatar_id": "a1" })), Request::Profile(json!({ "bio": "Heals." })), Request::Setting(crate::settings::proto::hide_legacy_username(true)), Request::ServerTag(None)]
        );
        let mut colour = base.clone();
        colour.accent = None;
        colour.avatar = AvatarChoice::Removed;
        assert_eq!(main_requests(&base, &colour), [Request::User(json!({ "avatar": null })), Request::Profile(json!({ "accent_color": null }))]);
        let server = ServerProfile::default();
        let draft = ServerProfile { nick: "Juno on night shift".into(), pronouns: "they/them".into(), ..Default::default() };
        assert_eq!(
            server_requests("g1", &server, &draft),
            [Request::Member { guild_id: "g1".into(), body: json!({ "nick": "Juno on night shift" }) }, Request::GuildProfile { guild_id: "g1".into(), body: json!({ "pronouns": "they/them" }) }]
        );
    }

    #[test]
    fn looks_save_as_discord_names_them() {
        let base = saved();
        let mut draft = base.clone();
        draft.looks = Looks {
            name_style: Some(NameStyle { font: 12, effect: NameEffect::Gradient, colors: vec![0xEFA831, 0xC0561D] }),
            decoration: Some("d1".into()),
            effect: Some("e1".into()),
            frame: Some("f1".into()),
        };
        assert_eq!(main_changes(&base, &draft), [Field::NameStyle, Field::Decoration, Field::ProfileEffect]);
        assert_eq!(
            main_requests(&base, &draft),
            [
                Request::User(json!({ "display_name_font_id": 12, "display_name_effect_id": 2, "display_name_colors": [0xEFA831, 0xC0561D], "avatar_decoration_sku_id": "d1" })),
                Request::Profile(json!({ "collectibles_sku_ids": ["e1", "f1"] })),
            ]
        );
        let mut worn = base.clone();
        worn.looks = draft.looks.clone();
        let mut cleared = worn.clone();
        cleared.looks = Looks { frame: Some("f1".into()), ..Default::default() };
        assert_eq!(
            main_requests(&worn, &cleared),
            [Request::User(json!({ "display_name_font_id": null, "display_name_effect_id": null, "display_name_colors": null, "avatar_decoration_sku_id": null })), Request::Profile(json!({ "collectibles_sku_ids": ["f1"] }))]
        );
    }

    #[test]
    fn what_you_wear_loads_from_your_profile() {
        let body = json!({
            "user": { "id": "u", "display_name_styles": { "font_id": 3, "effect_id": 5, "colors": [255] }, "avatar_decoration_data": { "asset": "a_x", "sku_id": "d9" } },
            "user_profile": { "collectibles": [{ "sku_id": "e2", "type": 1 }, { "sku_id": "f2", "type": 3 }] },
        });
        let looks = main_from(&body, false).looks;
        assert_eq!(looks.name_style, Some(NameStyle { font: 3, effect: NameEffect::Pop, colors: vec![255] }));
        assert_eq!((looks.decoration.as_deref(), looks.effect.as_deref(), looks.frame.as_deref()), (Some("d9"), Some("e2"), Some("f2")));
        assert_eq!(main_from(&json!({}), false).looks, Looks::default());
    }

    #[test]
    fn a_server_profile_sends_its_avatar_and_bio_to_the_right_endpoints() {
        let saved = ServerProfile::default();
        let draft = ServerProfile { nick: "Syrup Pat".into(), bio: "Hi.
".into(), avatar: AvatarChoice::Removed, ..Default::default() };
        assert_eq!(server_changes(&saved, &draft), [Field::ServerNickname, Field::ServerAvatar, Field::ServerBio]);
        assert_eq!(
            server_requests("g1", &saved, &draft),
            [Request::Member { guild_id: "g1".into(), body: json!({ "nick": "Syrup Pat", "avatar": null }) }, Request::GuildProfile { guild_id: "g1".into(), body: json!({ "bio": "Hi." }) }]
        );
        let body = json!({ "user": { "id": "u" }, "guild_member": { "nick": "Pat", "avatar": "h" }, "guild_member_profile": { "bio": "yo" } });
        let loaded = server_from(&body, "g1");
        assert_eq!((loaded.nick.as_str(), loaded.bio.as_str()), ("Pat", "yo"));
        assert_eq!(loaded.avatar_url, Some(format!("{CDN}/guilds/g1/users/u/avatars/h.png?size=128")));
    }

    #[test]
    fn loads_profile_avatars_and_tags() {
        let body = json!({ "user": { "global_name": "Juno", "primary_guild": { "identity_guild_id": "g1", "identity_enabled": true } }, "user_profile": { "bio": "hi", "pronouns": "she/her", "accent_color": 255 } });
        assert_eq!(main_from(&body, false), MainProfile { display_name: "Juno".into(), pronouns: "she/her".into(), bio: "hi".into(), accent: Some(255), tag_guild: Some("g1".into()), avatar: AvatarChoice::Current, hide_legacy: false, looks: Looks::default(), avatar_about: String::new() });
        assert_eq!(legacy_username_from(&json!({ "legacy_username": "juno#1234" })).as_deref(), Some("juno#1234"));
        assert_eq!(legacy_username_from(&json!({ "legacy_username": "" })), None);
        let avatars = json!({ "avatars": (0..8).map(|i| json!({ "id": format!("a{i}"), "storage_hash": "h" })).collect::<Vec<_>>() });
        let recent = recent_from(&avatars, "u");
        assert_eq!(recent.len(), RECENT_AVATARS);
        assert_eq!(recent[0].url, format!("{CDN}/avatars/u/archived/a0/h.png?size=128"));
        assert!(tag_from(&json!({ "tag": "" }), "g", "G").is_none());
        assert_eq!(tag_from(&json!({ "tag": "NITE" }), "g", "Night Shift").map(|t| t.tag), Some("NITE".into()));
    }
}
