// The guild tag's card: the badge and tag, the server it belongs to with its member count, and the way in:
// Go to Server for a server you're in, Join Server for one you aren't.
use gpui_kit::{AnyElement, Context, FontWeight, Point, Pixels, div, img, prelude::*, px};
use serde_json::Value;

use super::{ProfileCard, popovers::CardPop};
use crate::{
    Waffle,
    discord::CDN,
    palette,
    ui::{self},
};

const TAG_CARD_WIDTH: f32 = 260.;

// What a server's public profile says about it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TagServer {
    pub name: String,
    pub icon: Option<String>,
    pub members: Option<u64>,
}

// Not verified: the field names `name`, `icon_hash` and `member_count` on `GET /guilds/{id}/profile`.
pub(super) fn tag_server_from(body: &Value, guild_id: &str) -> TagServer {
    TagServer {
        name: body["name"].as_str().unwrap_or_default().to_owned(),
        icon: body["icon_hash"].as_str().map(|hash| format!("{CDN}/icons/{guild_id}/{hash}.png?size=64")),
        members: body["member_count"].as_u64(),
    }
}

// "2,418 members".
pub(super) fn members_label(count: u64) -> String {
    let digits = count.to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    format!("{out} {}", if count == 1 { "member" } else { "members" })
}

impl Waffle {
    // Opens the card at once from what the tag itself carries, then fills in the server's profile.
    pub(crate) fn open_tag_card(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let guild_id = self.profile_card.as_ref().and_then(|c| c.user.tag.as_ref()).and_then(|t| t.guild_id.clone());
        self.set_card_pop(CardPop::Tag { at, server: None, joining: false }, cx);
        let (Some(client), Some(guild_id)) = (self.client.clone(), guild_id) else { return };
        cx.spawn(async move |this, cx| {
            let Ok(body) = client.guild_profile(&guild_id).await else { return };
            let server = tag_server_from(&body, &guild_id);
            let _ = this.update(cx, |this, cx| this.fill_tag_card(server, cx));
        })
        // lint-allow(detached-task): a one-shot task that ends when its request answers, and it updates through a WeakEntity so a closed view drops the result
        .detach();
    }

    fn fill_tag_card(&mut self, found: TagServer, cx: &mut Context<Self>) {
        if let Some(CardPop::Tag { server, .. }) = self.profile_card.as_mut().and_then(|c| c.pop.as_mut()) {
            *server = Some(found);
            self.redraw_overlays(cx);
        }
    }

    fn join_tag_server(&mut self, guild_id: String, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        if let Some(CardPop::Tag { joining, .. }) = self.profile_card.as_mut().and_then(|c| c.pop.as_mut()) {
            *joining = true;
        }
        self.redraw_overlays(cx);
        cx.spawn(async move |this, cx| {
            let result = client.join_guild(&guild_id).await;
            let _ = this.update(cx, |this, cx| {
                if let Some(CardPop::Tag { joining, .. }) = this.profile_card.as_mut().and_then(|c| c.pop.as_mut()) {
                    *joining = false;
                }
                // Joined: the gateway adds the server, and the card turns into Go to Server.
                if let Err(error) = result {
                    this.show_toast(error, cx);
                }
                this.redraw_overlays(cx);
            });
        })
        // lint-allow(detached-task): a one-shot task that ends when its request answers, and it updates through a WeakEntity so a closed view drops the result
        .detach();
    }

    // The server of `id` when you're in it.
    fn joined_guild(&self, id: &str) -> Option<&crate::discord::Guild> {
        self.guilds.iter().find(|g| g.id == id)
    }

    pub(super) fn tag_card(&self, card: &ProfileCard, server: Option<&TagServer>, joining: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        let tag = card.user.tag.as_ref()?;
        let guild = tag.guild_id.as_deref().and_then(|id| self.joined_guild(id));
        let head = ui::row()
            .gap_2()
            .children(tag.badge.clone().map(|badge| img(badge).size_6().flex_none()))
            .child(div().text_size(ui::TEXT_LG).font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)).child(tag.text.clone()));
        let name = guild.map(|g| g.name.clone()).or_else(|| server.map(|s| s.name.clone())).filter(|n| !n.is_empty());
        let icon = guild.and_then(|g| g.icon.clone()).or_else(|| server.and_then(|s| s.icon.clone()));
        let place = name.map(|name| ui::row().gap_2().child(ui::server_tile(icon.as_deref(), &name, ui::AVATAR_SM, cx)).child(ui::line(name).text_color(palette::text(cx))));
        let members = server.and_then(|s| s.members).map(|n| div().text_size(ui::TEXT_SM).text_color(palette::muted(cx)).child(members_label(n)));
        let go = match (guild, tag.guild_id.clone()) {
            (Some(g), _) => {
                let id = g.id.clone();
                Some(ui::Button::new("tag-card-go").w_full().justify_center().child("Go to Server").on_click(cx.listener(move |this, _, window, cx| {
                    this.profile_card = None;
                    this.open_guild(Some(id.clone()), window, cx);
                })))
            }
            (None, Some(id)) => Some(ui::Button::new("tag-card-join").w_full().justify_center().disabled(joining).child("Join Server").on_click(cx.listener(move |this, _, _, cx| this.join_tag_server(id.clone(), cx)))),
            (None, None) => None,
        };
        Some(ui::col().w(px(TAG_CARD_WIDTH)).p_2().gap_3().child(head).children(place).children(members).children(go).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn member_counts_read_with_separators() {
        assert_eq!(members_label(1), "1 member");
        assert_eq!(members_label(999), "999 members");
        assert_eq!(members_label(2418), "2,418 members");
        assert_eq!(members_label(1_234_567), "1,234,567 members");
    }

    #[test]
    fn server_profile_reads_name_icon_and_count() {
        let found = tag_server_from(&serde_json::json!({ "name": "Waffle HQ", "icon_hash": "abc", "member_count": 2418 }), "g1");
        assert_eq!(found, TagServer { name: "Waffle HQ".into(), icon: Some(format!("{CDN}/icons/g1/abc.png?size=64")), members: Some(2418) });
        assert_eq!(tag_server_from(&serde_json::json!({}), "g1").members, None);
    }
}
