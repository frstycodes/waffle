// Streaming a game with no call yet: the row over the user area that offers it, and Discord's "Enter a voice channel
// to stream". Joining one opens the Go Live picker on the game.
use std::rc::Rc;

use gpui_kit::{
    Entity, Subscription, WeakEntity,
    component::input::{InputEvent, InputState},
    uniform_list,
};

use super::*;
use crate::{
    discord::{Channel, ChannelKind, perm},
};

const TITLE: &str = "Enter a voice channel to stream";
const EMPTY: (&str, &str) = ("There are no voice channels available", "Try entering a different keyword to find a voice channel to stream in.");
const WIDTH: f32 = 440.;
// Eight rows; past that the list scrolls.
const LIST_HEIGHT: f32 = 352.;
const ROW: f32 = 44.;
const RECENT: usize = 5;

#[derive(Clone)]
struct Place {
    guild_id: String,
    server: SharedString,
    channel: Channel,
}

// A short list, dropped with its menu.
#[allow(clippy::large_enum_variant)]
enum Row {
    Head(SharedString),
    Place(Place),
}

struct ChannelPicker {
    waffle: WeakEntity<Waffle>,
    search: Entity<InputState>,
    places: Vec<Place>,
    recent: Vec<String>,
    rows: Rc<Vec<Row>>,
    _search: Subscription,
}

// The channels you were in last, then each server's own; a search looks through channel and server names alike.
fn rows(places: &[Place], recent: &[String], query: &str) -> Vec<Row> {
    let query = query.trim().to_lowercase();
    let matches = |p: &&Place| query.is_empty() || p.channel.name.to_lowercase().contains(&query) || p.server.to_lowercase().contains(&query);
    let mut out = Vec::new();
    let latest: Vec<&Place> = recent.iter().filter_map(|id| places.iter().find(|p| p.channel.id == *id)).filter(matches).take(RECENT).collect();
    if !latest.is_empty() {
        out.push(Row::Head("Recent Channels".into()));
        out.extend(latest.into_iter().cloned().map(Row::Place));
    }
    let mut server = None;
    for place in places.iter().filter(matches) {
        if server.replace(&place.guild_id) != Some(&place.guild_id) {
            out.push(Row::Head(place.server.clone()));
        }
        out.push(Row::Place(place.clone()));
    }
    out
}

impl ChannelPicker {
    fn new(waffle: WeakEntity<Waffle>, places: Vec<Place>, recent: Vec<String>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search"));
        search.update(cx, |state, cx| state.focus(window, cx));
        let _search = cx.subscribe(&search, |this: &mut Self, search, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                let query = search.read(cx).value().to_string();
                this.rows = Rc::new(rows(&this.places, &this.recent, &query));
                cx.notify(); // lint-allow(waffle-notify): notifies the picker's own view
            }
        });
        let shown = Rc::new(rows(&places, &recent, ""));
        Self { waffle, search, places, recent, rows: shown, _search }
    }
}

impl Render for ChannelPicker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("ChannelPicker");
        let body = match self.rows.is_empty() {
            true => ui::col().size_full().justify_center().items_center().gap_1().text_center().child(div().font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)).child(EMPTY.0)).child(div().text_color(palette::muted(cx)).child(EMPTY.1)).into_any_element(),
            false => {
                let (rows, waffle) = (self.rows.clone(), self.waffle.clone());
                uniform_list("stream-channels", rows.len(), move |range, _, cx| {
                    range
                        .filter_map(|ix| Some((ix, rows.get(ix)?)))
                        .map(|(ix, row)| match row {
                            Row::Head(label) => ui::row().h(px(ROW)).items_end().px_2().pb_1p5().text_size(ui::TEXT_XS).font_weight(FontWeight::SEMIBOLD).text_color(palette::muted(cx)).child(ui::line(label.clone())).into_any_element(),
                            Row::Place(place) => {
                                let (waffle, picked) = (waffle.clone(), place.clone());
                                // A recent channel is listed under its server too, so the row's place is part of its id.
                                ui::Item::new(SharedString::from(format!("stream-in-{ix}-{}", place.channel.id)), place.channel.name.clone(), cx)
                                    .height(ui::RowHeight::Exact(ROW))
                                    .lead(Icon::new(Glyph::VolumeHigh).size(ui::ICON_MD).flex_none().text_color(palette::muted(cx)))
                                    .subtitle(ui::line(place.server.clone()).text_size(ui::TEXT_XS).text_color(palette::muted(cx)))
                                    .on_click(move |_, _, cx| _ = waffle.update(cx, |this, cx| this.stream_game_in(picked.clone(), cx)))
                                    .into_any_element()
                            }
                        })
                        .collect::<Vec<_>>()
                })
                .size_full()
                .scroll_fade(ui::SCROLL_FADE)
                .into_any_element()
            }
        };
        ui::col().gap_3().child(crate::admin_dialog::head(TITLE, "", cx)).child(ui::InputGroup::search("stream-channel-search", &self.search, cx)).child(div().h(px(LIST_HEIGHT)).child(body))
    }
}

impl Waffle {
    // Voice channels we may join and stream in, in the servers' order.
    fn streamable_channels(&self) -> Vec<Place> {
        let me = self.my_id();
        let needed = perm::CONNECT | perm::STREAM;
        self.guilds
            .iter()
            .flat_map(|guild| {
                let voice = guild.channels.iter().filter(|c| c.kind == ChannelKind::Voice && c.raw_type != crate::STAGE_CHANNEL);
                let open = guild.viewable(me, voice).filter(move |c| guild.channel_permissions(me, c) & needed == needed);
                open.map(|c| Place { guild_id: guild.id.clone(), server: guild.name.clone().into(), channel: c.clone() })
            })
            .collect()
    }

    pub(crate) fn pick_stream_channel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (places, recent, waffle) = (self.streamable_channels(), self.prefs.recent_voice.clone(), cx.weak_entity());
        let picker = cx.new(|cx| ChannelPicker::new(waffle, places, recent, window, cx));
        self.open_admin_dialog(picker, WIDTH, cx);
    }

    fn stream_game_in(&mut self, place: Place, cx: &mut Context<Self>) {
        self.close_admin_dialog(cx);
        if self.call.as_ref().is_some_and(|c| c.connected && c.channel.id == place.channel.id) {
            return self.open_game_share_picker(cx);
        }
        let (guild, channel) = (Some(place.guild_id), place.channel);
        self.join_asking(guild.clone(), channel.clone(), cx, move |this, cx| {
            this.enter_voice(guild.clone(), channel.clone(), cx);
            this.stage_ui.share_on_connect = this.call.is_some();
        });
    }

    // The Go Live picker, on the running game's window once it's listed.
    pub(crate) fn open_game_share_picker(&mut self, cx: &mut Context<Self>) {
        self.open_share_picker(cx);
        let game = self.games.mine.as_ref().map(|g| g.pid as i32);
        if let Some(picker) = &mut self.share_picker {
            picker.game = game;
        }
    }

    // "Stream {game}" over the user area while a game runs and we're in no call.
    pub(crate) fn game_panel(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let game = self.games.mine.as_ref()?;
        let icon = game.icon_url();
        let tip = format!("Stream {}", game.name);
        let stream = ui::Button::new("panel-stream-game").variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconSm).icon(Glyph::ShareScreen).tooltip_text(tip).flex_none().on_click(cx.listener(|this, _, window, cx| this.pick_stream_channel(window, cx)));
        Some(
            ui::row()
                .h(px(self.game_panel_height()))
                .flex_none()
                .p(px(crate::call::PANEL_PAD))
                .gap_2p5()
                .relative()
                .child(ui::Separator::new().inset(crate::call::PANEL_PAD))
                .child(ui::app_tile(icon.as_deref(), &game.name, &game.app_id, ui::AVATAR_XL, cx))
                .child(ui::line(game.name.clone()).flex_1().font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)))
                .child(stream)
                .into_any_element(),
        )
    }

    pub(crate) fn game_panel_height(&self) -> f32 {
        if self.games.mine.is_some() { crate::activities::PANEL_ROW + 2. * crate::call::PANEL_PAD } else { 0. }
    }

    // A server voice channel joined: first among the recent ones.
    pub(crate) fn note_recent_voice(&mut self, channel_id: &str) {
        self.prefs.recent_voice.retain(|id| id != channel_id);
        self.prefs.recent_voice.insert(0, channel_id.to_owned());
        self.prefs.recent_voice.truncate(RECENT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(guild: &str, id: &str, name: &str) -> Place {
        Place { guild_id: guild.into(), server: format!("Server {guild}").into(), channel: crate::discord::parse_channel(&serde_json::json!({ "id": id, "name": name, "type": 2 }), guild).unwrap() }
    }

    fn shown(places: &[Place], recent: &[&str], query: &str) -> Vec<String> {
        let recent: Vec<String> = recent.iter().map(|id| (*id).to_owned()).collect();
        rows(places, &recent, query).iter().map(|row| match row { Row::Head(label) => format!("# {label}"), Row::Place(p) => p.channel.name.clone() }).collect()
    }

    #[test]
    fn recent_channels_lead_and_a_search_looks_at_servers_too() {
        let places = [place("1", "a", "Lounge"), place("1", "b", "Games"), place("2", "c", "Lobby")];
        assert_eq!(shown(&places, &["c", "gone"], ""), ["# Recent Channels", "Lobby", "# Server 1", "Lounge", "Games", "# Server 2", "Lobby"]);
        assert_eq!(shown(&places, &[], "lo"), ["# Server 1", "Lounge", "# Server 2", "Lobby"]);
        assert_eq!(shown(&places, &[], "server 2"), ["# Server 2", "Lobby"]);
        assert!(shown(&places, &["a"], "zzz").is_empty());
    }
}
