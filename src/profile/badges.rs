// Waffle's own drawing of Discord's badges, by Discord's id for each. design/badges/art.js draws them and export.mjs
// writes them to assets/badges. One Waffle hasn't drawn shows Discord's image.
use gpui_kit::SharedString;

use crate::discord::{Badge, Guild};

// Served to `img` by `icons::Assets`.
pub(crate) const ART: [(&str, &[u8]); 35] = [
    ("badges/active_developer.svg", include_bytes!("../../assets/badges/active_developer.svg")),
    ("badges/bug_hunter_level_1.svg", include_bytes!("../../assets/badges/bug_hunter_level_1.svg")),
    ("badges/bug_hunter_level_2.svg", include_bytes!("../../assets/badges/bug_hunter_level_2.svg")),
    ("badges/certified_moderator.svg", include_bytes!("../../assets/badges/certified_moderator.svg")),
    ("badges/early_supporter.svg", include_bytes!("../../assets/badges/early_supporter.svg")),
    ("badges/guild_booster_lvl1.svg", include_bytes!("../../assets/badges/guild_booster_lvl1.svg")),
    ("badges/guild_booster_lvl2.svg", include_bytes!("../../assets/badges/guild_booster_lvl2.svg")),
    ("badges/guild_booster_lvl3.svg", include_bytes!("../../assets/badges/guild_booster_lvl3.svg")),
    ("badges/guild_booster_lvl4.svg", include_bytes!("../../assets/badges/guild_booster_lvl4.svg")),
    ("badges/guild_booster_lvl5.svg", include_bytes!("../../assets/badges/guild_booster_lvl5.svg")),
    ("badges/guild_booster_lvl6.svg", include_bytes!("../../assets/badges/guild_booster_lvl6.svg")),
    ("badges/guild_booster_lvl7.svg", include_bytes!("../../assets/badges/guild_booster_lvl7.svg")),
    ("badges/guild_booster_lvl8.svg", include_bytes!("../../assets/badges/guild_booster_lvl8.svg")),
    ("badges/guild_booster_lvl9.svg", include_bytes!("../../assets/badges/guild_booster_lvl9.svg")),
    ("badges/hypesquad.svg", include_bytes!("../../assets/badges/hypesquad.svg")),
    ("badges/hypesquad_house_1.svg", include_bytes!("../../assets/badges/hypesquad_house_1.svg")),
    ("badges/hypesquad_house_2.svg", include_bytes!("../../assets/badges/hypesquad_house_2.svg")),
    ("badges/hypesquad_house_3.svg", include_bytes!("../../assets/badges/hypesquad_house_3.svg")),
    ("badges/legacy_username.svg", include_bytes!("../../assets/badges/legacy_username.svg")),
    ("badges/orb_profile_badge.svg", include_bytes!("../../assets/badges/orb_profile_badge.svg")),
    ("badges/partner.svg", include_bytes!("../../assets/badges/partner.svg")),
    ("badges/premium.svg", include_bytes!("../../assets/badges/premium.svg")),
    ("badges/premium_tenure_12_month_v2.svg", include_bytes!("../../assets/badges/premium_tenure_12_month_v2.svg")),
    ("badges/premium_tenure_1_month_v2.svg", include_bytes!("../../assets/badges/premium_tenure_1_month_v2.svg")),
    ("badges/premium_tenure_24_month_v2.svg", include_bytes!("../../assets/badges/premium_tenure_24_month_v2.svg")),
    ("badges/premium_tenure_36_month_v2.svg", include_bytes!("../../assets/badges/premium_tenure_36_month_v2.svg")),
    ("badges/premium_tenure_3_month_v2.svg", include_bytes!("../../assets/badges/premium_tenure_3_month_v2.svg")),
    ("badges/premium_tenure_60_month_v2.svg", include_bytes!("../../assets/badges/premium_tenure_60_month_v2.svg")),
    ("badges/premium_tenure_6_month_v2.svg", include_bytes!("../../assets/badges/premium_tenure_6_month_v2.svg")),
    ("badges/premium_tenure_72_month_v2.svg", include_bytes!("../../assets/badges/premium_tenure_72_month_v2.svg")),
    ("badges/quest_completed.svg", include_bytes!("../../assets/badges/quest_completed.svg")),
    ("badges/server_partnered.svg", include_bytes!("../../assets/badges/server_partnered.svg")),
    ("badges/server_verified.svg", include_bytes!("../../assets/badges/server_verified.svg")),
    ("badges/staff.svg", include_bytes!("../../assets/badges/staff.svg")),
    ("badges/verified_developer.svg", include_bytes!("../../assets/badges/verified_developer.svg")),
];

fn drawn(id: &str) -> Option<&'static str> {
    ART.iter().map(|(path, _)| *path).find(|path| path.strip_prefix("badges/").and_then(|p| p.strip_suffix(".svg")) == Some(id))
}

pub(super) fn picture(badge: &Badge) -> SharedString {
    drawn(&badge.id).map_or_else(|| badge.icon.clone().into(), SharedString::from)
}

// A server's verified or partnered mark, and its name.
pub(crate) fn server_mark(guild: &Guild) -> Option<(&'static str, &'static str)> {
    let (_, id, name) = [("VERIFIED", "server_verified", "Verified"), ("PARTNERED", "server_partnered", "Partnered")].into_iter().find(|(feature, ..)| guild.has_feature(feature))?;
    Some((drawn(id)?, name))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn badge(id: &str) -> Badge {
        Badge { id: id.into(), description: String::new(), icon: "https://cdn.discordapp.com/badge-icons/a.png".into(), link: None }
    }

    #[test]
    fn a_drawn_badge_wears_waffles_art_and_any_other_discords() {
        assert_eq!(picture(&badge("hypesquad_house_1")).as_ref(), "badges/hypesquad_house_1.svg");
        for id in ["gifting_rare", "orb_void", "april_fools_2026", "something_new", ""] {
            assert_eq!(picture(&badge(id)).as_ref(), "https://cdn.discordapp.com/badge-icons/a.png", "{id}");
        }
    }

    #[test]
    fn both_server_marks_are_drawn() {
        assert!(drawn("server_verified").is_some() && drawn("server_partnered").is_some());
    }
}
