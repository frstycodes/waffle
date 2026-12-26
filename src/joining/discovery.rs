// Discover: public servers to join, by tab or by search, over whatever is open.
use std::{ops::Range, time::Duration};

use gpui_kit::{
    AnyElement, Context, Entity, FontWeight, IntoElement, MouseButton, ObjectFit, ScrollStrategy, SharedString, Task, UniformListScrollHandle, WeakEntity, Window,
    component::input::{InputEvent, InputState},
    div, prelude::*, px, uniform_list,
};
use serde_json::Value;

use crate::{
    Waffle,
    discord::{CDN, Client, Method},
    icons::Glyph,
    link_preview::grouped,
    mascot::Mood,
    palette,
    ui::{self, Icon, Squircle},
};

const WIDTH: f32 = 920.;
const HEIGHT: f32 = 560.;
// The most of the window's height the list takes.
const SHARE: f32 = 0.6;
const COLUMNS: usize = 3;
// A window narrower than this gets two across.
const THREE_FROM: f32 = 820.;
const ART_HEIGHT: f32 = 112.;
const CARD_HEIGHT: f32 = 252.;
// A row of cards with the space under it.
const ROW_HEIGHT: f32 = CARD_HEIGHT + 16.;
const PAGE: usize = 48;
const SEARCH_AFTER: Duration = Duration::from_millis(300);
const DOT: f32 = 8.;

// Discord's tabs, each a category it files servers under.
const TABS: [(&str, Option<u32>, &str); 6] = [
    ("Featured", None, "From gaming, to music, to learning, there's a place for you."),
    ("Gaming", Some(1), "Get updates, connect with developers, and chat with other players."),
    ("Music", Some(2), "Get updates, connect with artists, and chat with other music fans."),
    ("Entertainment", Some(3), "Connect with your favorite creators and their fans."),
    ("Science & Tech", Some(5), "Connect with developers, aficionados, and technology brands."),
    ("Education", Some(6), "Connect with students, teachers, and learning centers."),
];

#[derive(Clone, Debug, PartialEq)]
pub struct Listing {
    pub id: String,
    pub name: String,
    pub description: String,
    pub icon: Option<String>,
    pub art: Option<String>,
    pub online: u64,
    pub members: u64,
    pub trusted: bool,
}

impl Listing {
    fn parse(v: &Value) -> Option<Self> {
        let id = v["id"].as_str()?.to_owned();
        let image = |kind: &str, key: &str, size: u32| v[key].as_str().map(|hash| format!("{CDN}/{kind}/{id}/{hash}.png?size={size}"));
        Some(Listing {
            name: v["name"].as_str()?.to_owned(),
            description: v["description"].as_str().unwrap_or_default().to_owned(),
            icon: image("icons", "icon", 96),
            art: image("discovery-splashes", "discovery_splash", 600).or_else(|| image("splashes", "splash", 600)).or_else(|| image("banners", "banner", 600)),
            online: v["approximate_presence_count"].as_u64().unwrap_or(0),
            members: v["approximate_member_count"].as_u64().unwrap_or(0),
            trusted: v["features"].as_array().into_iter().flatten().any(|f| f == "VERIFIED" || f == "PARTNERED"),
            id,
        })
    }
}

fn path(typed: &str, category: Option<u32>, offset: usize) -> String {
    let typed = typed.trim();
    if typed.is_empty() {
        let category = category.map(|id| format!("&categories={id}")).unwrap_or_default();
        return format!("/discoverable-guilds?offset={offset}&limit={PAGE}{category}");
    }
    let query = percent_encoding::utf8_percent_encode(typed, percent_encoding::NON_ALPHANUMERIC);
    let category = category.map(|id| format!("&category_id={id}")).unwrap_or_default();
    format!("/discoverable-guilds/search?query={query}&offset={offset}&limit={PAGE}{category}")
}

// A page of answers and how many there are in all: the plain list says `total`, a search `total_count`.
fn listings(v: &Value) -> (Vec<Listing>, usize) {
    let found: Vec<Listing> = v["guilds"].as_array().into_iter().flatten().filter_map(Listing::parse).collect();
    let total = v["total"].as_u64().or_else(|| v["total_count"].as_u64()).map_or(found.len(), |n| n as usize);
    (found, total)
}

enum Answer {
    Loading,
    Failed(String),
    Ready,
}

pub struct Discovery {
    app: WeakEntity<Waffle>,
    client: Option<Client>,
    input: Entity<InputState>,
    tab: usize,
    found: Vec<Listing>,
    // How far into Discord's list the next page starts, and how long that list is.
    next: usize,
    total: usize,
    answer: Answer,
    // Replaced by the next tab or search, which cancels it.
    asking: Option<Task<()>>,
    scroll: UniformListScrollHandle,
    columns: usize,
}

impl Discovery {
    fn new(app: WeakEntity<Waffle>, client: Option<Client>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Search communities"));
        cx.subscribe(&input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.ask(SEARCH_AFTER, cx);
            }
        })
        .detach(); // lint-allow(detached-task): the subscription ends with the search box, which this view holds
        Discovery { app, client, input, tab: 0, found: Vec::new(), next: 0, total: 0, answer: Answer::Loading, asking: None, scroll: UniformListScrollHandle::new(), columns: COLUMNS }
    }

    fn ask(&mut self, after: Duration, cx: &mut Context<Self>) {
        (self.next, self.total, self.answer) = (0, 0, Answer::Loading);
        self.found.clear();
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.fetch(after, cx);
        cx.notify();
    }

    fn more(&mut self, cx: &mut Context<Self>) {
        if self.asking.is_none() && self.next < self.total {
            self.fetch(Duration::ZERO, cx);
        }
    }

    fn fetch(&mut self, after: Duration, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        let path = path(&self.input.read(cx).value(), TABS[self.tab].1, self.next);
        self.asking = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(after).await;
            let result = client.call(Method::GET, path, None).await;
            this.update(cx, |this, cx| {
                this.asking = None;
                match result {
                    Ok(v) => this.take(&v),
                    // A later page that fails leaves the ones before it, and is asked for again on the next scroll.
                    Err(error) if this.found.is_empty() => this.answer = Answer::Failed(error),
                    Err(_) => {}
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn take(&mut self, v: &Value) {
        let (found, total) = listings(v);
        self.next += PAGE;
        self.total = if found.is_empty() { 0 } else { total };
        let new: Vec<Listing> = found.into_iter().filter(|l| !self.found.iter().any(|f| f.id == l.id)).collect();
        self.found.extend(new);
        self.answer = Answer::Ready;
    }

    // Looking around comes first, as on Discord: the server opens to read, and Join is in it.
    fn enter(&mut self, id: String, cx: &mut Context<Self>) {
        let app = self.app.clone();
        // The app may be the one drawing this, so it's told once this update ends.
        cx.defer(move |cx| {
            app.update(cx, |app, cx| {
                app.join.discovery = None;
                app.redraw_overlays(cx);
                app.preview_guild(id, cx);
            })
            .ok();
        });
    }

    fn card(&self, listing: &Listing, joined: bool, cx: &mut Context<Self>) -> AnyElement {
        let page = palette::surface(palette::Level::Raised, cx);
        let art = match &listing.art {
            Some(url) => ui::media(url.clone(), ui::top(ui::RADIUS_LG)).absolute().inset_0().size_full().object_fit(ObjectFit::Cover).into_any_element(),
            None => ui::edge(div().size_full().bg(palette::strong(cx).opacity(0.06)), ui::top(ui::RADIUS_LG)).into_any_element(),
        };
        let icon = ui::server_tile(listing.icon.as_deref(), &listing.name, ui::AVATAR_XL, cx);
        let count = |dot: gpui_kit::Hsla, n: u64, word: &str| ui::row().gap_1p5().child(div().size(px(DOT)).flex_none().rounded_full().bg(dot)).child(ui::line(format!("{} {word}", grouped(n))));
        let (id, press) = (listing.id.clone(), SharedString::from(format!("discover-{}", listing.id)));
        let name = ui::row()
            .gap_1()
            .when(listing.trusted, |r| r.child(Icon::new(Glyph::CheckCircle).size(ui::ICON_MD).text_color(palette::positive_ink(cx))))
            .child(ui::truncating(format!("discover-name-{}", listing.id), listing.name.clone()).text_size(ui::TEXT_MD).font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)).flex_1())
            .when(joined, |r| r.child(div().flex_none().text_size(ui::TEXT_XS).text_color(palette::muted(cx)).child("Joined")));
        let words = ui::col()
            .flex_1()
            .min_h_0()
            .px_4()
            .pt_6()
            .pb_3()
            .gap_1()
            .child(name)
            .child(ui::clamped(listing.description.clone(), 2).w_full().text_color(palette::muted(cx)))
            .child(div().flex_1())
            .child(
                ui::row()
                    .gap_3()
                    .text_size(ui::TEXT_XS)
                    .text_color(palette::muted(cx))
                    .child(count(palette::success(), listing.online, "Online"))
                    .child(count(palette::faint(cx), listing.members, "Members")),
            );
        ui::Card::interactive(press, cx)
            .bordered(cx)
            .stacked()
            .w_full()
            .p_0()
            .gap_0()
            .whitespace_normal()
            .font_weight(FontWeight::NORMAL)
            .overflow_hidden()
            .h(px(CARD_HEIGHT))
            // lint-allow(custom-mark): ui::badged marks a face's corner; this is the server's own tile straddling the art's lower edge
            .child(div().relative().h(px(ART_HEIGHT)).flex_none().child(art).child(div().absolute().left_4().bottom(-px(ui::AVATAR_XL / 2.)).p_0p5().squircle(ui::RADIUS_LG).bg(page).child(icon)))
            .child(words)
            .on_click(cx.listener(move |this, _, _, cx| this.enter(id.clone(), cx)))
            .into_any_element()
    }

    fn rows(&mut self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if range.end * self.columns >= self.found.len() {
            let this = cx.weak_entity();
            cx.defer(move |cx| drop(this.update(cx, |this, cx| this.more(cx))));
        }
        let mine: std::collections::HashSet<String> = self.app.read_with(cx, |app, _| app.guilds.iter().filter(|g| !g.previewing).map(|g| g.id.clone()).collect()).unwrap_or_default();
        range
            .map(|row| {
                let cards: Vec<AnyElement> = (0..self.columns)
                    .map(|i| {
                        let slot = div().flex_1().min_w_0();
                        match self.found.get(row * self.columns + i) {
                            Some(listing) => slot.child(self.card(listing, mine.contains(&listing.id), cx)).into_any_element(),
                            // A last row short of cards keeps the others' width.
                            None => slot.into_any_element(),
                        }
                    })
                    .collect();
                ui::row().w_full().h(px(ROW_HEIGHT)).items_start().gap_4().children(cards).into_any_element()
            })
            .collect()
    }
}

impl Render for Discovery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("Discovery");
        self.columns = if f32::from(window.viewport_size().width) < THREE_FROM { COLUMNS - 1 } else { COLUMNS };
        let columns = self.columns;
        let searching = !self.input.read(cx).value().trim().is_empty();
        let body = match &self.answer {
            Answer::Failed(error) => ui::Empty::new("discover-failed", Mood::Idle, "Couldn't load servers", error.clone(), cx).child(ui::Button::retry("discover-retry").on_click(cx.listener(|this, _, _, cx| this.ask(Duration::ZERO, cx)))).into_any_element(),
            Answer::Loading => {
                let row = |r: usize| ui::row().items_start().gap_4().children((0..columns).map(move |i| div().flex_1().child(ui::Skeleton::new(SharedString::from(format!("discover-loading-{r}-{i}"))).radius(ui::RADIUS_LG).w_full().h(px(CARD_HEIGHT)))));
                ui::col().gap_4().child(row(0)).child(row(1)).into_any_element()
            }
            Answer::Ready if self.found.is_empty() => {
                let line = if searching { "Try a different word, or another category." } else { "Check back later." };
                ui::Empty::new("discover-empty", Mood::Idle, "No servers found", line, cx).into_any_element()
            }
            Answer::Ready => {
                let rows = uniform_list("discover-list", self.found.len().div_ceil(columns), cx.processor(|this: &mut Self, range: Range<usize>, _, cx| this.rows(range, cx))).track_scroll(&self.scroll).size_full();
                rows.into_any_element()
            }
        };
        let this = cx.weak_entity();
        let labels: Vec<ui::Tab> = TABS.iter().map(|(label, ..)| ui::Tab::new(*label)).collect();
        let tabs = ui::Tabs::new("discover-tabs").tabs(&labels).value(self.tab).on_value_change(move |i, _, cx| {
            this.update(cx, |this, cx| {
                this.tab = i;
                this.ask(Duration::ZERO, cx);
            })
            .ok();
        });
        ui::col()
            .gap_4()
            .child(ui::InputGroup::search("discover-search", &self.input, cx))
            .child(ui::col().gap_2().child(tabs).child(div().text_color(palette::muted(cx)).child(TABS[self.tab].2)))
            .child(div().h(px(HEIGHT)).max_h(window.viewport_size().height * SHARE).overflow_hidden().child(body))
    }
}

impl Waffle {
    pub(crate) fn open_discovery(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (app, client) = (cx.weak_entity(), self.client.clone());
        let view = cx.new(|cx| Discovery::new(app, client, window, cx));
        view.update(cx, |view, cx| {
            view.fetch(Duration::ZERO, cx);
            view.input.update(cx, |input, cx| input.focus(window, cx));
        });
        self.join.discovery = Some(view);
        self.redraw_overlays(cx);
    }

    fn close_discovery(&mut self, cx: &mut Context<Self>) {
        self.join.discovery = None;
        self.redraw_overlays(cx);
    }

    pub(super) fn discovery_overlay(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let view = self.join.discovery.clone()?;
        let head = ui::dialog_header("discover-head", "Discover").on_close(cx.listener(|this, _, _, cx| this.close_discovery(cx)));
        let backdrop = div().id("discover-backdrop").absolute().inset_0().occlude().on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.close_discovery(cx)));
        Some(ui::Dialog::modal(backdrop, ui::Dialog::new("discover", WIDTH, ui::DialogContent::new().child(head).child(view), window, cx), cx))
    }
}

pub(super) fn demo(waffle: &mut Waffle, scene: &str, window: &mut Window, cx: &mut Context<Waffle>) {
    waffle.open_discovery(window, cx);
    let Some(view) = waffle.join.discovery.clone() else { return };
    let names = ["Night Owls", "Pixel Kitchen", "The Long Bake: a very long community name that has to be cut", "Tiny Synths", "Trail Notes", "Study Hall", "Rust Belt"];
    let listings = names.iter().enumerate().map(|(i, name)| Listing {
        id: if i == 0 { "1".into() } else { format!("d{i}") },
        name: (*name).into(),
        description: if i == 3 { String::new() } else { "Weekly jams, small tools and long evenings. Bring something you made and stay for the coffee, everyone is welcome here.".into() },
        icon: None,
        art: (i % 2 == 0).then(|| "demo/banner.png".into()),
        online: 1_204 * (i as u64 + 1),
        members: 98_431 * (i as u64 + 1),
        trusted: i % 3 == 1,
    });
    view.update(cx, |view, _| match scene {
        "discovery-loading" => {}
        "discovery-empty" => view.answer = Answer::Ready,
        "discovery-error" => view.answer = Answer::Failed("Discord didn't answer. Check your connection and try again.".into()),
        _ => (view.found, view.answer) = (listings.collect(), Answer::Ready),
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_tab_lists_and_typing_searches_inside_it() {
        assert_eq!(path("", None, 0), "/discoverable-guilds?offset=0&limit=48");
        assert_eq!(path("  ", Some(2), 48), "/discoverable-guilds?offset=48&limit=48&categories=2");
        assert_eq!(path("lo-fi & tea", Some(2), 0), "/discoverable-guilds/search?query=lo%2Dfi%20%26%20tea&offset=0&limit=48&category_id=2");
    }

    #[test]
    fn both_answers_say_how_many_there_are() {
        let guild = json!({ "id": "7", "name": "Bake", "description": null, "splash": "s", "features": ["PARTNERED"], "approximate_member_count": 12 });
        let (found, total) = listings(&json!({ "guilds": [guild, { "name": "no id" }], "total": 90 }));
        assert_eq!((found.len(), total), (1, 90));
        assert!(found[0].trusted && found[0].art.as_deref().is_some_and(|a| a.contains("/splashes/7/s.png")) && found[0].members == 12);
        assert_eq!(listings(&json!({ "guilds": [], "total_count": 3 })).1, 3);
    }
}
