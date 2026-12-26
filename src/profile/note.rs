// Your private note on someone: the field in the full profile, and what saves it.
use std::{cell::RefCell, rc::Rc};

use gpui_kit::{
    Context, Div, Focusable, Window,
    component::input::{InputEvent, Textarea, TextareaState},
    div, prelude::*,
};
use serde_json::json;

use super::{CARD_GROUP, FullTab, Ink, ProfileCard, full::full_section, profile_key};
use crate::{
    Waffle,
    discord::{Method, Profile, User},
    icons::Glyph,
    ui::{self},
};

// Discord's limit.
const NOTE_MAX: usize = 256;

impl Waffle {
    // The note we already hold for someone, from any profile of theirs; None while it isn't known.
    pub(crate) fn known_note(&self, user_id: &str, guild_id: Option<&str>) -> Option<Option<String>> {
        let cached = |guild: Option<&str>| self.profiles.peek(&profile_key(user_id, guild)).filter(|p| !p.note_failed).map(|p| p.note);
        guild_id.and_then(|g| cached(Some(g))).or_else(|| cached(None))
    }

    // The full profile with the note being written, once it's known what it already says.
    pub(crate) fn open_note(&mut self, user: &User, cx: &mut Context<Self>) {
        self.open_full_profile(user.clone(), FullTab::Activity, cx);
        if let Some(card) = self.profile_card.as_mut() {
            card.edit_note = true;
            card.gated = false;
        }
        self.redraw_overlays(cx);
    }

    pub(super) fn start_wanted_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(card) = self.profile_card.as_mut().filter(|c| c.edit_note) else { return };
        let Some(profile) = card.profile.as_ref() else { return };
        card.edit_note = false;
        if profile.note_failed || card.note.is_some() {
            return;
        }
        let current = profile.note.clone().unwrap_or_default();
        cx.defer_in(window, move |this, window, cx| {
            this.edit_profile_note(current, window, cx);
            if let Some(card) = &this.profile_card {
                card.card_scroll.scroll_to_bottom();
            }
        });
    }

    // Beside the name while the card is hovered: Add Note, or Edit Note when there is one, on the full profile.
    pub(super) fn note_button(&self, profile: &Profile, ink: Ink, cx: &mut Context<Self>) -> ui::Button {
        let label = if profile.note.is_some() { "Edit Note (only visible to you)" } else { "Add Note (only visible to you)" };
        ui::Button::new("profile-note").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconXs).scope(ui::ButtonScope::Themed { rest: gpui_kit::transparent_black(), hover: ink.tile, ink: ink.muted, ink_hover: ink.strong }).icon(Glyph::Note).tooltip_text(label)
            .opacity(0.)
            .group_hover(CARD_GROUP, |s| s.opacity(1.))
            .on_click(cx.listener(|this, _, _, cx| this.edit_note_in_full(cx)))
    }

    fn edit_note_in_full(&mut self, cx: &mut Context<Self>) {
        let Some(card) = self.profile_card.as_mut() else { return };
        card.edit_note = true;
        let user = card.user.clone();
        self.view_full_profile(&user, FullTab::Activity, cx);
    }

    // "Note (only visible to you)": the note as text until clicked, then a field that saves when it loses focus.
    pub(super) fn note_section(&self, card: &ProfileCard, profile: &Profile, ink: Ink, cx: &mut Context<Self>) -> Div {
        let quiet = |text: &'static str| div().text_size(ui::TEXT_MD).text_color(ink.muted).child(text).into_any_element();
        let field = match &card.note {
            Some(input) => {
                let focus = input.read(cx).focus_handle(cx);
                ui::Textarea::new("full-profile-note", Textarea::new(input).appearance(false).px_0().text_size(ui::TEXT_SM), &focus).into_any_element()
            }
            None if card.profile.is_none() => quiet("Loading Note"),
            None if profile.note_failed => quiet("Your note couldn't be loaded. Open this profile again to try once more."),
            None => {
                let text = profile.note.clone();
                let shown = text.clone().unwrap_or_else(|| "Click to add a note".into());
                let ink_for = if text.is_some() { ink.text } else { ink.muted };
                // lint-allow(custom-button): ui::Textarea::new is the editor itself; this is the note at rest, plain text a click from becoming one, as Discord's.
                ui::pressable(ui::row().id("full-profile-note-rest"), 1.)
                    .items_start()
                    .cursor_text()
                    .text_size(ui::TEXT_MD)
                    .text_color(ink_for)
                    .when(text.is_none(), |n| n.italic())
                    .child(div().min_w_0().child(shown))
                    .on_click(cx.listener(move |this, _, window, cx| this.edit_profile_note(text.clone().unwrap_or_default(), window, cx)))
                    .into_any_element()
            }
        };
        full_section("Note (only visible to you)", field, ink)
    }

    // Swaps the note's text for a field holding it. Leaving the field saves it, and so does anything that takes the
    // field away (Esc, another profile): the note belongs to who it was opened for, not to the card then open.
    fn edit_profile_note(&mut self, current: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(user_id) = self.profile_card.as_ref().map(|c| c.user.id.clone()) else { return };
        let input = cx.new(|cx| TextareaState::new(window, cx).placeholder("Click to add a note").auto_grow(1, 8).default_value(current.clone()));
        let saved = Rc::new(RefCell::new(clip(&current)));
        let (id, last) = (user_id.clone(), saved.clone());
        cx.subscribe_in(&input, window, move |this, input, event: &InputEvent, _, cx| {
            if !matches!(event, InputEvent::Blur) {
                return;
            }
            let text = clip(&input.read(cx).value());
            if let Some(card) = this.profile_card.as_mut().filter(|c| c.note.as_ref() == Some(input)) {
                card.note = None;
            }
            if last.replace(text.clone()) != text {
                this.save_note(&id, text, cx);
            }
            this.redraw_overlays(cx);
        })
        // lint-allow(detached-task): the subscription lives as long as the field, dropped with the card.
        .detach();
        cx.observe_release(&input, move |this, input, cx| {
            let text = clip(&input.value());
            if *saved.borrow() != text {
                this.save_note(&user_id, text, cx);
            }
        })
        // lint-allow(detached-task): it runs once, as the field goes.
        .detach();
        input.update(cx, |state, cx| state.focus(window, cx));
        if let Some(card) = self.profile_card.as_mut() {
            card.note = Some(input);
        }
        self.redraw_overlays(cx);
    }

    // PUT /users/@me/notes/{id}; every profile we hold of theirs shows it at once, and the old one again if refused.
    fn save_note(&mut self, user_id: &str, note: String, cx: &mut Context<Self>) {
        let before = self.known_note(user_id, None).or_else(|| self.known_note(user_id, self.guild_id.as_deref())).flatten();
        let saved = (!note.is_empty()).then(|| note.clone());
        let (a, b) = (user_id.to_owned(), user_id.to_owned());
        self.rest_optimistic(Method::PUT, format!("/users/@me/notes/{user_id}"), Some(json!({ "note": note })), move |this, _| this.note_changed(&a, saved), move |this, _| this.note_changed(&b, before), cx);
    }

    // The note as it now stands, saved here or on another device.
    pub(crate) fn note_changed(&mut self, user_id: &str, note: Option<String>) {
        if let Some(profile) = self.profile_card.as_mut().filter(|c| c.user.id == user_id).and_then(|c| c.profile.as_mut()) {
            (profile.note, profile.note_failed) = (note.clone(), false);
        }
        let prefix = format!("{user_id}-");
        self.profiles.edit(|key| key.starts_with(&prefix), |p| (p.note, p.note_failed) = (note.clone(), false));
    }
}

fn clip(text: &str) -> String {
    text.trim().chars().take(NOTE_MAX).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_are_trimmed_and_capped() {
        assert_eq!(clip("  owes me a waffle \n"), "owes me a waffle");
        assert_eq!(clip(&"é".repeat(300)).chars().count(), 256);
    }
}
