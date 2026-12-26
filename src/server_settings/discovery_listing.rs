// The server's listing in Server Discovery: what it's filed under, what finds it, whether it meets Discord's
// requirements, and putting it up or taking it down.
use gpui_kit::{
    AnyElement, AppContext as _, Context, Entity, Focusable, InteractiveElement, IntoElement, ParentElement, Render, ScrollHandle, SharedString, StatefulInteractiveElement, Styled, WeakEntity, Window,
    component::input::{Input, InputEvent, InputState},
    div, px,
};
use serde_json::{Value, json};

use super::{
    api::{self, Call},
    perms,
};
use crate::{
    Waffle, admin_dialog,
    channel_settings::Load,
    discord::Method,
    icons::Glyph,
    palette,
    ui::{self, Notice},
};

const DISCOVERABLE: &str = "DISCOVERABLE";
const MOST_SUBCATEGORIES: usize = 5;
const MOST_KEYWORDS: usize = 10;
// Discord's id for the front page, which nothing can be filed under.
const HOME: u64 = 0;
// "Other": a primary category though Discord doesn't mark it as one.
const OTHER: u64 = 13;
const FORM_HEIGHT: f32 = 420.;
// The select a list opens under.
const DROP: f32 = 40.;
// Discord's usual floor, for an answer that leaves it out.
const MINIMUM_MEMBERS: u64 = 1000;

#[derive(Clone, Debug, PartialEq)]
struct Category {
    id: u64,
    name: String,
    primary: bool,
}

fn parse_categories(v: &Value) -> Vec<Category> {
    let one = |c: &Value| {
        let id = c["id"].as_u64().filter(|id| *id != HOME)?;
        let name = c["name"].as_str().or(c["name"]["default"].as_str())?.to_owned();
        Some(Category { id, name, primary: c["is_primary"] == true || id == OTHER })
    };
    let mut all: Vec<Category> = v.as_array().into_iter().flatten().filter_map(one).collect();
    all.sort_by_cached_key(|c| (c.id == OTHER, c.name.to_lowercase()));
    all
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Meta {
    primary: Option<u64>,
    subcategories: Vec<u64>,
    keywords: Vec<String>,
    emoji: bool,
}

impl Meta {
    fn parse(v: &Value) -> Self {
        Meta {
            primary: v["primary_category_id"].as_u64(),
            subcategories: v["category_ids"].as_array().into_iter().flatten().filter_map(Value::as_u64).collect(),
            keywords: v["keywords"].as_array().into_iter().flatten().filter_map(|k| k.as_str().map(str::to_owned)).collect(),
            emoji: v["emoji_discoverability_enabled"] == true,
        }
    }
}

// Words between commas, each once; Discord allows letters, digits, spaces and dashes.
fn keywords(text: &str) -> Result<Vec<String>, &'static str> {
    let mut out: Vec<String> = Vec::new();
    for word in text.split(',').map(str::trim).filter(|w| !w.is_empty()) {
        if !word.chars().all(|c| c.is_alphanumeric() || c == '-' || c == ' ') {
            return Err("Dashes are the only special character allowed.");
        }
        if !out.iter().any(|w| w.eq_ignore_ascii_case(word)) {
            out.push(word.to_owned());
        }
    }
    if out.len() > MOST_KEYWORDS { Err("You can add up to 10.") } else { Ok(out) }
}

// Everything that has to be sent for `new` to stand. Discord's client sends the whole record, so what
// Waffle doesn't edit (reasons to join, links, about) goes back as it came.
fn save_calls(guild_id: &str, record: &Value, old: &Meta, new: &Meta) -> Vec<Call> {
    let mut calls = Vec::new();
    if (old.primary, &old.keywords, old.emoji) != (new.primary, &new.keywords, new.emoji) {
        let mut body = json!({ "primary_category_id": new.primary, "keywords": new.keywords, "emoji_discoverability_enabled": new.emoji });
        for key in ["reasons_to_join", "social_links", "about"] {
            if !record[key].is_null() {
                body[key] = record[key].clone();
            }
        }
        calls.push(Call::new(Method::PATCH, format!("/guilds/{guild_id}/discovery-metadata"), Some(body)));
    }
    let category = |method, id: &u64| Call::new(method, format!("/guilds/{guild_id}/discovery-categories/{id}"), None);
    calls.extend(old.subcategories.iter().filter(|id| !new.subcategories.contains(id)).map(|id| category(Method::DELETE, id)));
    calls.extend(new.subcategories.iter().filter(|id| !old.subcategories.contains(id)).map(|id| category(Method::PUT, id)));
    calls
}

// One of Discord's requirements, and whether the server meets it; None while Discord is still counting.
#[derive(Clone, Debug, PartialEq)]
struct Need {
    met: Option<bool>,
    text: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Needs {
    enough: bool,
    list: Vec<Need>,
}

fn parse_needs(v: &Value) -> Needs {
    let on = |key: &str| v[key] == true;
    let (members, days) = (v["minimum_size"].as_u64().unwrap_or(MINIMUM_MEMBERS), v["minimum_age"].as_u64().unwrap_or(0));
    let need = |met: bool, yes: String, no: String| Need { met: Some(met), text: if met { yes } else { no } };
    let words = v["nsfw_properties"].as_object().is_none_or(|bad| bad.values().all(|v| v.is_null() || *v == false || v.as_array().is_some_and(Vec::is_empty)));
    let mut list = vec![
        need(on("safe_environment"), "Safe Environment".into(), "Flagged By Trust & Safety".into()),
        need(on("size"), format!("{members}+ Members"), format!("Fewer Than {members} Members")),
    ];
    if days > 0 {
        list.push(need(on("age"), "Meets Age Requirement".into(), format!("Server Too Young: it has to be at least {} old", super::view::plural(days, "day", "days"))));
    }
    list.push(need(words, "No Bad Content".into(), "Bad Content Found: check the server's name, description and channel names".into()));
    list.push(need(on("protected"), "2FA Requirement For Moderation Enabled".into(), "Turn on the 2FA requirement for moderator actions".into()));
    list.push(if on("health_score_pending") {
        Need { met: None, text: "Waiting on Server Activity Metrics".into() }
    } else {
        need(on("healthy"), "Passed Server Activity Requirements".into(), "Failed Server Activity Requirements".into())
    });
    Needs { enough: on("sufficient"), list }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Picking {
    Primary,
    Subcategories,
}

struct Listing {
    waffle: WeakEntity<Waffle>,
    guild_id: String,
    admin: bool,
    listed: bool,
    categories: Vec<Category>,
    // Discord's record as it stands, and the parts edited here.
    record: Load<Value>,
    saved: Meta,
    draft: Meta,
    needs: Load<Needs>,
    words: Entity<InputState>,
    picking: Option<Picking>,
    busy: bool,
    error: Option<SharedString>,
    scroll: ScrollHandle,
}

impl Listing {
    fn load(&mut self, cx: &mut Context<Self>) {
        (self.record, self.needs, self.error) = (Load::Loading, Load::Loading, None);
        let (waffle, guild) = (self.waffle.clone(), self.guild_id.clone());
        let views = [cx.weak_entity(), cx.weak_entity(), cx.weak_entity()];
        waffle
            .update(cx, |this, cx| {
                let [categories, record, needs] = views;
                let get = |path: String| Call::new(Method::GET, path, None);
                // Without the names nothing can be filed, and the record's own failure says so.
                this.server_call(get("/discovery/categories?locale=en-US&primary_only=false".into()), move |_, result, cx| {
                    categories.update(cx, |v, cx| {
                        match result {
                            Ok(body) => v.categories = parse_categories(&body),
                            Err(error) => v.record = Load::Failed(error),
                        }
                        cx.notify(); // lint-allow(global-notify): notifies the dialog's own entity, not Waffle
                    })
                    .ok();
                }, cx);
                let main = this.main_window;
                this.server_call(get(format!("/guilds/{guild}/discovery-metadata")), move |_, result, cx| {
                    // The keywords' field needs the window, which is borrowed until this update ends.
                    cx.defer(move |cx| {
                        main.update(cx, |_, window, cx| record.update(cx, |v, cx| v.take(result, window, cx))).ok();
                    });
                }, cx);
                this.server_call(get(format!("/guilds/{guild}/discovery-requirements")), move |_, result, cx| {
                    needs.update(cx, |v, cx| {
                        v.needs = result.map_or_else(Load::Failed, |body| Load::Ready(parse_needs(&body)));
                        cx.notify(); // lint-allow(global-notify): notifies the dialog's own entity, not Waffle
                    })
                    .ok();
                }, cx);
            })
            .ok();
        cx.notify();
    }

    fn take(&mut self, result: Result<Value, String>, window: &mut Window, cx: &mut Context<Self>) {
        match result {
            Ok(body) => {
                self.saved = Meta::parse(&body);
                self.draft = self.saved.clone();
                let words = self.saved.keywords.join(", ");
                self.words.update(cx, |s, cx| s.set_value(words, window, cx));
                self.record = Load::Ready(body);
            }
            Err(error) => self.record = Load::Failed(error),
        }
        cx.notify();
    }

    // The draft with the keywords as typed, or what's wrong with them.
    fn edited(&self, cx: &gpui_kit::App) -> Result<Meta, &'static str> {
        Ok(Meta { keywords: keywords(&self.words.read(cx).value())?, ..self.draft.clone() })
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let (Load::Ready(record), Ok(new)) = (&self.record, self.edited(cx)) else { return };
        let calls = save_calls(&self.guild_id, record, &self.saved, &new);
        (self.busy, self.error) = (true, None);
        self.send(calls, new, cx);
        cx.notify();
    }

    // One after another: Discord answers for each category on its own, and the first refusal stops the rest.
    fn send(&mut self, mut calls: Vec<Call>, new: Meta, cx: &mut Context<Self>) {
        if calls.is_empty() {
            (self.busy, self.saved, self.draft) = (false, new.clone(), new);
            return cx.notify();
        }
        let (call, view) = (calls.remove(0), cx.weak_entity());
        self.waffle
            .update(cx, |this, cx| {
                this.server_call(call, move |this, result, cx| match result {
                    // After this update: sending the next one asks through Waffle, which is being changed now.
                    Ok(_) => cx.defer(move |cx| _ = view.update(cx, |v, cx| v.send(calls, new, cx))),
                    Err(error) => admin_dialog::refused(&view, error, |v, error| (v.busy, v.error) = (false, Some(error)), this, cx),
                }, cx);
            })
            .ok();
    }

    fn list(&mut self, on: bool, cx: &mut Context<Self>) {
        let (guild_id, view) = (self.guild_id.clone(), cx.weak_entity());
        let (title, body, verb) = if on {
            ("Enable Discovery", "Anyone can join your server directly through Server Discovery.", "Enable Discovery")
        } else {
            ("Disable Discovery", "Only people with an invite can join from now on.", "Disable Discovery")
        };
        self.waffle.update(cx, |this, cx| this.confirm(title, body, verb, move |this, _, cx| this.set_listed(guild_id.clone(), on, view.clone(), cx), cx)).ok();
    }

    fn pick_subcategory(&mut self, id: u64) {
        match self.draft.subcategories.iter().position(|c| *c == id) {
            Some(at) => drop(self.draft.subcategories.remove(at)),
            None if self.draft.subcategories.len() < MOST_SUBCATEGORIES => self.draft.subcategories.push(id),
            None => self.error = Some("You can add up to 5 subcategories.".into()),
        }
    }

    fn requirements(&self, cx: &mut Context<Self>) -> AnyElement {
        let inner = match &self.needs {
            Load::Loading => ui::col().gap_2().child(div().text_color(palette::muted(cx)).child("Checking if your server passes requirements...")).child(ui::Skeleton::new("discovery-needs").h_3().w_full()).into_any_element(),
            Load::Failed(error) => ui::FieldError::new(format!("Couldn't check them: {error}"), cx).into_any_element(),
            Load::Ready(needs) => ui::col()
                .gap_1p5()
                .children(needs.list.iter().map(|need| {
                    let (glyph, ink) = match need.met {
                        Some(true) => (Glyph::Checkmark, palette::success()),
                        Some(false) => (Glyph::X, palette::danger_ink(cx)),
                        None => (Glyph::Clock, palette::muted(cx)),
                    };
                    ui::row().items_start().gap_2().child(ui::Icon::new(glyph).size(ui::ICON_MD).flex_none().text_color(ink)).child(div().flex_1().min_w_0().text_color(palette::text(cx)).child(need.text.clone()))
                }))
                .into_any_element(),
        };
        ui::Field::new("Requirements", cx).child(inner).into_any_element()
    }

    fn subcategories(&self, cx: &mut Context<Self>) -> AnyElement {
        let open = self.picking == Some(Picking::Subcategories);
        let names: Vec<&str> = self.categories.iter().filter(|c| self.draft.subcategories.contains(&c.id)).map(|c| c.name.as_str()).collect();
        let label = if names.is_empty() { "Get more specific, if you want".to_owned() } else { names.join(", ") };
        let trigger = ui::Select::new("discovery-subcategories", None, label, open, cx).on_click(cx.listener(move |this, _, _, cx| {
            this.picking = (!open).then_some(Picking::Subcategories);
            cx.notify();
        }));
        let list = open.then(|| {
            let options: Vec<(String, String, bool)> = self.categories.iter().filter(|c| Some(c.id) != self.draft.primary).map(|c| (c.id.to_string(), c.name.clone(), self.draft.subcategories.contains(&c.id))).collect();
            let (toggler, closer) = (cx.weak_entity(), cx.weak_entity());
            let toggle = move |id: String, _: &mut Window, cx: &mut gpui_kit::App| {
                toggler
                    .update(cx, |this, cx| {
                        if let Ok(id) = id.parse() {
                            this.error = None;
                            this.pick_subcategory(id);
                            cx.notify();
                        }
                    })
                    .ok();
            };
            let dismiss = move |_: &mut Window, cx: &mut gpui_kit::App| {
                closer
                    .update(cx, |this, cx| {
                        this.picking = None;
                        cx.notify();
                    })
                    .ok();
            };
            ui::Select::check_options("discovery-subcategory-options", &options, DROP, toggle, dismiss, cx)
        });
        ui::Field::new("Subcategories", cx).child(div().relative().w_full().child(trigger).children(list)).into_any_element()
    }

    fn form(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut primary: Vec<(String, String)> = self.categories.iter().filter(|c| c.primary).map(|c| (c.id.to_string(), c.name.clone())).collect();
        // One it's already filed under still shows, primary or not.
        if let Some(kept) = self.categories.iter().find(|c| Some(c.id) == self.draft.primary && !c.primary) {
            primary.push((kept.id.to_string(), kept.name.clone()));
        }
        let chosen = self.draft.primary.map(|id| id.to_string()).unwrap_or_default();
        let open = self.picking == Some(Picking::Primary);
        let toggle = |v: &mut Self, open: bool| v.picking = open.then_some(Picking::Primary);
        let pick = |v: &mut Self, id: String, _: &mut Context<Self>| {
            v.draft.primary = id.parse().ok();
            v.draft.subcategories.retain(|c| Some(*c) != v.draft.primary);
        };
        let category = admin_dialog::select("discovery-category", &primary, &chosen, "Select a category", open, toggle, pick, cx);
        let focus = self.words.read(cx).focus_handle(cx);
        let wrong = self.edited(cx).err();
        let words = ui::Input::new("discovery-keywords", Input::new(&self.words).appearance(false), &focus).error(wrong.is_some());
        ui::col()
            .gap_4()
            .child(ui::Field::new("Server Category", cx).child(category))
            .child(self.subcategories(cx))
            .child(ui::Field::new("Search Keywords", cx).child(words).child(ui::FieldDescription::new("Up to 10, separated by commas. Dashes are the only special character allowed.", None, cx)).children(wrong.map(|w| ui::FieldError::new(w, cx))))
            .child(admin_dialog::switch_row("discovery-emoji", "Show Emoji/Sticker Info When Clicked", "People who click your emoji or stickers in any chat can see and join your server.", self.draft.emoji, None, |v: &mut Self| v.draft.emoji = !v.draft.emoji, cx))
            .child(self.requirements(cx))
            .into_any_element()
    }
}

impl Render for Listing {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("Listing");
        let title = if self.listed { "Your server is on Server Discovery" } else { "Get your server ready for Discovery" };
        let body = ui::col().gap_4().child(admin_dialog::head(title, "Getting listed in Server Discovery allows anyone to find and join your server. Its name, icon and description come from the Server Profile page.", cx));
        let form = match &self.record {
            Load::Loading => return body.child(ui::col().gap_3().children((0..4usize).map(|i| ui::Skeleton::new(("discovery-loading", i)).h_10().w_full()))),
            Load::Failed(error) => {
                let retry = ui::Button::retry("discovery-retry").on_click(cx.listener(|this, _, _, cx| this.load(cx)));
                return body.child(ui::Alert::with_actions(Notice::Danger, Glyph::WarningCircle, "Couldn't load the listing", error.clone(), retry, cx));
            }
            Load::Ready(_) => self.form(cx),
        };
        let edited = self.edited(cx);
        let changed = edited.as_ref().is_ok_and(|new| *new != self.saved);
        let enough = matches!(&self.needs, Load::Ready(needs) if needs.enough);
        let listed = self.listed;
        let why = match (self.admin, listed) {
            (false, _) => Some("Only server administrators can enable and disable Discovery."),
            (true, true) => None,
            (true, false) if !enough => Some("Your server does not meet all the requirements."),
            (true, false) if self.saved.primary.is_none() => Some("Pick a server category and save it first."),
            (true, false) if changed => Some("Save your changes first."),
            (true, false) => None,
        };
        let list = ui::Button::new("discovery-list")
            .variant(if listed { ui::ButtonVariant::Destructive } else { ui::ButtonVariant::Secondary })
            .disabled(why.is_some() || self.busy)
            .child(if listed { "Disable Discovery" } else { "Enable Discovery" })
            .on_click(cx.listener(move |this, _, _, cx| this.list(!listed, cx)));
        let content = ui::col().id("discovery-form").max_h(px(FORM_HEIGHT)).child(form);
        body.child(ui::ScrollArea::faded(content, &self.scroll, palette::surface(palette::Level::Overlay, cx)))
            .children(self.error.clone().map(|e| ui::FieldError::new(e, cx)))
            .children(why.map(|why| ui::settings_caption(why, cx)))
            .child(
                ui::row()
                    .justify_between()
                    .child(list)
                    .child(admin_dialog::actions(&self.waffle, "Save Changes", ui::ButtonVariant::Default, changed, self.busy.then_some("Saving"), |v: &mut Self, _, cx| v.save(cx), cx)),
            )
    }
}

impl Waffle {
    // The Community page's way in.
    pub(super) fn discovery_row(&self, guild_id: &str, cx: &mut Context<Self>) -> AnyElement {
        let listed = self.with_access(guild_id, |me| me.feature(DISCOVERABLE)).unwrap_or(false);
        let detail = if listed { "Anyone can find and join this server in Server Discovery." } else { "Let people find and join this server on Discord." };
        let guild = guild_id.to_owned();
        let open = ui::Button::new("ss-discovery-open").variant(ui::ButtonVariant::Secondary).child(if listed { "Edit Listing" } else { "Set Up" }).on_click(cx.listener(move |this, _, window, cx| this.open_discovery_listing(&guild, window, cx)));
        ui::Card::new(cx).child(ui::Item::setting("ss-discovery", false, cx).child(ui::settings_text("Server Discovery", Some(detail), cx)).child(open)).into_any_element()
    }

    fn show_discovery(&mut self, guild_id: &str, window: &mut Window, cx: &mut Context<Self>) -> Entity<Listing> {
        let (admin, listed) = self.with_access(guild_id, |me| (me.has(perms::ADMINISTRATOR), me.feature(DISCOVERABLE))).unwrap_or_default();
        let waffle = cx.weak_entity();
        let words = cx.new(|cx| InputState::new(window, cx).placeholder("e.g. baking, bread, home-cooking"));
        let guild_id = guild_id.to_owned();
        let view = cx.new(|cx: &mut Context<Listing>| {
            cx.subscribe(&words, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify(); // lint-allow(global-notify): notifies the dialog's own entity, not Waffle
                }
            })
            .detach(); // lint-allow(detached-task): the subscription ends with the dialog that owns the field
            Listing { waffle, guild_id, admin, listed, categories: Vec::new(), record: Load::Loading, saved: Meta::default(), draft: Meta::default(), needs: Load::Loading, words, picking: None, busy: false, error: None, scroll: ScrollHandle::new() }
        });
        self.open_admin_dialog(view.clone(), ui::DIALOG_MD, cx);
        view
    }

    fn open_discovery_listing(&mut self, guild_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let view = self.show_discovery(guild_id, window, cx);
        // After this update: loading asks through Waffle, which is being changed now.
        cx.defer(move |cx| view.update(cx, |v, cx| v.load(cx)));
    }

    fn set_listed(&mut self, guild_id: String, on: bool, view: WeakEntity<Listing>, cx: &mut Context<Self>) {
        let Some(guild) = self.guilds.iter().find(|g| g.id == guild_id) else { return };
        let call = api::set_feature(&guild_id, &guild.features, DISCOVERABLE, on);
        self.server_call(call, move |this, result, cx| match result {
            Ok(body) => {
                this.guild_answered(&guild_id, &body, cx);
                view.update(cx, |v, cx| {
                    v.listed = on;
                    cx.notify(); // lint-allow(global-notify): notifies the dialog's own entity, not Waffle
                })
                .ok();
            }
            Err(error) => admin_dialog::refused(&view, error, |v, error| v.error = Some(error), this, cx),
        }, cx);
    }

    #[cfg(debug_assertions)]
    pub(super) fn demo_discovery(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let view = self.show_discovery("1", window, cx);
        view.update(cx, |v, cx| {
            v.categories = parse_categories(&json!([{ "id": 1, "name": "Gaming", "is_primary": true }, { "id": 5, "name": "Science & Tech", "is_primary": true }, { "id": 27, "name": "Programming" }, { "id": 31, "name": "Open Source" }, { "id": 13, "name": "Other" }]));
            v.needs = Load::Ready(parse_needs(&json!({ "safe_environment": true, "size": false, "minimum_size": 1000, "age": true, "minimum_age": 56, "protected": true, "health_score_pending": true })));
            v.admin = true;
            v.take(Ok(json!({ "primary_category_id": 5, "category_ids": [27, 31], "keywords": ["rust", "gpui", "late-night"], "emoji_discoverability_enabled": true })), window, cx);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categories_leave_out_home_and_end_with_other() {
        let all = parse_categories(&json!([{ "id": 0, "name": "Home" }, { "id": 13, "name": "Other" }, { "id": 27, "name": "Programming" }, { "id": 1, "name": "Gaming", "is_primary": true }]));
        assert_eq!(all.iter().map(|c| (c.name.as_str(), c.primary)).collect::<Vec<_>>(), [("Gaming", true), ("Programming", false), ("Other", true)]);
    }

    #[test]
    fn keywords_are_checked_as_discord_does() {
        assert_eq!(keywords("rust, late-night,, Rust ").unwrap(), ["rust", "late-night"]);
        assert_eq!(keywords("c++"), Err("Dashes are the only special character allowed."));
        assert!(keywords("a,b,c,d,e,f,g,h,i,j,k").is_err());
    }

    #[test]
    fn a_save_sends_only_what_changed_and_keeps_the_rest_of_the_record() {
        let record = json!({ "about": "Hi", "social_links": null });
        let old = Meta { primary: Some(1), subcategories: vec![5, 27], ..Default::default() };
        assert!(save_calls("9", &record, &old, &old).is_empty());
        let calls = save_calls("9", &record, &old, &Meta { subcategories: vec![27, 31], ..old.clone() });
        let sent: Vec<_> = calls.iter().map(|c| (c.method.clone(), c.path.as_str())).collect();
        assert_eq!(sent, [(Method::DELETE, "/guilds/9/discovery-categories/5"), (Method::PUT, "/guilds/9/discovery-categories/31")]);
        let body = save_calls("9", &record, &old, &Meta { emoji: true, ..old.clone() }).remove(0).body.unwrap();
        assert_eq!(body, json!({ "primary_category_id": 1, "keywords": [], "emoji_discoverability_enabled": true, "about": "Hi" }));
    }

    #[test]
    fn requirements_say_which_are_missing() {
        let needs = parse_needs(&json!({ "safe_environment": true, "size": false, "minimum_size": 500, "health_score_pending": true, "sufficient": false }));
        assert!(!needs.enough);
        assert_eq!(needs.list[1], Need { met: Some(false), text: "Fewer Than 500 Members".into() });
        assert_eq!(needs.list.last().and_then(|n| n.met), None);
    }
}
