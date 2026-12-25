// The guild tag's card: the badge and tag, the server it belongs to with its member count, and the way in:
// Go to Server for a server you're in, Join Server for one you aren't.
use gpui_kit::{AnyElement, Context, FontWeight, IntoElement, Pixels, Point, SharedString, WeakEntity, div, img, prelude::*, px};
use serde_json::Value;

use crate::{
    Waffle,
    discord::{CDN, GuildTag, Method},
    palette,
    ui::{self},
};

const TAG_CARD_WIDTH: f32 = 260.;

// The card a tag's chip opens, over whatever it was clicked in.
pub(crate) struct OpenTag {
    tag: GuildTag,
    at: Point<Pixels>,
    server: Option<TagServer>,
    failed: Option<TagFailure>,
    joining: bool,
}

// A tag beside a name, which opens its server's card. `key` tells apart the chips of one tag.
pub(crate) fn tag_chip(tag: &GuildTag, key: &str, this: WeakEntity<Waffle>) -> impl IntoElement + use<> {
    let tag = tag.clone();
    let face = div().id(SharedString::from(format!("tag-chip-{key}"))).flex_none().cursor_pointer().hover(|s| s.opacity(0.8));
    ui::pressable(face, 0.97).child(crate::chat::guild_tag(&tag)).on_click(move |event, _, cx| {
        cx.stop_propagation();
        _ = this.update(cx, |this, cx| this.open_tag_card(tag.clone(), event.position(), cx));
    })
}

// What a server's public profile says about it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TagServer {
    pub name: String,
    pub icon: Option<String>,
    pub members: Option<u64>,
}

// Why the server's profile isn't there to show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TagFailure {
    // It keeps its profile to members.
    Private,
    Gone,
    Retry,
}

impl TagFailure {
    // `status` 0 is no answer at all.
    fn of(status: u16) -> Self {
        match status {
            403 => TagFailure::Private,
            404 => TagFailure::Gone,
            _ => TagFailure::Retry,
        }
    }

    fn words(self) -> (&'static str, Option<&'static str>) {
        match self {
            TagFailure::Private => ("Private Server", Some("The server has limited who can see this profile.")),
            TagFailure::Gone => ("Unknown Server", None),
            TagFailure::Retry => ("Unable to load server profile", None),
        }
    }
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
    pub(crate) fn open_tag_card(&mut self, tag: GuildTag, at: Point<Pixels>, cx: &mut Context<Self>) {
        let guild_id = tag.guild_id.clone();
        self.tag_card = Some(OpenTag { tag, at, server: None, failed: None, joining: false });
        self.redraw_overlays(cx);
        let (Some(client), Some(guild_id)) = (self.client.clone(), guild_id) else { return };
        cx.spawn(async move |this, cx| {
            let answer = client.call_raw(Method::GET, format!("/guilds/{guild_id}/profile"), None).await;
            let _ = this.update(cx, |this, cx| {
                let Some(open) = this.tag_card_of(&guild_id) else { return };
                match answer.map_err(|_| 0).and_then(|(status, body)| if (200..300).contains(&status) { Ok(body) } else { Err(status) }) {
                    Ok(body) => open.server = Some(tag_server_from(&body, &guild_id)),
                    Err(status) => open.failed = Some(TagFailure::of(status)),
                }
                this.redraw_overlays(cx);
            });
        })
        // lint-allow(detached-task): a one-shot task that ends when its request answers, and it updates through a WeakEntity so a closed view drops the result
        .detach();
    }

    // The open card while it is still for this server's tag: a late answer for another one is dropped.
    fn tag_card_of(&mut self, guild_id: &str) -> Option<&mut OpenTag> {
        self.tag_card.as_mut().filter(|open| open.tag.guild_id.as_deref() == Some(guild_id))
    }

    fn join_tag_server(&mut self, guild_id: String, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        if let Some(open) = self.tag_card_of(&guild_id) {
            open.joining = true;
        }
        self.redraw_overlays(cx);
        cx.spawn(async move |this, cx| {
            let result = client.join_guild(&guild_id).await;
            let _ = this.update(cx, |this, cx| {
                if let Some(open) = this.tag_card_of(&guild_id) {
                    open.joining = false;
                }
                // Joined: the gateway adds the server, and the card turns into Go to Server.
                if let Err(error) = result {
                    this.show_failure(crate::joining::refusal::line(&error), cx);
                }
                this.redraw_overlays(cx);
            });
        })
        // lint-allow(detached-task): a one-shot task that ends when its request answers, and it updates through a WeakEntity so a closed view drops the result
        .detach();
    }

    fn adopt_tag(&mut self, guild_id: String, cx: &mut Context<Self>) {
        let body = serde_json::json!({ "identity_guild_id": guild_id, "identity_enabled": true });
        self.tag_card = None;
        self.redraw_overlays(cx);
        self.rest(Method::PUT, "/users/@me/clan".into(), Some(body), |this, cx| this.show_toast("Server Tag updated", cx), cx);
    }

    // The server of `id` when you're in it.
    fn joined_guild(&self, id: &str) -> Option<&crate::discord::Guild> {
        self.guilds.iter().find(|g| g.id == id)
    }

    pub(crate) fn tag_card_overlay(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let open = self.tag_card.as_ref()?;
        let card = ui::PopoverContent::new(cx).on_mouse_down(gpui_kit::MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(self.tag_card_body(open, cx));
        Some(crate::overlays::backdrop("tag-card-backdrop", cx).child(ui::Popover::floating_at("tag-card", open.at, gpui_kit::Anchor::TopLeft, card)).into_any_element())
    }

    fn tag_card_body(&self, open: &OpenTag, cx: &mut Context<Self>) -> AnyElement {
        let OpenTag { tag, server, failed, joining, .. } = open;
        let (server, failed, joining) = (server.as_ref(), *failed, *joining);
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
                    this.tag_card = None;
                    this.open_guild(Some(id.clone()), window, cx);
                })))
            }
            (None, Some(id)) => Some(ui::Button::new("tag-card-join").w_full().justify_center().disabled(joining).child("Join Server").on_click(cx.listener(move |this, _, _, cx| this.join_tag_server(id.clone(), cx)))),
            (None, None) => None,
        };
        let trouble = failed.filter(|_| guild.is_none()).map(|failed| {
            let (title, line) = failed.words();
            let retry = (failed == TagFailure::Retry).then(|| {
                ui::Button::new("tag-card-retry").variant(ui::ButtonVariant::Link).child("Retry").on_click(cx.listener(|this, _, _, cx| {
                    if let Some(open) = this.tag_card.take() {
                        this.open_tag_card(open.tag, open.at, cx);
                    }
                }))
            });
            let words = ui::col().flex_1().child(div().text_color(palette::text(cx)).child(title)).children(line.map(|l| div().text_size(ui::TEXT_SM).text_color(palette::muted(cx)).child(l)));
            ui::row().gap_2().child(words).children(retry)
        });
        // A server you're in can lend you its tag, unless you wear it already.
        let mine = self.me.as_ref().and_then(|me| me.tag.as_ref()).and_then(|t| t.guild_id.as_deref());
        let adopt = guild.filter(|g| mine != Some(g.id.as_str())).map(|g| {
            let id = g.id.clone();
            ui::Button::new("tag-card-adopt").variant(ui::ButtonVariant::Secondary).w_full().justify_center().child("Adopt Tag").on_click(cx.listener(move |this, _, _, cx| this.adopt_tag(id.clone(), cx)))
        });
        // A private or missing server can't be joined.
        let go = go.filter(|_| guild.is_some() || !matches!(failed, Some(TagFailure::Private | TagFailure::Gone)));
        ui::col().w(px(TAG_CARD_WIDTH)).p_2().gap_3().child(head).children(place).children(members).children(trouble).children(ui_buttons(go, adopt)).into_any_element()
    }
}

fn ui_buttons(go: Option<ui::Button>, adopt: Option<ui::Button>) -> Option<gpui_kit::Div> {
    (go.is_some() || adopt.is_some()).then(|| ui::col().gap_2().children(go).children(adopt))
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
