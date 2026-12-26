// What a profile's ⋯ menu adds to the person's own: the switch between their main and server profile, and
// with Developer Mode on, links to copy.
use gpui_kit::{Context, Point};

use super::{FullTab, media::full_avatar, profile_key};
use crate::{
    Waffle,
    discord::User,
    icons::Glyph,
    menu::{Entry, item, submenu},
};

impl Waffle {
    // Offered only for someone who set up their profile in the open server.
    pub(super) fn which_profile_entry(&self, user: &User) -> Option<Entry> {
        let card = self.profile_card.as_ref().filter(|c| c.user.id == user.id)?;
        let guild_id = self.guild_id.clone()?;
        let served = self.profiles.peek(&profile_key(&user.id, Some(&guild_id))).filter(|p| p.per_server)?;
        let (label, target, place) = match card.guild_id {
            Some(_) => ("View Main Profile", *served.account?, None),
            None => ("View Per-server Profile", User { name: served.server_name.unwrap_or_else(|| user.name.clone()), avatar: served.server_avatar.unwrap_or_else(|| user.avatar.clone()), ..user.clone() }, Some(guild_id)),
        };
        let aka = format!("AKA {}", target.name);
        Some(item(label, move |this, _, cx: &mut Context<Self>| this.show_profile_in(target.clone(), place.clone(), Point::default(), Some(FullTab::Activity), cx)).icon(Glyph::UserCircle).hint(aka).entry())
    }

    pub(super) fn copy_profile_entries(&self, user: &User) -> Vec<Entry> {
        if !self.developer_mode {
            return Vec::new();
        }
        let banner = self.profile_card.as_ref().filter(|c| c.user.id == user.id).and_then(|c| c.profile.as_ref()?.banner.as_deref().map(full_banner));
        let copy = |label: &'static str, text: String| item(label, move |this, _, cx| this.copy_link(text.clone(), cx)).icon(Glyph::Link).entry();
        let mut links = vec![copy("Copy Profile Link", format!("https://discord.com/users/{}", user.id)), copy("Copy Avatar Image Link", full_avatar(&user.avatar))];
        links.extend(banner.map(|url| copy("Copy Banner Image Link", url)));
        vec![submenu("Copy User Info", links).icon(Glyph::Copy).entry()]
    }
}

fn full_banner(url: &str) -> String {
    url.replacen("size=600", "size=1024", 1)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_banner_link_is_the_large_one() {
        assert_eq!(super::full_banner("https://x/banners/1/a.png?size=600"), "https://x/banners/1/a.png?size=1024");
        assert_eq!(super::full_banner("https://x/a.png"), "https://x/a.png");
    }
}
