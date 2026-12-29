// The server's public profile: its banner colour, its traits and who can see it. It's a separate endpoint from
// the server's own settings, so each change saves at once.
use gpui_kit::{
    AnyElement, AppContext as _, Context, Entity, Focusable as _, IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Subscription, WeakEntity, Window,
    component::input::{Input, InputEvent, InputState},
};
use serde_json::{Value, json};

use super::api::Call;
use crate::{
    EmojiTarget, Waffle, admin_dialog,
    channel_settings::Load,
    crop_dialog::Picked,
    discord::{Emoji, Method},
    icons::Glyph,
    palette, ui,
};

const MAX_TRAITS: usize = 5;
const MAX_LABEL: usize = 24;
const TRAIT_EMOJI: f32 = 18.;
const DISCOVERABLE: &str = "DISCOVERABLE";
const COLORS: [(&str, u32); 9] = [("Soul", 0xff1c90), ("Volcano", 0xe81d1e), ("Marsh", 0xe86e1d), ("Thunder", 0xe8c02f), ("Rising", 0x71368a), ("Zephyr", 0x029ffc), ("Cascade", 0x4fe2ca), ("Earth", 0x406601), ("Boulder", 0x272727)];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Visibility {
    #[default]
    NotSpecified = 0,
    Public = 1,
    Restricted = 2,
    // Open, and taking applications from the profile.
    Recruiting = 3,
}

impl Visibility {
    fn parse(n: u64) -> Self {
        [Visibility::Public, Visibility::Restricted, Visibility::Recruiting].into_iter().find(|v| *v as u64 == n).unwrap_or_default()
    }

    fn private(self) -> bool {
        !matches!(self, Visibility::Public | Visibility::Recruiting)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Trait {
    pub(super) label: String,
    pub(super) emoji: Option<Emoji>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PublicProfile {
    pub(super) color: Option<u32>,
    pub(super) banner: Option<Banner>,
    pub(super) traits: Vec<Trait>,
    // The applications of the games it says it plays.
    pub(super) games: Vec<String>,
    visibility: Visibility,
    // What opening the profile again goes back to.
    opened: Visibility,
    // The trait an emoji is being picked for.
    picking: Option<usize>,
}

impl PublicProfile {
    fn parse(v: &Value) -> Self {
        let visibility = Visibility::parse(v["visibility"].as_u64().unwrap_or(0));
        let mut traits: Vec<(u64, Trait)> = v["traits"].as_array().into_iter().flatten().filter_map(|t| Some((t["position"].as_u64().unwrap_or(0), parse_trait(t)?))).collect();
        traits.sort_by_key(|(at, _)| *at);
        PublicProfile {
            color: v["brand_color_primary"].as_str().and_then(|c| u32::from_str_radix(c.trim_start_matches('#'), 16).ok()),
            banner: v["custom_banner_hash"].as_str().map(|hash| Banner::Saved(hash.to_owned())),
            traits: traits.into_iter().map(|(_, t)| t).collect(),
            games: v["game_application_ids"].as_array().into_iter().flatten().filter_map(|id| id.as_str().map(str::to_owned)).collect(),
            visibility,
            opened: if visibility == Visibility::Recruiting { visibility } else { Visibility::Public },
            picking: None,
        }
    }
}

fn parse_trait(v: &Value) -> Option<Trait> {
    let label = v["label"].as_str().filter(|l| !l.is_empty())?.to_owned();
    let emoji = v["emoji_name"].as_str().map(|name| Emoji { id: v["emoji_id"].as_str().map(str::to_owned), name: name.to_owned(), animated: v["emoji_animated"] == true });
    Some(Trait { label, emoji })
}

fn traits_json(traits: &[Trait]) -> Value {
    let one = |(at, t): (usize, &Trait)| json!({ "label": t.label, "position": at, "emoji_id": t.emoji.as_ref().and_then(|e| e.id.clone()), "emoji_name": t.emoji.as_ref().map(|e| e.name.clone()), "emoji_animated": t.emoji.as_ref().is_some_and(|e| e.animated) });
    traits.iter().enumerate().map(one).collect()
}

// The picture over the profile's top, in place of its colour.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Banner {
    Saved(String),
    New { data: String, shown: Picked },
}

// One thing changed, and nothing else sent.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Change {
    // The colour, and the picture shown over it: picking a colour takes the picture off.
    Top(Option<u32>, Option<Banner>),
    Traits(Vec<Trait>),
    Games(Vec<String>),
    Visibility(Visibility),
}

impl Change {
    fn body(&self) -> Value {
        match self {
            Change::Top(_, Some(Banner::New { data, .. })) => json!({ "custom_banner": data }),
            Change::Top(color, _) => json!({ "brand_color_primary": color.map(|c| format!("#{c:06x}")), "custom_banner": null }),
            Change::Traits(traits) => json!({ "traits": traits_json(traits) }),
            Change::Games(games) => json!({ "game_application_ids": games }),
            Change::Visibility(v) => json!({ "visibility": *v as u8 }),
        }
    }

    // Puts this in, and says what was there.
    fn swap(self, profile: &mut PublicProfile) -> Change {
        match self {
            Change::Top(c, b) => Change::Top(std::mem::replace(&mut profile.color, c), std::mem::replace(&mut profile.banner, b)),
            Change::Traits(t) => Change::Traits(std::mem::replace(&mut profile.traits, t)),
            Change::Games(g) => Change::Games(std::mem::replace(&mut profile.games, g)),
            Change::Visibility(v) => Change::Visibility(std::mem::replace(&mut profile.visibility, v)),
        }
    }

    fn holds(&self, profile: &PublicProfile) -> bool {
        match self {
            Change::Top(c, b) => profile.color == *c && profile.banner == *b,
            Change::Traits(t) => profile.traits == *t,
            Change::Games(g) => profile.games == *g,
            Change::Visibility(v) => profile.visibility == *v,
        }
    }
}

impl Waffle {
    pub(super) fn public_profile(&mut self) -> Option<&mut PublicProfile> {
        match &mut self.server_settings.as_mut()?.lists.profile {
            Load::Ready(profile) => Some(profile),
            Load::Loading | Load::Failed(_) => None,
        }
    }

    pub(super) fn load_public_profile(&mut self, guild_id: &str, cx: &mut Context<Self>) {
        self.settings_call(Call::new(Method::GET, format!("/guilds/{guild_id}/profile"), None), |this, result, cx| {
            let Some(view) = &mut this.server_settings else { return };
            view.lists.profile = result.map_or_else(Load::Failed, |v| Load::Ready(PublicProfile::parse(&v)));
            let guild_id = view.guild_id.clone();
            if matches!(view.lists.profile, Load::Ready(_)) {
                this.load_profile_games(&guild_id, cx);
            }
        }, cx);
    }

    pub(super) fn change_public_profile(&mut self, change: Change, cx: &mut Context<Self>) {
        let Some(guild_id) = self.server_settings.as_ref().map(|v| v.guild_id.clone()) else { return };
        let Some(profile) = self.public_profile().filter(|p| !change.holds(p)) else { return };
        let before = change.clone().swap(profile);
        self.settings_call(Call::new(Method::PATCH, format!("/guilds/{guild_id}/profile"), Some(change.body())), move |this, result, cx| {
            let Err(error) = result else { return };
            // A later change to the same thing stands.
            if let Some(profile) = this.public_profile().filter(|p| change.holds(p)) {
                before.swap(profile);
            }
            this.show_failure(error, cx);
        }, cx);
        cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
    }

    fn edit_traits(&mut self, edit: impl FnOnce(&mut Vec<Trait>), cx: &mut Context<Self>) {
        let Some(mut traits) = self.public_profile().map(|p| p.traits.clone()) else { return };
        edit(&mut traits);
        self.change_public_profile(Change::Traits(traits), cx);
    }

    pub(crate) fn set_trait_emoji(&mut self, emoji: Emoji, cx: &mut Context<Self>) {
        let Some(at) = self.public_profile().and_then(|p| p.picking.take()) else { return };
        self.edit_traits(|traits| {
            if let Some(t) = traits.get_mut(at) {
                t.emoji = Some(emoji);
            }
        }, cx);
    }

    pub(super) fn ss_public_profile(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(view) = self.server_settings.as_ref() else { return Vec::new() };
        let profile = match &view.lists.profile {
            Load::Loading => return vec![super::view::loading_rows()],
            Load::Failed(error) => {
                let retry = ui::Button::retry("ss-public-retry").on_click(cx.listener(|this, _, _, cx| this.retry_server_page(cx)));
                let row = ui::Item::setting("ss-public-error", false, cx).child(ui::settings_text("Couldn't load the public profile", Some(error.clone()), cx)).child(retry);
                return vec![ui::settings_group("Public profile", cx).child(ui::Card::new(cx).child(row)).into_any_element()];
            }
            Load::Ready(profile) => profile,
        };
        let discoverable = self.with_access(&view.guild_id, |me| me.feature(DISCOVERABLE)).unwrap_or(false);
        let ring = palette::surface(palette::Level::Group, cx);
        let swatch = |id: &'static str, color, on: bool, value: Option<u32>, cx: &mut Context<Self>| ui::swatch(SharedString::from(format!("ss-public-{id}")), color, on, ring).tooltip(ui::Tooltip::text(id)).on_click(cx.listener(move |this, _, _, cx| this.change_public_profile(Change::Top(value, None), cx))).into_any_element();
        let bare = profile.banner.is_none();
        let mut swatches = vec![swatch("Default", palette::faint(cx), bare && profile.color.is_none(), None, cx)];
        swatches.extend(COLORS.iter().map(|(name, color)| swatch(name, palette::data_color(*color), bare && profile.color == Some(*color), Some(*color), cx)));
        let color = ui::Item::setting("ss-public-color", false, cx).child(ui::settings_text("Banner color", Some("Fills the top of the server's profile, in place of a banner image."), cx)).child(ui::row().flex_wrap().flex_none().gap_2().children(swatches));
        let detail = if discoverable { "Discoverable servers cannot have their content hidden." } else { "When enabled, only server members can view profile content. Non-members won't be able to see this content unless they have an invite." };
        let image = (discoverable || !bare).then(|| self.banner_row(profile, discoverable, cx));
        let (private, opened) = (profile.visibility.private(), profile.opened);
        let hidden = if discoverable {
            ui::Item::setting("ss-public-private", true, cx).child(ui::settings_text("Private Profile", Some(detail), cx)).child(ui::Switch::new("ss-public-private-switch").checked(private).opacity(admin_dialog::RESTING)).into_any_element()
        } else {
            ui::settings_switch("ss-public-private", "Private Profile", detail, private, true, window, cx).on_click(cx.listener(move |this, _, _, cx| this.change_public_profile(Change::Visibility(if private { opened } else { Visibility::Restricted }), cx))).into_any_element()
        };
        let mut out = vec![ui::settings_group("Public profile", cx).child(ui::Card::new(cx).child(color).children(image).child(hidden)).into_any_element()];
        out.extend(self.games_group(&profile.games, cx));
        out.push(self.trait_group(&profile.traits, cx));
        out
    }

    // Discord takes a picture from discoverable servers only.
    fn banner_row(&self, profile: &PublicProfile, discoverable: bool, cx: &mut Context<Self>) -> AnyElement {
        let color = profile.color;
        let remove = profile.banner.is_some().then(|| ui::Button::new("ss-public-banner-remove").variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::Sm).child("Remove").on_click(cx.listener(move |this, _, _, cx| this.change_public_profile(Change::Top(color, None), cx))));
        let label = if profile.banner.is_some() { "Change image" } else { "Upload image" };
        let upload = discoverable.then(|| ui::Button::new("ss-public-banner-upload").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).child(label).on_click(cx.listener(|this, _, _, cx| this.pick_profile_banner(cx))));
        ui::Item::setting("ss-public-banner", true, cx).child(ui::settings_text("Banner image", Some("Shown at the top of the server's profile. Saved as soon as you pick it."), cx)).children(remove).children(upload).into_any_element()
    }

    fn pick_profile_banner(&mut self, cx: &mut Context<Self>) {
        let session = self.settings_session();
        let (mask, output) = super::view::ImageField::Splash.shape();
        self.pick_cropped(mask, output, move |this, cut, cx| {
            if this.settings_session() != session {
                return;
            }
            let Some(color) = this.public_profile().map(|p| p.color) else { return };
            let banner = Banner::New { shown: cut.picked(), data: cut.data };
            this.change_public_profile(Change::Top(color, Some(banner)), cx);
        }, cx);
    }

    fn trait_group(&self, traits: &[Trait], cx: &mut Context<Self>) -> AnyElement {
        let row = |at: usize, t: &Trait, cx: &mut Context<Self>| {
            let label = t.label.clone();
            let emoji = ui::Button::new(("ss-trait-emoji", at)).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconSm).tooltip_text(format!("Choose an emoji for {label}"));
            let emoji = match &t.emoji {
                Some(e) => emoji.child(crate::menu::emoji_face(e, TRAIT_EMOJI)),
                None => emoji.icon(Glyph::Emoji),
            };
            let emoji = emoji.on_click(cx.listener(move |this, _, window, cx| {
                if let Some(profile) = this.public_profile() {
                    profile.picking = Some(at);
                    this.open_emoji_picker(EmojiTarget::ServerTrait, window, cx);
                }
            }));
            let edit = ui::Button::new(("ss-trait-edit", at)).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconSm).icon(Glyph::Pen).tooltip_text("Edit").on_click(cx.listener(move |this, _, window, cx| this.open_trait(Some((at, label.clone())), window, cx)));
            let remove = ui::Button::new(("ss-trait-remove", at)).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconSm).icon(Glyph::Trash).tooltip_text("Remove").on_click(cx.listener(move |this, _, _, cx| {
                this.edit_traits(|traits| {
                    if at < traits.len() {
                        traits.remove(at);
                    }
                }, cx)
            }));
            ui::Item::setting(SharedString::from(format!("ss-trait-{at}")), at > 0, cx).child(emoji).child(ui::settings_text(t.label.clone(), None::<SharedString>, cx)).child(ui::row().flex_none().gap_1().child(edit).child(remove)).into_any_element()
        };
        let rows: Vec<AnyElement> = traits.iter().enumerate().map(|(at, t)| row(at, t, cx)).collect();
        let add = (traits.len() < MAX_TRAITS).then(|| ui::row().child(ui::Button::new("ss-trait-add").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).child("Add trait").on_click(cx.listener(|this, _, window, cx| this.open_trait(None, window, cx)))));
        ui::settings_group("Traits", cx).child(ui::settings_caption("Add up to 5 traits to show off your server's interests and personality.", cx)).children((!rows.is_empty()).then(|| ui::Card::new(cx).children(rows))).children(add).into_any_element()
    }

    fn open_trait(&mut self, editing: Option<(usize, String)>, window: &mut Window, cx: &mut Context<Self>) {
        let waffle = cx.weak_entity();
        let (at, label) = editing.map_or((None, String::new()), |(at, label)| (Some(at), label));
        let form = cx.new(|cx| {
            let input = cx.new(|cx| InputState::new(window, cx).placeholder("Late-night chats").default_value(label));
            input.update(cx, |s, cx| s.focus(window, cx));
            let typing = cx.subscribe(&input, |this: &mut TraitForm, _, event: &InputEvent, cx| match event {
                InputEvent::PressEnter { .. } => this.save(cx),
                _ => cx.notify(), // lint-allow(global-notify): this is the dialog's own view, not the app
            });
            TraitForm { waffle, at, input, _typing: typing }
        });
        self.open_admin_dialog(form, ui::DIALOG_SM, cx);
    }
}

struct TraitForm {
    waffle: WeakEntity<Waffle>,
    at: Option<usize>,
    input: Entity<InputState>,
    _typing: Subscription,
}

impl TraitForm {
    fn label(&self, cx: &gpui_kit::App) -> Option<String> {
        let label = self.input.read(cx).value().trim().to_owned();
        (1..=MAX_LABEL).contains(&label.chars().count()).then_some(label)
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let (Some(label), at) = (self.label(cx), self.at) else { return };
        self.waffle
            .update(cx, |this, cx| {
                this.close_admin_dialog(cx);
                this.edit_traits(|traits| match at {
                    Some(at) => {
                        if let Some(t) = traits.get_mut(at) {
                            t.label = label;
                        }
                    }
                    None if traits.len() < MAX_TRAITS => traits.push(Trait { label, emoji: None }),
                    None => {}
                }, cx);
            })
            .ok();
    }
}

impl Render for TraitForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("TraitForm");
        let focus = self.input.read(cx).focus_handle(cx);
        let count = self.input.read(cx).value().chars().count();
        let field = ui::Field::new("Trait", cx).child(ui::Input::new("ss-trait-label", Input::new(&self.input).appearance(false), &focus)).child(ui::FieldDescription::new("A word or two about the server.", Some(format!("{count} / {MAX_LABEL}").into()), cx));
        let (title, verb) = if self.at.is_some() { ("Edit trait", "Save") } else { ("Add trait", "Add") };
        ui::col().gap_4().child(admin_dialog::head(title, "", cx)).child(field).child(admin_dialog::actions(&self.waffle, verb, ui::ButtonVariant::Default, self.label(cx).is_some(), None, |v: &mut Self, _, cx| v.save(cx), cx))
    }
}

pub(super) fn sample(pictured: bool) -> PublicProfile {
    let banner = pictured.then(|| Banner::New { data: String::new(), shown: Picked::File("assets/demo/banner.png".into()) });
    let profile = PublicProfile::parse(&json!({ "visibility": 1, "brand_color_primary": "#e8c02f", "game_application_ids": ["g1", "g2"], "traits": [{ "label": "Late-night chats", "position": 0, "emoji_name": "🌙" }, { "label": "Rust", "position": 1, "emoji_name": "🦀" }, { "label": "No spoilers", "position": 2 }] }));
    PublicProfile { banner, ..profile }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn traits_keep_their_order_and_lose_blanks() {
        let p = PublicProfile::parse(&json!({ "traits": [{ "label": "b", "position": 3 }, { "label": "", "position": 1 }, { "label": "a", "position": 0, "emoji_name": "x" }] }));
        assert_eq!(p.traits.iter().map(|t| t.label.as_str()).collect::<Vec<_>>(), ["a", "b"]);
        assert_eq!(traits_json(&p.traits)[1]["position"], 1);
    }

    #[test]
    fn a_recruiting_server_reopens_recruiting() {
        let p = PublicProfile::parse(&json!({ "visibility": 3 }));
        assert!(!p.visibility.private() && p.opened == Visibility::Recruiting);
        let p = PublicProfile::parse(&json!({ "visibility": 2 }));
        assert!(p.visibility.private() && p.opened == Visibility::Public);
    }

    #[test]
    fn a_refused_change_goes_back_unless_changed_since() {
        let mut p = sample(false);
        let change = Change::Top(Some(0x406601), None);
        let before = change.clone().swap(&mut p);
        assert!(change.holds(&p));
        assert_eq!(change.body()["brand_color_primary"], "#406601");
        before.swap(&mut p);
        assert_eq!(p, sample(false));
    }

    #[test]
    fn a_colour_takes_the_picture_off_and_a_picture_keeps_the_colour() {
        let mut p = PublicProfile::parse(&json!({ "custom_banner_hash": "abc", "brand_color_primary": "#406601" }));
        assert_eq!(p.banner, Some(Banner::Saved("abc".into())));
        let picture = Change::Top(p.color, Some(Banner::New { data: "data:x".into(), shown: Picked::File("x.png".into()) }));
        assert_eq!(picture.body(), json!({ "custom_banner": "data:x" }));
        let before = Change::Top(Some(0xff1c90), None).swap(&mut p);
        assert_eq!((p.color, &p.banner), (Some(0xff1c90), &None));
        before.swap(&mut p);
        assert_eq!(p.banner, Some(Banner::Saved("abc".into())), "a refused colour brings the picture back");
    }
}
