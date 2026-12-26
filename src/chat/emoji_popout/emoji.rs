// The card an emoji in a message opens beside itself: the emoji large, its name, the server or app it's from, a star to
// keep it, the way into its server, and what else that server has.
use serde_json::Value;

use super::*;
use crate::{
    discord::{Client, Method},
    expression_favorites::Favorite,
    icons::Glyph,
    link_preview::grouped,
};

const FACE: f32 = 48.;
const DISCOVERABLE: &str = "DISCOVERABLE";
// How many of a server's other emoji Show More Emoji shows, and their size.
const MOST_OTHERS: usize = 12;
const OTHER: f32 = 32.;

pub(super) struct EmojiCard {
    emoji: Emoji,
    from: From,
    joining: bool,
    others: bool,
}

// Where an emoji is from.
#[derive(Clone, Debug, PartialEq)]
enum From {
    Everywhere,
    Looking,
    // A server you're in, by its id.
    Mine(String),
    // A server anyone can join.
    Open { id: String, name: String, icon: Option<String>, online: Option<u64>, emojis: Vec<Emoji> },
    App(String),
    Hidden,
}

// Discord's answer to who owns an emoji. Only a discoverable server is worth showing: nobody can join another.
fn source(v: &Value) -> Option<From> {
    if v["type"] == "APPLICATION" {
        return v["application"]["name"].as_str().map(|name| From::App(name.to_owned()));
    }
    let guild = &v["guild"];
    let discoverable = guild["features"].as_array()?.iter().any(|f| f == DISCOVERABLE);
    let id = guild["id"].as_str().filter(|_| discoverable)?.to_owned();
    let emojis = guild["emojis"].as_array().into_iter().flatten();
    Some(From::Open {
        name: guild["name"].as_str()?.to_owned(),
        icon: guild["icon"].as_str().map(|hash| format!("https://cdn.discordapp.com/icons/{id}/{hash}.png?size=96")),
        online: guild["approximate_presence_count"].as_u64(),
        emojis: emojis.filter_map(|e| Some(Emoji { id: Some(e["id"].as_str()?.to_owned()), name: e["name"].as_str()?.to_owned(), animated: e["animated"] == true })).collect(),
        id,
    })
}

// Not verified: the answer's shape comes from Discord's client, not from a live request.
async fn look_up(client: &Client, id: &str) -> From {
    client.call(Method::GET, format!("/emojis/{id}/source"), None).await.ok().as_ref().and_then(source).unwrap_or(From::Hidden)
}

fn origin(from: &From, here: Option<&str>, nitro: bool) -> SharedString {
    match from {
        From::Looking => "".into(),
        From::Everywhere => "A default emoji. You can use this emoji everywhere on Discord.".into(),
        From::Mine(id) if Some(id.as_str()) == here && nitro => "This emoji is from this server. You can use it everywhere.".into(),
        From::Mine(id) if Some(id.as_str()) == here => "This emoji is from this server.".into(),
        From::Mine(_) if nitro => "This emoji is from one of your servers. Type its name in the chat bar to use it.".into(),
        From::Mine(_) => "This emoji is from one of your servers.".into(),
        From::Open { .. } if nitro => "Want to use this emoji everywhere? Join the server.".into(),
        From::Open { .. } => "Want to use this emoji? Join the server.".into(),
        From::App(name) => format!("This emoji is from the {name} app").into(),
        From::Hidden => "This emoji is from a server that is either invite-only or unavailable.".into(),
    }
}

impl Waffle {
    pub(crate) fn open_emoji_popout(&mut self, emoji: Emoji, at: Point<Pixels>, cx: &mut Context<Self>) {
        let mine = |id: &String| self.guilds.iter().find(|g| g.emojis.iter().any(|e| e.id.as_ref() == Some(id))).map(|g| From::Mine(g.id.clone()));
        let known = emoji.id.as_ref().map_or(Some(From::Everywhere), mine);
        let id = emoji.id.clone();
        self.load_favorites(cx);
        self.emoji_popout = Some(EmojiPopout { shown: Shown::Emoji(EmojiCard { emoji, from: known.clone().unwrap_or(From::Looking), joining: false, others: false }), at });
        cx.notify(); // lint-allow(global-notify): the card is drawn by Overlays, which only redraws with the app
        let (Some(client), Some(id), None) = (self.client.clone(), id, known) else { return };
        cx.spawn(async move |this, cx| {
            let from = look_up(&client, &id).await;
            this.update(cx, |this, cx| {
                if let Some(card) = this.emoji_card_mut(&id) {
                    card.from = from;
                    this.redraw_overlays(cx);
                }
            })
            .ok();
        })
        // lint-allow(detached-task): one request, then it ends
        .detach();
    }

    fn emoji_card_mut(&mut self, id: &str) -> Option<&mut EmojiCard> {
        match &mut self.emoji_popout.as_mut()?.shown {
            Shown::Emoji(card) if card.emoji.id.as_deref() == Some(id) => Some(card),
            _ => None,
        }
    }

    fn join_emoji_server(&mut self, emoji_id: String, guild_id: String, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        let Some(card) = self.emoji_card_mut(&emoji_id).filter(|c| !c.joining) else { return };
        card.joining = true;
        self.redraw_overlays(cx);
        cx.spawn(async move |this, cx| {
            let result = client.join_guild(&guild_id).await;
            this.update(cx, |this, cx| {
                if let Some(card) = this.emoji_card_mut(&emoji_id) {
                    card.joining = false;
                }
                this.joined_from_popout(guild_id, result.map(|_| ()), cx);
            })
            .ok();
        })
        // lint-allow(detached-task): one join request, then it ends
        .detach();
    }

    pub(super) fn emoji_popout_card(&self, card: &EmojiCard, cx: &mut Context<Self>) -> gpui_kit::Div {
        let words = ui::col()
            .flex_1()
            .gap_0p5()
            .child(ui::truncating("emoji-popout-name", crate::message_menu::shortcode(&card.emoji)).font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)))
            .child(match card.from {
                From::Looking => ui::Spinner::new("emoji-popout-wait", palette::accent_ink(cx), 16.).into_any_element(),
                _ => div().text_size(ui::TEXT_SM).text_color(palette::muted(cx)).child(origin(&card.from, self.guild_id.as_deref(), self.my_account.premium_type > 0)).into_any_element(),
            });
        let favorite = Favorite::Emoji(card.emoji.id.clone().unwrap_or_else(|| card.emoji.name.clone()));
        let kept = self.is_favorite(&favorite);
        let star = ui::Button::new("emoji-popout-star")
            .variant(ui::ButtonVariant::Secondary)
            .size(ui::ButtonSize::IconSm)
            .icon(Glyph::Star)
            .when(kept, |b| b.text_color(palette::accent_ink(cx)))
            .tooltip_text(if kept { "Remove from Favorites" } else { "Add to Favorites" })
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_favorite(favorite.clone(), cx)));
        ui::col()
            .gap_3()
            .child(ui::row().items_start().gap_3().child(div().flex_none().child(crate::menu::emoji_face(&card.emoji, FACE))).child(words).child(star))
            .when_some(self.emoji_server(card, cx), |d, server| d.child(ui::Separator::new().w_full()).child(server))
    }

    // The server it's from, unless you're in it right now: its name, how open it is, and the way in.
    fn emoji_server(&self, card: &EmojiCard, cx: &mut Context<Self>) -> Option<gpui_kit::Div> {
        let row = |lead: &'static str, name: &str, icon: Option<&str>, facts: String, cx: &gpui_kit::App| {
            let words = ui::col().flex_1().child(ui::truncating("emoji-popout-server", name.to_owned()).text_size(ui::TEXT_SM).font_weight(FontWeight::MEDIUM)).child(ui::line(facts).text_size(ui::TEXT_XS).text_color(palette::muted(cx)));
            let server = ui::row().gap_2().child(ui::server_tile(icon, name, 32., cx)).child(words);
            (div().text_size(ui::TEXT_XS).text_color(palette::muted(cx)).child(lead), server)
        };
        match &card.from {
            From::Mine(id) if Some(id) != self.guild_id.as_ref() => {
                // lint-allow(render-scan): runs only while the card is open, once per redraw of the overlays
                let guild = self.guilds.iter().find(|g| g.id == *id)?;
                let kind = if guild.has_feature(DISCOVERABLE) { "Discoverable Server" } else { "Invite-only server" };
                let (lead, server) = row("This emoji is from", &guild.name, guild.icon.as_deref(), kind.into(), cx);
                let id = id.clone();
                let go = ui::Button::new("emoji-popout-go").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconSm).icon(Glyph::ChevronRight).tooltip_text("Go to Server").on_click(cx.listener(move |this, _, window, cx| {
                    this.emoji_popout = None;
                    this.open_guild(Some(id.clone()), window, cx);
                    this.redraw_overlays(cx);
                }));
                Some(ui::col().gap_2().child(lead).child(server.child(go)))
            }
            From::Open { id, name, icon, online, emojis } => {
                let facts = online.map(|n| format!("{} Online", grouped(n))).into_iter().chain(["Discoverable Server".to_owned()]).collect::<Vec<_>>().join(" · ");
                let (lead, server) = row("Get this emoji from", name, icon.as_deref(), facts, cx);
                let others: Vec<Emoji> = emojis.iter().filter(|e| e.id != card.emoji.id).take(MOST_OTHERS).cloned().collect();
                let (emoji_id, guild_id) = (card.emoji.id.clone()?, id.clone());
                let join = ui::Button::new("emoji-popout-join").w_full().disabled(card.joining).child("Join Server").on_click(cx.listener(move |this, _, _, cx| this.join_emoji_server(emoji_id.clone(), guild_id.clone(), cx)));
                let grid = (card.others && !others.is_empty()).then(|| {
                    ui::row().flex_wrap().gap_2().children(others.iter().enumerate().map(|(i, e)| {
                        div().id(("emoji-popout-other", i)).flex_none().tooltip(ui::Tooltip::text(crate::message_menu::shortcode(e))).child(crate::menu::emoji_face(e, OTHER))
                    }))
                });
                let more = (!card.others && !others.is_empty()).then(|| {
                    let id = card.emoji.id.clone().unwrap_or_default();
                    ui::Button::new("emoji-popout-more").variant(ui::ButtonVariant::Ghost).w_full().child("Show More Emoji").on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(card) = this.emoji_card_mut(&id) {
                            card.others = true;
                            this.redraw_overlays(cx);
                        }
                    }))
                });
                Some(ui::col().gap_3().child(ui::col().gap_2().child(lead).child(server)).children(grid).child(ui::col().gap_1().child(join).children(more)))
            }
            _ => None,
        }
    }

    // A made-up server anyone can join, for the emoji given.
    #[cfg(debug_assertions)]
    pub(crate) fn demo_emoji_popout(&mut self, at: Point<Pixels>, others: bool, cx: &mut Context<Self>) {
        let emoji = Emoji { id: Some("1".into()), name: "syrup_drip".into(), animated: false };
        let emojis = ["🧇", "🥞", "🍯", "🧈", "🍓", "🫐", "☕", "🍳"].iter().map(|face| Emoji { id: None, name: (*face).to_owned(), animated: false }).collect();
        let from = From::Open { id: "77".into(), name: "The Very Long Named Waffle Appreciation Society".into(), icon: None, online: Some(8_311), emojis };
        self.emoji_popout = Some(EmojiPopout { shown: Shown::Emoji(EmojiCard { emoji, from, joining: false, others }), at });
        self.redraw_overlays(cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_a_server_anyone_can_join_is_shown() {
        let answer = |features: Value| json!({ "type": "GUILD", "guild": { "id": "9", "name": "Dumpling Hall", "icon": null, "features": features, "approximate_presence_count": 12, "emojis": [{ "id": "4", "name": "bao" }] } });
        let bao = Emoji { id: Some("4".into()), name: "bao".into(), animated: false };
        assert_eq!(source(&answer(json!(["DISCOVERABLE"]))), Some(From::Open { id: "9".into(), name: "Dumpling Hall".into(), icon: None, online: Some(12), emojis: vec![bao] }));
        assert_eq!(source(&answer(json!([]))), None);
        assert_eq!(source(&json!({ "message": "Unknown Emoji" })), None);
        assert_eq!(source(&json!({ "type": "APPLICATION", "application": { "name": "Toast Timer" } })), Some(From::App("Toast Timer".into())));
    }

    #[test]
    fn the_card_says_where_an_emoji_is_from() {
        assert_eq!(origin(&From::Mine("1".into()), Some("1"), true), "This emoji is from this server. You can use it everywhere.");
        assert_eq!(origin(&From::Mine("1".into()), None, false), "This emoji is from one of your servers.");
        assert_eq!(origin(&From::App("Toast Timer".into()), None, false), "This emoji is from the Toast Timer app");
    }
}
