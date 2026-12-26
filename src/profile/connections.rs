// The profile card's linked accounts: their chips, brand colours and where each opens.
use gpui_kit::{FontWeight, Hsla, Stateful, svg};

use super::*;
use crate::ui::Icon;
use crate::{discord::{Connection, LinkedApp}, ui::RADIUS_SM};

// The blue check Discord draws on a verified X account.
const TWITTER_BLUE: u32 = 0x1D9BF0;

// The full profile's accounts: chips that wrap, and a row of its own for one that says more about itself. Linked roles'
// apps and the names games know them by follow.
pub(super) fn connection_list(list: &[Connection], apps: &[LinkedApp], names: Vec<AnyElement>, ink: Ink, cx: &mut Context<Waffle>) -> Option<Div> {
    if list.is_empty() && apps.is_empty() && names.is_empty() {
        return None;
    }
    let chips: Vec<_> = list.iter().enumerate().map(|(i, c)| connection_chip(i, c, ink, cx)).collect();
    let apps: Vec<_> = apps.iter().map(|app| linked_app(app, ink, cx)).collect();
    Some(ui::row().items_stretch().flex_wrap().gap_1p5().children(chips).children(names).children(apps))
}

// The service's mark on its colour (its name in the tooltip), the account name, Discord's verified seal, ↗ with a
// click to the account, then what the service says about it.
fn connection_chip(i: usize, c: &Connection, ink: Ink, cx: &mut Context<Waffle>) -> Stateful<Div> {
    let (platform, color) = platform(&c.kind);
    let url = connection_url(c);
    let name = if c.name.is_empty() { platform.to_owned() } else { c.name.clone() };
    // The seal takes the info ink on the plain card; on a themed one, the card's own ink reads better.
    let seal = if ink.border.is_some() { ink.strong } else { palette::info_ink(cx) };
    let (seal, seal_tip) = match c.twitter_verified {
        true => (palette::data_color(TWITTER_BLUE), "Verified on Twitter"),
        false => (seal, "Verified Connection"),
    };
    let own_site = c.kind == "domain";
    let seal = c.verified.then(|| ui::row().id(("profile-connection-seal", i)).flex_none().child(Icon::new(Glyph::CheckCircle).size(ui::ICON_SM).text_color(seal)).tooltip(ui::Tooltip::text(seal_tip)));
    let mark = div().id(("profile-connection-mark", i)).flex_none().child(brand_tile(&c.kind, platform, color)).tooltip(ui::Tooltip::text(platform));
    let head = ui::row().min_w_0().gap_1p5().child(mark).child(ui::truncating(format!("profile-connection-name-{i}"), name)).children(seal);
    let chip = account_tile(("profile-connection", i).into(), head, super::facts::account_facts(c), url.is_some(), ink);
    chip.when_some(url, |d, url| {
        d.on_click(cx.listener(move |this, _, window, cx| match own_site {
            // Anyone can link a site of theirs; every other platform is Discord's to vouch for.
            true => this.open_link_button(url.clone(), window, cx),
            false => crate::link_preview::open_web(&url, cx),
        }))
    })
}

// An app a server's linked role asks about: the account it knows and what it says of them. A click opens the app.
fn linked_app(app: &LinkedApp, ink: Ink, cx: &mut Context<Waffle>) -> Stateful<Div> {
    let id = app.app_id.clone();
    let title = [app.platform.clone(), app.username.clone()].into_iter().flatten().collect::<Vec<_>>().join(" \u{2022} ");
    let title = if title.is_empty() { app.app_name.clone() } else { title };
    let head = ui::row().min_w_0().gap_1p5().child(app_mark(app.icon.clone(), &app.app_name)).child(ui::truncating(format!("profile-linked-{id}-name"), title));
    let facts = super::facts::app_facts(app).into_iter().chain([format!("Powered by {}", app.app_name)]).collect();
    account_tile(SharedString::from(format!("profile-linked-{id}")).into(), head, facts, true, ink).on_click(cx.listener(move |_, _, _, cx| crate::link_preview::open_web(&format!("https://discord.com/application-directory/{id}"), cx)))
}

// The name a game or app knows them by.
pub(super) fn identity_chip(app_id: &str, app_name: String, icon: Option<String>, username: String, ink: Ink) -> Stateful<Div> {
    let mark = div().id(SharedString::from(format!("profile-identity-{app_id}-mark"))).flex_none().child(app_mark(icon, &app_name)).when(!app_name.is_empty(), |m| m.tooltip(ui::Tooltip::text(app_name)));
    let head = ui::row().min_w_0().gap_1p5().child(mark).child(ui::truncating(format!("profile-identity-{app_id}-name"), username));
    account_tile(SharedString::from(format!("profile-identity-{app_id}")).into(), head, Vec::new(), false, ink)
}

fn app_mark(icon: Option<String>, name: &str) -> AnyElement {
    match icon {
        Some(url) => ui::media(url, ui::all(RADIUS_XS)).size_5().flex_none().object_fit(gpui_kit::ObjectFit::Cover).into_any_element(),
        None => brand_tile(name, if name.is_empty() { "?" } else { name }, None).into_any_element(),
    }
}

// lint-allow(custom-component): ui::Item is a list row in the palette's ink; this tile wears the card's themed ink and sizes to its name.
fn account_tile(id: gpui_kit::ElementId, head: Div, facts: Vec<String>, opens: bool, ink: Ink) -> Stateful<Div> {
    let hover = ink.strong.opacity(0.16);
    let head = head.when(opens, |h| h.child(Icon::new(Glyph::Open).size(ui::ICON_SM).flex_none().text_color(ink.muted)));
    let says = (!facts.is_empty()).then(|| div().text_size(ui::TEXT_XS).font_weight(FontWeight::NORMAL).text_color(ink.muted).child(facts.join(" \u{2022} ")));
    // lint-allow(custom-button): ui::Item is a list row in the palette's ink; this tile wears the card's themed ink and opens the account.
    ui::col()
        .id(id)
        .max_w_full()
        .py_1()
        .pl_1()
        .pr_2()
        .gap_1()
        .squircle(RADIUS_SM)
        .bg(ink.tile)
        .text_size(ui::TEXT_SM)
        .font_weight(FontWeight::MEDIUM)
        .text_color(ink.strong)
        .when(says.is_some(), |d| d.w_full().p_2())
        .when(opens, |d| d.cursor_pointer().hover(move |s| s.bg(hover)))
        .child(head)
        .children(says)
}

// The mark tinted dark or light by its colour; a service without a mark gets its initial.
pub(crate) fn brand_tile(kind: &str, platform: &str, color: Option<u32>) -> Div {
    let fill: Hsla = color.map_or_else(|| palette::oklch(0.5, 0.1, ui::name_hue(kind)), palette::data_color);
    let ink: Hsla = if luminance(fill) > 0.5 { palette::ink_on_light() } else { gpui_kit::white() };
    let tile = ui::row().size_5().flex_none().squircle(RADIUS_XS).bg(fill).justify_center().text_color(ink);
    match crate::icons::brand_mark(kind) {
        Some(path) => tile.child(svg().path(path).size(px(BRAND_GLYPH)).text_color(ink)),
        None => tile.text_size(ui::TEXT_XS).font_weight(FontWeight::BOLD).child(platform.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default()),
    }
}

// Discord's connection types: name and brand colour (Simple Icons' hex where it has the service).
// Not verified: the names of types outside the RE doc's URL table (Battle.net through Amazon Music).
pub(crate) fn platform(kind: &str) -> (&'static str, Option<u32>) {
    match kind {
        "twitch" => ("Twitch", Some(0x9146FF)),
        "youtube" => ("YouTube", Some(0xFF0000)),
        "bluesky" => ("Bluesky", Some(0x0285FF)),
        "steam" => ("Steam", Some(0x000000)),
        "reddit" => ("Reddit", Some(0xFF4500)),
        "twitter" => ("X", Some(0x000000)),
        "twitter_legacy" => ("Twitter", Some(0x000000)),
        "spotify" => ("Spotify", Some(0x1ED760)),
        "github" => ("GitHub", Some(0x181717)),
        "roblox" => ("Roblox", Some(0x000000)),
        "tiktok" => ("TikTok", Some(0x000000)),
        "instagram" => ("Instagram", Some(0xFF0069)),
        "battlenet" => ("Battle.net", Some(0x4381C3)),
        "playstation" | "playstation-stg" => ("PlayStation Network", Some(0x0070D1)),
        "epicgames" => ("Epic Games", Some(0x313131)),
        "riotgames" => ("Riot Games", Some(0xEB0029)),
        "crunchyroll" => ("Crunchyroll", Some(0xF47521)),
        "xbox" => ("Xbox", Some(0x107C10)),
        "ebay" => ("eBay", None),
        "letterboxd" => ("Letterboxd", None),
        "mastodon" => ("Mastodon", None),
        "domain" => ("Domain", None),
        "skype" => ("Skype", None),
        "bungie" => ("Bungie.net", None),
        "leagueoflegends" => ("League of Legends", None),
        "facebook" => ("Facebook", None),
        "samsung" => ("Samsung Galaxy", None),
        "paypal" => ("PayPal", None),
        "amazon-music" => ("Amazon Music", None),
        _ => ("Account", None),
    }
}

// Discord's `getPlatformUserUrl`; None for the services it shows as plain text.
pub(super) fn connection_url(c: &Connection) -> Option<String> {
    let (id, name) = (encode_component(&c.id), encode_component(&c.name));
    Some(match c.kind.as_str() {
        "twitch" => format!("https://www.twitch.tv/{name}"),
        "youtube" => format!("https://www.youtube.com/channel/{id}"),
        "bluesky" => format!("https://bsky.app/profile/{}", id.replace("%3A", ":")),
        "steam" => format!("https://steamcommunity.com/profiles/{id}"),
        "reddit" => format!("https://www.reddit.com/u/{name}"),
        "twitter" => format!("https://x.com/{name}"),
        "twitter_legacy" => format!("https://twitter.com/{name}"),
        "spotify" => format!("https://open.spotify.com/user/{id}"),
        "github" => format!("https://github.com/{name}"),
        "roblox" => format!("https://roblox.com/users/{id}/profile"),
        "ebay" => format!("https://www.ebay.com/usr/{name}"),
        "tiktok" => format!("https://www.tiktok.com/@{name}"),
        "instagram" => format!("https://www.instagram.com/{name}"),
        "letterboxd" => format!("https://letterboxd.com/{name}/"),
        "mastodon" if c.id.starts_with("https://") => c.id.clone(),
        "domain" => format!("https://{id}/"),
        _ => return None,
    })
}

// JavaScript's encodeURIComponent: everything but letters, digits and -_.!~*'() is percent-encoded.
pub(crate) fn encode_component(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}
