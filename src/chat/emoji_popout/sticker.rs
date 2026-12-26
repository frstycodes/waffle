// The card a sticker in a message opens beside itself: the sticker, its name, the pack or server it's from, a star
// to keep it, and the way into its server when that takes anyone.
use gpui_kit::Stateful;
use serde_json::Value;

use super::*;
use crate::{
    chat::RowContext,
    discord::{Client, Method, Sticker},
    expression_favorites::Favorite,
    icons::Glyph,
};

const PICTURE: f32 = 80.;
const DISCOVERABLE: &str = "DISCOVERABLE";

pub(super) struct StickerCard {
    sticker: Sticker,
    from: From,
    joining: bool,
}

// Where a sticker is from.
#[derive(Clone, Debug, PartialEq)]
enum From {
    Looking,
    Pack(String),
    // A server you're in, by its id.
    Mine(String),
    // A server anyone can join.
    Open { id: String, name: String, icon: Option<String> },
    Hidden,
}

// Discord's answer to who owns a sticker. Only a discoverable server is worth showing: nobody can join another.
fn open_server(v: &Value) -> Option<From> {
    let discoverable = v["features"].as_array()?.iter().any(|f| f == DISCOVERABLE);
    let id = v["id"].as_str().filter(|_| discoverable)?.to_owned();
    let icon = v["icon"].as_str().map(|hash| format!("https://cdn.discordapp.com/icons/{id}/{hash}.png?size=96"));
    Some(From::Open { name: v["name"].as_str()?.to_owned(), icon, id })
}

// Not verified: these three answers' shapes come from Discord's client, not from a live request.
async fn look_up(client: &Client, sticker_id: &str) -> From {
    let get = async |path: String| client.call(Method::GET, path, None).await.ok();
    let sticker = get(format!("/stickers/{sticker_id}")).await;
    if let Some(pack) = sticker.as_ref().and_then(|s| s["pack_id"].as_str()) {
        let name = get(format!("/sticker-packs/{pack}")).await.and_then(|p| p["name"].as_str().map(str::to_owned));
        return name.map_or(From::Hidden, From::Pack);
    }
    get(format!("/stickers/{sticker_id}/guild")).await.as_ref().and_then(open_server).unwrap_or(From::Hidden)
}

fn origin(from: &From, here: Option<&str>, nitro: bool) -> SharedString {
    match from {
        From::Looking => "".into(),
        From::Pack(name) => format!("This is a {name} sticker.").into(),
        From::Mine(id) if Some(id.as_str()) == here && nitro => "This sticker is from this server. You can use it everywhere.".into(),
        From::Mine(id) if Some(id.as_str()) == here => "This sticker is from this server.".into(),
        From::Mine(_) if nitro => "This sticker is from one of your servers. Type its name in the chat bar to use it.".into(),
        From::Mine(_) => "This sticker is from one of your servers.".into(),
        From::Open { .. } if nitro => "Want to use this sticker everywhere? Join the server.".into(),
        From::Open { .. } => "Want to use this sticker? Join the server.".into(),
        From::Hidden => "This sticker is from a server that is either invite-only or unavailable.".into(),
    }
}

// A sticker in a message: its name on hover, its card on click.
pub(in crate::chat) fn sticker_card(el: Stateful<gpui_kit::Div>, sticker: Sticker, ctx: &RowContext) -> Stateful<gpui_kit::Div> {
    let bounds = std::rc::Rc::new(std::cell::Cell::new(None));
    let (measured, this) = (bounds.clone(), ctx.this.clone());
    let name = SharedString::from(sticker.name.clone());
    // lint-allow(unreachable-click): ui::pressable makes each sticker a Tab stop, and a feed of them would bury the message's own controls
    el.relative()
        .cursor_pointer()
        .child(gpui_kit::canvas(move |b, _, _| measured.set(Some(b)), |_, _, _, _| {}).absolute().size_full())
        .tooltip(ui::Tooltip::text(name))
        .on_click(move |event, _, cx| {
            cx.stop_propagation();
            let at = bounds.get().map_or(event.position(), crate::role_popout::beside);
            this.update(cx, |this, cx| this.open_sticker_popout(sticker.clone(), at, cx)).ok();
        })
}

impl Waffle {
    pub(crate) fn open_sticker_popout(&mut self, sticker: Sticker, at: Point<Pixels>, cx: &mut Context<Self>) {
        let mine = self.guilds.iter().find(|g| g.stickers.iter().any(|s| s.id == sticker.id)).map(|g| From::Mine(g.id.clone()));
        let pack = || self.sticker_packs.as_ref()?.as_ref().ok()?.iter().find(|p| p.stickers.iter().any(|s| s.id == sticker.id)).map(|p| From::Pack(p.name.clone()));
        let known = mine.or_else(pack);
        let id = sticker.id.clone();
        self.load_favorites(cx);
        self.emoji_popout = Some(EmojiPopout { shown: Shown::Sticker(StickerCard { sticker, from: known.clone().unwrap_or(From::Looking), joining: false }), at });
        cx.notify(); // lint-allow(global-notify): the card is drawn by Overlays, which only redraws with the app
        let Some(client) = self.client.clone().filter(|_| known.is_none()) else { return };
        cx.spawn(async move |this, cx| {
            let from = look_up(&client, &id).await;
            this.update(cx, |this, cx| {
                if let Some(card) = this.sticker_card_mut(&id) {
                    card.from = from;
                    this.redraw_overlays(cx);
                }
            })
            .ok();
        })
        // lint-allow(detached-task): up to two requests, then it ends
        .detach();
    }

    fn sticker_card_mut(&mut self, id: &str) -> Option<&mut StickerCard> {
        match &mut self.emoji_popout.as_mut()?.shown {
            Shown::Sticker(card) if card.sticker.id == id => Some(card),
            _ => None,
        }
    }

    fn join_sticker_server(&mut self, sticker_id: String, guild_id: String, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        let Some(card) = self.sticker_card_mut(&sticker_id).filter(|c| !c.joining) else { return };
        card.joining = true;
        self.redraw_overlays(cx);
        cx.spawn(async move |this, cx| {
            let result = client.join_guild(&guild_id).await;
            this.update(cx, |this, cx| {
                if let Some(card) = this.sticker_card_mut(&sticker_id) {
                    card.joining = false;
                }
                this.joined_from_popout(guild_id, result.map(|_| ()), cx);
            })
            .ok();
        })
        // lint-allow(detached-task): one join request, then it ends
        .detach();
    }

    pub(super) fn sticker_popout_card(&self, card: &StickerCard, cx: &mut Context<Self>) -> gpui_kit::Div {
        let words = ui::col()
            .flex_1()
            .gap_0p5()
            .child(ui::truncating("sticker-popout-name", card.sticker.name.clone()).font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)))
            .child(match card.from {
                From::Looking => ui::Spinner::new("sticker-popout-wait", palette::accent_ink(cx), 16.).into_any_element(),
                _ => div().text_size(ui::TEXT_SM).text_color(palette::muted(cx)).child(origin(&card.from, self.guild_id.as_deref(), self.my_account.premium_type > 0)).into_any_element(),
            });
        let favorite = Favorite::Sticker(card.sticker.id.clone());
        let kept = self.is_favorite(&favorite);
        let star = ui::Button::new("sticker-popout-star")
            .variant(ui::ButtonVariant::Secondary)
            .size(ui::ButtonSize::IconSm)
            .icon(Glyph::Star)
            .when(kept, |b| b.text_color(palette::accent_ink(cx)))
            .tooltip_text(if kept { "Remove from Favorites" } else { "Add to Favorites" })
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_favorite(favorite.clone(), cx)));
        let server = match &card.from {
            // lint-allow(render-scan): runs only while the card is open, once per redraw of the overlays
            From::Mine(id) if Some(id) != self.guild_id.as_ref() => self.guilds.iter().find(|g| g.id == *id).map(|g| (g.name.clone(), g.icon.clone(), None)),
            From::Open { id, name, icon } => Some((name.clone(), icon.clone(), Some(id.clone()))),
            _ => None,
        };
        let server = server.map(|(name, icon, join)| {
            let join = join.map(|guild_id| {
                let sticker_id = card.sticker.id.clone();
                ui::Button::new("sticker-popout-join").size(ui::ButtonSize::Sm).disabled(card.joining).child("Join Server").on_click(cx.listener(move |this, _, _, cx| this.join_sticker_server(sticker_id.clone(), guild_id.clone(), cx)))
            });
            ui::row().gap_2().child(ui::server_tile(icon.as_deref(), &name, 24., cx)).child(ui::truncating("sticker-popout-server", name).flex_1().text_size(ui::TEXT_SM).font_weight(FontWeight::MEDIUM)).children(join)
        });
        ui::col()
            .gap_3()
            .child(ui::row().items_start().gap_3().child(div().flex_none().child(crate::stickers::picture(&card.sticker, PICTURE, true))).child(words).child(star))
            .when_some(server, |card, server| card.child(ui::Separator::new().w_full()).child(server))
    }

    #[cfg(debug_assertions)]
    pub(crate) fn demo_sticker_popout(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(sticker) = self.feeds.get("general").and_then(|f| f.messages.iter().rev().find_map(|m| m.stickers.first())).cloned() else { return };
        self.open_sticker_popout(sticker.clone(), at, cx);
        if let Some(card) = self.sticker_card_mut(&sticker.id) {
            card.from = From::Open { id: "77".into(), name: "The Very Long Named Waffle Appreciation Society".into(), icon: None };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_a_server_anyone_can_join_is_shown() {
        let guild = |features: Value| json!({ "id": "9", "name": "Dumpling Hall", "icon": "ff", "features": features });
        let open = open_server(&guild(json!(["COMMUNITY", "DISCOVERABLE"])));
        assert_eq!(open, Some(From::Open { id: "9".into(), name: "Dumpling Hall".into(), icon: Some("https://cdn.discordapp.com/icons/9/ff.png?size=96".into()) }));
        assert_eq!(open_server(&guild(json!(["COMMUNITY"]))), None);
        assert_eq!(open_server(&json!({ "message": "Unknown Sticker" })), None);
    }

    #[test]
    fn the_card_says_where_a_sticker_is_from() {
        let mine = From::Mine("1".into());
        assert_eq!(origin(&mine, Some("1"), false), "This sticker is from this server.");
        assert_eq!(origin(&mine, Some("2"), false), "This sticker is from one of your servers.");
        assert_eq!(origin(&From::Pack("Hammy Ham".into()), None, false), "This is a Hammy Ham sticker.");
    }
}
