// What you wear on your main profile: your display name's style (font, effect, colours) and the avatar
// decoration and profile effect you own. Each edits the draft; the preview shows it and Save sends it.
use gpui_kit::{AnyElement, Context, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, div, px};
use serde_json::Value;

use super::{Looks, ProfileEditor, Waffle};
use crate::ui::Icon;
use crate::{
    discord::{CDN, NameEffect, NameStyle},
    icons::Glyph,
    layout::decorated_avatar,
    name_fonts,
    palette::{self, Level},
    ui,
};

// Discord's decoration art is square at this size; a tile draws it over the avatar.
const TILE: f32 = 104.;
const TILE_AVATAR: f32 = 48.;
// The colours a name can take.
const NAME_COLOURS: [u32; 10] = [0xEFA831, 0xC0561D, 0xE74C3C, 0xE91E63, 0x9B59B6, 0x3498DB, 0x1ABC9C, 0x2ECC71, 0xF1C40F, 0x95A5A6];
const EFFECTS: [NameEffect; 5] = [NameEffect::Solid, NameEffect::Gradient, NameEffect::Neon, NameEffect::Toon, NameEffect::Pop];
// Discord's collectible item types.
const DECORATION: u64 = 0;
const EFFECT: u64 = 1;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Kind {
    Decoration,
    Effect,
}

// One thing you own that goes on your profile.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Owned {
    pub sku: String,
    pub kind: Kind,
    pub name: String,
    // A decoration's art, as the avatar frame draws it.
    pub art: Option<String>,
}

// The decorations and effects in `GET /users/@me/collectibles-purchases`, each product's `items[]` by type.
// Not verified: the item fields `label` (decoration) and `title` (effect), and that a purchase lists its
// items under `items`; a purchase without them gives nothing.
pub(super) fn owned_from(body: &Value) -> Vec<Owned> {
    let now = chrono::Utc::now();
    body.as_array()
        .into_iter()
        .flatten()
        .filter(|p| p["expires_at"].as_str().and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok()).is_none_or(|t| t > now))
        .flat_map(|p| p["items"].as_array().into_iter().flatten().filter_map(|item| owned_item(item, p)))
        .collect()
}

fn owned_item(item: &Value, purchase: &Value) -> Option<Owned> {
    let kind = match item["type"].as_u64()? {
        DECORATION => Kind::Decoration,
        EFFECT => Kind::Effect,
        _ => return None,
    };
    let sku = item["sku_id"].as_str().or(purchase["sku_id"].as_str())?.to_owned();
    let name = item["label"].as_str().or(item["title"].as_str()).or(purchase["name"].as_str()).unwrap_or("Collectible").to_owned();
    let art = item["asset"].as_str().map(|asset| format!("{CDN}/avatar-decoration-presets/{asset}.png?size=96&passthrough=false"));
    Some(Owned { sku, kind, name, art })
}

// A style whose font, effect or colours are set, completed to what the effect needs: two colours for a gradient, one otherwise.
fn shaped(mut style: NameStyle) -> NameStyle {
    let want = if style.effect == NameEffect::Gradient { 2 } else { 1 };
    style.colors.truncate(want);
    while style.colors.len() < want {
        let next = NAME_COLOURS.iter().find(|c| !style.colors.contains(c)).copied().unwrap_or(NAME_COLOURS[0]);
        style.colors.push(next);
    }
    style
}

fn starting_style() -> NameStyle {
    shaped(NameStyle { font: name_fonts::DEFAULT_FONT, effect: NameEffect::Solid, colors: Vec::new() })
}

impl Waffle {
    pub(super) fn load_collectibles(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        cx.spawn(async move |this, cx| {
            let owned = client.collectibles_purchases().await.map(|body| owned_from(&body));
            let _ = this.update(cx, |this, cx| {
                if let Some(editor) = this.profile_editor() {
                    editor.owned = Some(owned);
                }
                // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
                cx.notify();
            });
        })
        // lint-allow(detached-task): a one-shot task that ends when its request answers, and it updates through a WeakEntity so a closed view drops the result
        .detach();
    }

    fn edit_name_style(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut NameStyle)) {
        self.edit_profile(cx, |e| {
            let mut style = e.looks.name_style.take().unwrap_or_else(starting_style);
            change(&mut style);
            e.looks.name_style = Some(shaped(style));
        });
    }

    // The decoration art the preview draws: what you chose, from what you own or what you wear now.
    pub(super) fn preview_decoration(&self, editor: &ProfileEditor, looks: &Looks) -> Option<String> {
        let sku = looks.decoration.as_ref()?;
        let owned = editor.owned.as_ref().and_then(|o| o.as_ref().ok()).and_then(|o| o.iter().find(|o| &o.sku == sku)).and_then(|o| o.art.clone());
        owned.or_else(|| self.me.as_ref().and_then(|m| m.decoration.clone()).filter(|_| editor.saved.as_ref().is_some_and(|s| s.looks.decoration.as_ref() == Some(sku))))
    }

    // Display Name Style: a font, an effect and its colours, drawn live in the preview beside it.
    pub(super) fn name_style_group(&self, editor: &ProfileEditor, cx: &mut Context<Self>) -> AnyElement {
        let style = editor.looks.name_style.clone();
        let current = style.clone().unwrap_or_else(starting_style);
        let fonts = name_fonts::choices().into_iter().map(|(id, label)| {
            let face = NameStyle { font: id, ..current.clone() };
            let chip = ui::Toggle::new(SharedString::from(format!("pf-font-{id}"))).pressed(style.as_ref().is_some_and(|s| s.font == id) || (style.is_none() && id == name_fonts::DEFAULT_FONT)).on_click(cx.listener(move |this, _, _, cx| this.edit_name_style(cx, |s| s.font = id)));
            name_fonts::styled(div(), Some(&face)).child(chip.child(label))
        });
        let effects = ui::ToggleGroup::new("pf-effect").items(&EFFECTS.map(|e| ui::Tab::new(effect_label(e)))).value(EFFECTS.iter().position(|e| *e == current.effect).unwrap_or(0)).on_value_change({
            let this = cx.entity();
            move |i, _, cx| this.update(cx, |this, cx| this.edit_name_style(cx, |s| s.effect = EFFECTS[i]))
        });
        let ring = palette::surface(Level::Group, cx);
        let swatches = |slot: usize, cx: &mut Context<Self>| {
            NAME_COLOURS.into_iter().map(|colour| {
                let on = current.colors.get(slot) == Some(&colour);
                ui::swatch(SharedString::from(format!("pf-name-{slot}-{colour:06x}")), palette::data_color(colour), on, ring).on_click(cx.listener(move |this, _, _, cx| this.edit_name_style(cx, |s| s.colors[slot] = colour)))
            }).collect::<Vec<_>>()
        };
        let mut card = ui::Card::new(cx)
            .child(ui::Item::setting("pf-name-font", true, cx).child(ui::Field::new("Font", cx).flex_1().child(ui::row().flex_wrap().gap_2().children(fonts))))
            .child(ui::Item::setting("pf-name-effect", true, cx).child(ui::Field::new("Effect", cx).flex_1().child(effects)))
            .child(ui::Item::setting("pf-name-colour", style.is_some() && current.colors.len() < 2, cx).child(ui::Field::new(if current.effect == NameEffect::Gradient { "Start colour" } else { "Colour" }, cx).flex_1().child(ui::row().flex_wrap().gap_2().children(swatches(0, cx)))));
        if current.colors.len() > 1 {
            card = card.child(ui::Item::setting("pf-name-colour-2", style.is_some(), cx).child(ui::Field::new("End colour", cx).flex_1().child(ui::row().flex_wrap().gap_2().children(swatches(1, cx)))));
        }
        if style.is_some() {
            let clear = ui::Button::new("pf-name-clear").variant(ui::ButtonVariant::Link).size(ui::ButtonSize::Sm).child("Remove display name style").on_click(cx.listener(|this, _, _, cx| this.edit_profile(cx, |e| e.looks.name_style = None)));
            card = card.child(ui::Item::setting("pf-name-remove", false, cx).child(clear));
        }
        ui::settings_group("Display name style", cx).child(card).into_any_element()
    }

    // Avatar decoration and profile effect: what you own, None first, the one you wear marked.
    pub(super) fn collectible_groups(&self, editor: &ProfileEditor, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let owned: &[Owned] = editor.owned.as_ref().and_then(|o| o.as_ref().ok()).map_or(&[], |o| o.as_slice());
        let note = match &editor.owned {
            None => Some("Loading what you own…"),
            Some(Err(_)) => Some("Couldn't load your collectibles from Discord, so only None and what you wear now are listed."),
            Some(Ok(_)) => None,
        };
        let me_avatar = self.me.as_ref().map(|m| m.avatar.clone()).unwrap_or_default();
        let surface = palette::surface(Level::Raised, cx);
        let mut decorations: Vec<(Option<String>, String, Option<String>)> = vec![(None, "None".into(), None)];
        decorations.extend(owned.iter().filter(|o| o.kind == Kind::Decoration).map(|o| (Some(o.sku.clone()), o.name.clone(), o.art.clone())));
        if let Some(worn) = editor.saved.as_ref().and_then(|s| s.looks.decoration.clone()).filter(|w| !decorations.iter().any(|d| d.0.as_ref() == Some(w))) {
            decorations.push((Some(worn), "Current decoration".into(), self.me.as_ref().and_then(|m| m.decoration.clone())));
        }
        let decoration_tiles = decorations.into_iter().enumerate().map(|(i, (sku, name, art))| {
            let face: AnyElement = match &art {
                Some(art) => decorated_avatar(&me_avatar, Some(art), TILE_AVATAR, None, surface).into_any_element(),
                None => glyph_face(Glyph::Prohibit, cx),
            };
            let on = editor.looks.decoration == sku;
            tile(format!("pf-deco-{i}"), face, name, on, cx).on_click(cx.listener(move |this, _, _, cx| this.edit_profile(cx, |e| e.looks.decoration = sku.clone()))).into_any_element()
        });
        let mut effects: Vec<(Option<String>, String)> = vec![(None, "None".into())];
        effects.extend(owned.iter().filter(|o| o.kind == Kind::Effect).map(|o| (Some(o.sku.clone()), o.name.clone())));
        if let Some(worn) = editor.saved.as_ref().and_then(|s| s.looks.effect.clone()).filter(|w| !effects.iter().any(|d| d.0.as_ref() == Some(w))) {
            effects.push((Some(worn), "Current effect".into()));
        }
        let effect_tiles = effects.into_iter().enumerate().map(|(i, (sku, name))| {
            let face = glyph_face(if sku.is_some() { Glyph::Star } else { Glyph::Prohibit }, cx);
            let on = editor.looks.effect == sku;
            tile(format!("pf-effect-{i}"), face, name, on, cx).on_click(cx.listener(move |this, _, _, cx| this.edit_profile(cx, |e| e.looks.effect = sku.clone()))).into_any_element()
        });
        let group = |title: &'static str, tiles: Vec<AnyElement>, cx: &mut Context<Self>| {
            // lint-allow(unvirtualized-list): the decorations or effects you own, a few dozen at most.
            let grid = ui::row().flex_wrap().gap_2().children(tiles);
            let mut group = ui::settings_group(title, cx).child(ui::Card::new(cx).child(ui::Item::setting(SharedString::from(format!("pf-{title}")), false, cx).child(grid)));
            if let Some(note) = note {
                group = group.child(ui::settings_caption(note, cx));
            }
            group.into_any_element()
        };
        let (decoration_tiles, effect_tiles): (Vec<_>, Vec<_>) = (decoration_tiles.collect(), effect_tiles.collect());
        vec![group("Avatar decoration", decoration_tiles, cx), group("Profile effect", effect_tiles, cx)]
    }
}

fn effect_label(effect: NameEffect) -> &'static str {
    match effect {
        NameEffect::Gradient => "Gradient",
        NameEffect::Neon => "Neon",
        NameEffect::Toon => "Toon",
        NameEffect::Pop => "Pop",
        _ => "Solid",
    }
}

fn glyph_face(glyph: Glyph, cx: &gpui_kit::App) -> AnyElement {
    ui::row().size(px(TILE_AVATAR)).flex_none().justify_center().text_color(palette::muted(cx)).child(Icon::new(glyph).size(ui::ICON_XL)).into_any_element()
}

fn tile(id: String, face: AnyElement, name: String, on: bool, cx: &gpui_kit::App) -> ui::Control {
    ui::Card::interactive(SharedString::from(id), cx).toggled(on, cx).w(px(TILE)).flex_col().items_center().gap_2().child(face).child(ui::line(name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn owned_collectibles_come_from_each_products_items() {
        let body = json!([
            { "sku_id": "b1", "name": "Bundle", "items": [{ "type": 0, "sku_id": "d1", "label": "Halo", "asset": "a_halo" }, { "type": 1, "sku_id": "e1", "title": "Sparks" }, { "type": 2, "sku_id": "n1" }] },
            { "sku_id": "d2", "name": "Crown", "expires_at": "2000-01-01T00:00:00+00:00", "items": [{ "type": 0, "asset": "a_crown" }] },
            { "sku_id": "d3", "name": "Frost", "items": [{ "type": 0, "asset": "a_frost" }] },
        ]);
        let owned = owned_from(&body);
        assert_eq!(owned.iter().map(|o| (o.sku.as_str(), o.kind, o.name.as_str())).collect::<Vec<_>>(), [("d1", Kind::Decoration, "Halo"), ("e1", Kind::Effect, "Sparks"), ("d3", Kind::Decoration, "Frost")]);
        assert_eq!(owned[0].art.as_deref(), Some(&*format!("{CDN}/avatar-decoration-presets/a_halo.png?size=96&passthrough=false")));
        assert!(owned_from(&json!({})).is_empty());
    }

    #[test]
    fn a_style_has_the_colours_its_effect_takes() {
        let solid = starting_style();
        assert_eq!(solid.colors.len(), 1);
        let gradient = shaped(NameStyle { effect: NameEffect::Gradient, ..solid.clone() });
        assert_eq!(gradient.colors.len(), 2);
        assert_ne!(gradient.colors[0], gradient.colors[1]);
        assert_eq!(shaped(NameStyle { effect: NameEffect::Neon, ..gradient }).colors.len(), 1);
    }
}
