// Adding an app without leaving Waffle: where it goes (a server you manage, or your own account), then the powers
// its bot asks for there, each of which you can hold back. Discord may want a captcha, which opens in the browser.
use gpui_kit::{AnyElement, App, AppContext as _, Context, IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, WeakEntity, Window, div, px};
use serde_json::{Value, json};

use crate::{
    Waffle, admin_dialog,
    channel_settings::Load,
    discord::{self, Method, perm},
    icons::Glyph,
    palette,
    server_settings::perms::{self, Permission},
    ui,
};

const BOT: &str = "bot";
const COMMANDS: &str = "applications.commands";
const ICON: f32 = 48.;
// The most of the permission list shown before it scrolls.
const LIST: f32 = 280.;

// What an install link asks for. Without scopes, the app's own defaults are looked up.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Request {
    app_id: String,
    scopes: Vec<String>,
    permissions: Option<u64>,
    guild_id: Option<String>,
    // The link names your account (1) or a server (0) itself.
    place: Option<Place>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    Server,
    Account,
}

impl Place {
    fn wire(self) -> u8 {
        match self {
            Place::Server => 0,
            Place::Account => 1,
        }
    }
}

impl Request {
    pub fn app(id: &str) -> Self {
        Self { app_id: id.to_owned(), ..Default::default() }
    }

    /// An `oauth2/authorize` link that only installs an app. One that signs you in somewhere (it has an address to
    /// go back to, or asks for more of your account) stays with the browser.
    pub fn read(url: &str) -> Option<Self> {
        let url = reqwest::Url::parse(url).ok()?;
        let host = url.host_str()?;
        if !matches!(host, "discord.com" | "ptb.discord.com" | "canary.discord.com" | "discordapp.com") || !url.path().trim_end_matches('/').ends_with("/oauth2/authorize") {
            return None;
        }
        let get = |name: &str| url.query_pairs().find(|(key, _)| key == name).map(|(_, value)| value.into_owned()).filter(|v| !v.is_empty());
        if get("redirect_uri").is_some() || get("response_type").is_some() {
            return None;
        }
        let snowflake = |id: &String| id.bytes().all(|b| b.is_ascii_digit());
        let scopes: Vec<String> = get("scope").map(|s| s.split_whitespace().map(str::to_owned).collect()).unwrap_or_default();
        if !scopes.iter().all(|s| s == BOT || s == COMMANDS) {
            return None;
        }
        let place = get("integration_type").and_then(|n| match n.as_str() {
            "0" => Some(Place::Server),
            "1" => Some(Place::Account),
            _ => None,
        });
        Some(Self { app_id: get("client_id").filter(snowflake)?, scopes, permissions: get("permissions").and_then(|p| p.parse().ok()), guild_id: get("guild_id").filter(snowflake), place })
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Offer {
    place: Place,
    scopes: Vec<String>,
    permissions: u64,
}

// The app, and each place it can go with what it asks for there.
#[derive(Clone, Debug, PartialEq)]
struct Found {
    name: String,
    icon: Option<String>,
    about: String,
    offers: Vec<Offer>,
}

fn params(v: &Value) -> Option<(Vec<String>, u64)> {
    let scopes: Vec<String> = v["scopes"].as_array()?.iter().filter_map(|s| s.as_str().map(str::to_owned)).collect();
    Some((scopes, v["permissions"].as_str().and_then(|p| p.parse().ok()).unwrap_or(0)))
}

// Not verified: `/applications/{id}/rpc` carrying `integration_types_config` and `install_params`, the names
// Discord's client reads off its application record.
fn found(app: &Value, request: &Request) -> Option<Found> {
    let id = app["id"].as_str()?;
    let supports = &app["integration_types_config"];
    let offer = |place: Place| {
        let config = &supports[place.wire().to_string()];
        if place == Place::Account && !config.is_object() {
            return None;
        }
        if place == Place::Server && supports.is_object() && !config.is_object() {
            return None;
        }
        let own = params(&config["oauth2_install_params"]).or_else(|| params(&app["install_params"]).filter(|_| place == Place::Server));
        let plain = if place == Place::Server { vec![BOT.to_owned(), COMMANDS.to_owned()] } else { vec![COMMANDS.to_owned()] };
        let (scopes, permissions) = own.unwrap_or((plain, 0));
        let asked = !request.scopes.is_empty() && !(place == Place::Account && request.scopes.iter().any(|s| s == BOT));
        let scopes = if asked { request.scopes.clone() } else { scopes };
        let permissions = if place == Place::Account { 0 } else { request.permissions.unwrap_or(permissions) };
        Some(Offer { place, scopes, permissions })
    };
    let wanted = |place: &Place| request.place.is_none_or(|p| p == *place);
    let offers: Vec<Offer> = [Place::Server, Place::Account].into_iter().filter(wanted).filter_map(offer).collect();
    (!offers.is_empty()).then(|| Found {
        name: app["name"].as_str().unwrap_or("This app").to_owned(),
        icon: app["icon"].as_str().map(|hash| discord::app_icon_url(id, hash)),
        about: app["description"].as_str().unwrap_or_default().lines().next().unwrap_or_default().to_owned(),
        offers,
    })
}

// The call that adds it. `keep` is what's left of the asked permissions.
fn authorize(app_id: &str, offer: &Offer, guild_id: Option<&str>, keep: u64) -> (String, Value) {
    let path = format!("/oauth2/authorize?client_id={app_id}&scope={}", offer.scopes.join("+"));
    let mut body = json!({ "authorize": true, "permissions": keep.to_string(), "integration_type": offer.place.wire() });
    if let Some(guild) = guild_id.filter(|_| offer.place == Place::Server) {
        body["guild_id"] = json!(guild);
    }
    (path, body)
}

struct AddApp {
    waffle: WeakEntity<Waffle>,
    request: Request,
    app: Load<Found>,
    servers: Vec<(String, String)>,
    offer: usize,
    server: String,
    choosing: bool,
    // The second step: what the bot may do.
    granting: bool,
    held_back: u64,
    busy: bool,
    error: Option<SharedString>,
}

impl AddApp {
    fn arrived(&mut self, app: Load<Found>) {
        self.app = app;
    }

    fn picked(&self) -> Option<Offer> {
        let Load::Ready(app) = &self.app else { return None };
        app.offers.get(self.offer).cloned()
    }

    fn next(&mut self, cx: &mut Context<Self>) {
        let Some(offer) = self.picked() else { return };
        if offer.permissions != 0 && !self.granting {
            (self.granting, self.choosing) = (true, false);
            return cx.notify();
        }
        self.add(offer, cx);
    }

    fn add(&mut self, offer: Offer, cx: &mut Context<Self>) {
        let Some(client) = self.waffle.read_with(cx, |this, _| this.client.clone()).ok().flatten() else { return };
        (self.busy, self.error) = (true, None);
        cx.notify();
        let (path, body) = authorize(&self.request.app_id, &offer, Some(&self.server), offer.permissions & !self.held_back);
        let (name, server) = (match &self.app {
            Load::Ready(app) => app.name.clone(),
            _ => "The app".to_owned(),
        }, self.servers.iter().find(|(id, _)| *id == self.server).map(|(_, name)| name.clone()));
        let (captcha_url, mut captcha_urls) = futures::channel::mpsc::unbounded::<String>();
        cx.spawn(async move |_, cx| {
            while let Some(url) = futures::StreamExt::next(&mut captcha_urls).await {
                cx.update(|cx: &mut App| cx.open_url(&url));
            }
        })
        .detach(); // lint-allow(detached-task): ends when the captcha channel closes, which is when the request finishes
        let waffle = self.waffle.clone();
        cx.spawn(async move |view, cx| {
            let result = client.call_with_captcha(Method::POST, path, Some(body), captcha_url).await;
            waffle
                .update(cx, |this, cx| match result {
                    Ok(_) => {
                        if view.upgrade().is_some() {
                            this.close_admin_dialog(cx);
                        }
                        let place = match (offer.place, server) {
                            (Place::Server, Some(server)) => server,
                            _ => "your account".to_owned(),
                        };
                        this.show_toast(format!("{name} was added to {place}"), cx);
                    }
                    Err(error) => admin_dialog::refused(&view, error.text, |form, error| (form.busy, form.error) = (false, Some(error)), this, cx),
                })
                .ok();
        })
        .detach(); // lint-allow(detached-task): one request: ends when it returns
    }

    fn place_step(&self, app: &Found, offer: &Offer, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let tabs = (app.offers.len() > 1).then(|| {
            let view = cx.weak_entity();
            let labels: Vec<&'static str> = app.offers.iter().map(|o| if o.place == Place::Server { "Add to Server" } else { "Add to My Apps" }).collect();
            ui::Tabs::new("add-app-place").labels(&labels).value(self.offer).on_value_change(move |i, _, cx| {
                view.update(cx, |v, cx| {
                    (v.offer, v.choosing) = (i, false);
                    cx.notify(); // lint-allow(waffle-notify): notifies the dialog's own entity, not Waffle
                })
                .ok();
            })
        });
        let body = match offer.place {
            Place::Account => ui::settings_caption("Use this app anywhere on Discord: in servers, direct messages and group chats.", cx).into_any_element(),
            Place::Server => {
                let select = admin_dialog::select("add-app-server", &self.servers, &self.server, "Select a server", self.choosing, |v: &mut Self, open| v.choosing = open, |v, id, _| v.server = id, cx);
                ui::Field::new("Add to server", cx).child(select).child(ui::FieldDescription::new("This requires you to have Manage Server permission in the server.", None, cx)).into_any_element()
            }
        };
        tabs.map(IntoElement::into_any_element).into_iter().chain([body]).collect()
    }

    fn grant_step(&self, app: &Found, offer: &Offer, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let server = self.servers.iter().find(|(id, _)| *id == self.server).map_or("your server", |(_, name)| name.as_str());
        let asked: Vec<&'static Permission> = perms::GROUPS.iter().flat_map(|g| g.items).filter(|p| offer.permissions & p.bit != 0).collect();
        let rows = asked.into_iter().map(|p| {
            let on = self.held_back & p.bit == 0;
            let mark = ui::Checkbox::mark(if on { ui::Check::On } else { ui::Check::Off });
            ui::pick_row(SharedString::from(format!("add-app-perm-{}", p.bit)), mark, p.name, None, cx).on_click(cx.listener(move |v, _, _, cx| {
                v.held_back ^= p.bit;
                cx.notify();
            }))
        });
        // lint-allow(unvirtualized-list): the permissions one app asks for, fifty at most
        let list = ui::col().max_h(px(LIST)).children(rows);
        vec![
            div().text_color(palette::text(cx)).child(format!("Confirm that you want to grant {} the following permissions on {server}:", app.name)).into_any_element(),
            ui::ScrollArea::fading("add-app-perms", list, palette::surface(palette::Level::Raised, cx)).into_any_element(),
        ]
    }
}

impl Render for AddApp {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("AddApp");
        let app = match &self.app {
            Load::Ready(app) => app.clone(),
            Load::Loading => return ui::col().gap_4().child(admin_dialog::head("Add App", "", cx)).child(ui::Skeleton::rows("add-app-loading", 3, true)),
            Load::Failed(error) => {
                let actions = admin_dialog::actions(&self.waffle, "Open in Browser", ui::ButtonVariant::Default, true, None, |v: &mut Self, _, cx| {
                    crate::link_preview::open_web(&format!("https://discord.com/oauth2/authorize?client_id={}", v.request.app_id), cx);
                    admin_dialog::close(&v.waffle, cx);
                }, cx);
                return ui::col().gap_4().child(admin_dialog::head("Add App", "", cx)).child(ui::FieldError::new(error.clone(), cx)).child(actions);
            }
        };
        let Some(offer) = self.picked() else { return ui::col() };
        let icon = match &app.icon {
            Some(url) => ui::Avatar::new(url.clone(), ICON).flex_none().into_any_element(),
            None => ui::ItemMedia::icon(Glyph::Apps, palette::selected(cx), palette::muted(cx)).flex_none().into_any_element(),
        };
        let body = if self.granting { self.grant_step(&app, &offer, cx) } else { self.place_step(&app, &offer, cx) };
        let label = if offer.permissions != 0 && !self.granting { "Continue" } else { "Authorize" };
        let ready = offer.place == Place::Account || !self.server.is_empty();
        let back = (self.granting && !self.busy).then(|| {
            ui::Button::new("add-app-back").variant(ui::ButtonVariant::Ghost).child("Back").on_click(cx.listener(|v, _, _, cx| {
                v.granting = false;
                cx.notify();
            }))
        });
        let actions = admin_dialog::actions(&self.waffle, label, ui::ButtonVariant::Default, ready, self.busy.then_some("Adding"), |v: &mut Self, _, cx| v.next(cx), cx);
        ui::col()
            .gap_4()
            .child(ui::row().gap_3().child(icon).child(div().flex_1().min_w_0().child(admin_dialog::head(format!("Add {}", app.name), app.about.clone(), cx))))
            .children(body)
            .children(self.error.clone().map(|e| ui::FieldError::new(e, cx)))
            .child(ui::row().gap_2().children(back).child(div().flex_1().min_w_0().child(actions)))
    }
}

impl Waffle {
    pub(crate) fn open_add_app(&mut self, request: Request, cx: &mut Context<Self>) {
        let (view, id) = (self.show_add_app(request.clone(), Load::Loading, cx), request.app_id.clone());
        let Some(client) = self.client.clone() else { return };
        cx.spawn(async move |_, cx| {
            let answer = client.call(Method::GET, format!("/applications/{id}/rpc"), None).await;
            let app = match answer {
                Ok(app) => found(&app, &request).map_or_else(|| Load::Failed("This app can't be added from here.".into()), Load::Ready),
                Err(error) => Load::Failed(error),
            };
            view.update(cx, |v, cx| {
                v.arrived(app);
                cx.notify(); // lint-allow(global-notify, waffle-notify): notifies the dialog's own entity, not Waffle
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): one request: ends when it returns
    }

    fn show_add_app(&mut self, request: Request, app: Load<Found>, cx: &mut Context<Self>) -> WeakEntity<AddApp> {
        let me = self.my_id();
        let servers: Vec<(String, String)> = self.guilds.iter().filter(|g| g.can(me, perm::MANAGE_GUILD)).map(|g| (g.id.clone(), g.name.clone())).collect();
        // The link's server, else the open one, when you may add to it.
        let known = |id: &Option<String>| id.clone().filter(|id| servers.iter().any(|(s, _)| s == id));
        let server = known(&request.guild_id).or_else(|| known(&self.guild_id)).unwrap_or_default();
        let waffle = cx.weak_entity();
        let view = cx.new(|_| AddApp { waffle, request, app, servers, offer: 0, server, choosing: false, granting: false, held_back: 0, busy: false, error: None });
        let weak = view.downgrade();
        self.open_admin_dialog(view, ui::DIALOG_SM, cx);
        weak
    }

    /// `add-app`: a made-up app that goes in a server or on your account; `-grant` is its second step.
    #[cfg(debug_assertions)]
    pub(crate) fn demo_add_app(&mut self, granting: bool, cx: &mut Context<Self>) {
        let app = json!({ "id": "555", "name": "Scorekeeper", "description": "Keeps score for your game nights.", "integration_types_config": {
            "0": { "oauth2_install_params": { "scopes": [BOT, COMMANDS], "permissions": (perm::MANAGE_ROLES | perm::KICK_MEMBERS | perm::SEND_MESSAGES | perm::MANAGE_MESSAGES | perm::ATTACH_FILES | perm::ADD_REACTIONS).to_string() } },
            "1": { "oauth2_install_params": { "scopes": [COMMANDS], "permissions": "0" } }
        } });
        let request = Request::app("555");
        let Some(app) = found(&app, &request) else { return };
        let view = self.show_add_app(request, Load::Ready(app), cx);
        view.update(cx, |v, _| v.granting = granting).ok();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_links_that_install_open_here() {
        let read = Request::read("https://discord.com/oauth2/authorize?client_id=7&scope=bot%20applications.commands&permissions=8&guild_id=3").unwrap();
        assert_eq!(read, Request { app_id: "7".into(), scopes: vec![BOT.into(), COMMANDS.into()], permissions: Some(8), guild_id: Some("3".into()), place: None });
        assert_eq!(Request::read("https://discord.com/api/oauth2/authorize?client_id=7&scope=bot").unwrap().scopes, [BOT]);
        assert_eq!(Request::read("https://discord.com/oauth2/authorize?client_id=7"), Some(Request::app("7")));
        for url in [
            "https://discord.com/oauth2/authorize?client_id=7&scope=identify%20email",
            "https://discord.com/oauth2/authorize?client_id=7&scope=bot&redirect_uri=https%3A%2F%2Fx.test",
            "https://discord.com/oauth2/authorize?scope=bot",
            "https://evil.example/oauth2/authorize?client_id=7&scope=bot",
        ] {
            assert_eq!(Request::read(url), None, "{url}");
        }
    }

    #[test]
    fn an_app_goes_where_it_says_it_can() {
        let app = json!({ "id": "7", "name": "Trivia", "integration_types_config": { "0": { "oauth2_install_params": { "scopes": ["bot"], "permissions": "8" } }, "1": {} } });
        let offers = found(&app, &Request::app("7")).unwrap().offers;
        assert_eq!(offers, [Offer { place: Place::Server, scopes: vec![BOT.into()], permissions: 8 }, Offer { place: Place::Account, scopes: vec![COMMANDS.into()], permissions: 0 }]);
        let linked = Request::read("https://discord.com/oauth2/authorize?client_id=7&scope=bot&permissions=2&integration_type=0").unwrap();
        assert_eq!(found(&app, &linked).unwrap().offers, [Offer { place: Place::Server, scopes: vec![BOT.into()], permissions: 2 }]);
        let old = json!({ "id": "7", "name": "Trivia", "install_params": { "scopes": ["bot"], "permissions": "16" } });
        assert_eq!(found(&old, &Request::app("7")).unwrap().offers, [Offer { place: Place::Server, scopes: vec![BOT.into()], permissions: 16 }]);
        assert_eq!(found(&json!({ "id": "7", "integration_types_config": {} }), &Request::app("7")), None);
    }

    #[test]
    fn adding_names_the_server_only_when_there_is_one() {
        let server = Offer { place: Place::Server, scopes: vec![BOT.into(), COMMANDS.into()], permissions: 8 };
        assert_eq!(authorize("7", &server, Some("3"), 0), ("/oauth2/authorize?client_id=7&scope=bot+applications.commands".into(), json!({ "authorize": true, "permissions": "0", "integration_type": 0, "guild_id": "3" })));
        let mine = Offer { place: Place::Account, scopes: vec![COMMANDS.into()], permissions: 0 };
        assert_eq!(authorize("7", &mine, Some("3"), 0).1, json!({ "authorize": true, "permissions": "0", "integration_type": 1 }));
    }
}
