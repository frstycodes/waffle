// Saving the server settings window: the bar at its foot, what each save sends and what its answer changes,
// and Undo for the changes that went out at once.
use gpui_kit::{AnyElement, Context, FontWeight, IntoElement, ParentElement, StatefulInteractiveElement, Styled, Window, div, px};
use serde_json::Value;

use super::{
    access::Page,
    api::{self, Call, Overview, RoleDraft},
    leaving::CAREFUL,
    view::{Save, Undo},
};
use crate::{
    Waffle,
    channel_settings::Load,
    icons::Glyph,
    palette,
    ui::{self, Icon, Notice},
};

// The line height of the bar's muted detail under its title.
const DETAIL_LINE: f32 = 17.;

// One call of a save, with the draft it was built from.
enum Saved {
    Guild(Overview),
    Role(String, RoleDraft),
    Template,
}

struct Saver {
    session: u64,
    guild_id: String,
    close_after: bool,
}

pub(super) const DESCRIPTION_MAX: usize = 300;
// The most characters a role's name may hold.
const ROLE_NAME_MAX: usize = 100;

fn role_problem(draft: &RoleDraft) -> Option<&'static str> {
    match draft.name.trim().chars().count() {
        0 => Some("Give the role a name first."),
        n if n > ROLE_NAME_MAX => Some("Role names are at most 100 characters."),
        _ => None,
    }
}

// Why Discord would refuse the server as typed.
fn problem(draft: &Overview) -> Option<&'static str> {
    let name = draft.name.trim().chars().count();
    match () {
        _ if !(2..=100).contains(&name) => Some("Server names are 2 to 100 characters."),
        _ if draft.description.as_ref().is_some_and(|d| d.chars().count() > DESCRIPTION_MAX) => Some("The description is over 300 characters."),
        _ => None,
    }
}

impl Waffle {
    // Why the edits can't be saved as they stand.
    fn unsaveable(&self, cx: &Context<Self>) -> Option<&'static str> {
        let server = self.current_overview(cx).and_then(|(_, draft)| problem(&draft));
        let role = || self.role_current(cx).and_then(|(_, _, draft)| role_problem(&draft));
        server.or_else(role).or_else(|| self.template_edited(cx).and_then(|t| t.problem()))
    }

    pub(super) fn reset_server_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = &mut self.server_settings else { return };
        let Load::Ready(info) = &view.info else { return };
        view.draft = info.saved.clone();
        (view.save, view.closing) = (Save::Idle, false);
        view.refusal.clear();
        // Its boxes fill again on the next draw.
        view.lists.template_shown = None;
        let (name, description, saved) = (view.name.clone(), view.description.clone(), info.saved.clone());
        name.update(cx, |s, cx| s.set_value(saved.name.clone(), window, cx));
        description.update(cx, |s, cx| s.set_value(saved.description.clone().unwrap_or_default(), window, cx));
        self.reset_role_draft(window, cx);
        cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
    }

    // The server and the open role go out together; nothing local changes until Discord answers.
    pub(super) fn save_server_settings(&mut self, close_after: bool, cx: &mut Context<Self>) {
        let Some(view) = &self.server_settings else { return };
        let guild_id = view.guild_id.clone();
        if self.unsaveable(cx).is_some() {
            return;
        }
        let mut calls = Vec::new();
        if let Some((saved, draft)) = self.current_overview(cx) {
            calls.extend(api::edit_guild(&guild_id, &saved, &draft).map(|c| (c, Saved::Guild(draft.clone()))));
        }
        if let (Some(call), Some((id, _, draft))) = (self.role_save_call(cx), self.role_current(cx)) {
            calls.push((call, Saved::Role(id, draft)));
        }
        if let Some(edit) = self.template_edited(cx) {
            calls.push((edit.call(&guild_id), Saved::Template));
        }
        if let Some(view) = &mut self.server_settings {
            view.refusal.clear();
            view.save = Save::Saving;
        }
        cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
        let Some(session) = self.settings_session() else { return };
        self.run_saves(calls, Saver { session, guild_id, close_after }, cx);
    }

    // Sends what is left one after another, to the end even if the window closes meanwhile.
    fn run_saves(&mut self, mut calls: Vec<(Call, Saved)>, saver: Saver, cx: &mut Context<Self>) {
        let here = self.settings_session() == Some(saver.session);
        if calls.is_empty() {
            if here {
                if let Some(view) = &mut self.server_settings {
                    view.save = Save::Idle;
                }
                if saver.close_after && !self.server_dirty(cx) {
                    self.server_settings = None;
                }
            }
            return cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
        }
        let (call, kind) = calls.remove(0);
        self.server_call(call, move |this, result, cx| {
            let here = this.settings_session() == Some(saver.session);
            match result {
                Ok(body) => {
                    this.apply_saved(kind, &body, &saver.guild_id, here, cx);
                    this.run_saves(calls, saver, cx);
                }
                Err(error) if here => _ = this.server_settings.as_mut().map(|v| v.save = Save::Failed(error)),
                Err(error) => this.show_toast(error, cx),
            }
        }, cx);
    }

    // The server's own copy follows the answer whatever is open; the window's drafts only when it is still this one.
    fn apply_saved(&mut self, kind: Saved, body: &Value, guild_id: &str, here: bool, cx: &mut Context<Self>) {
        match kind {
            Saved::Guild(sent) => {
                if let Some(view) = self.server_settings.as_mut().filter(|_| here)
                    && let Load::Ready(info) = &mut view.info
                {
                    // What was sent is the new baseline: only edits made since are still edits.
                    view.texts = (sent.name.clone(), sent.description.clone().unwrap_or_default());
                    info.saved = sent;
                }
                self.guild_answered(guild_id, body, cx);
            }
            Saved::Role(id, sent) => self.role_saved(&id, &sent, body, guild_id, here),
            Saved::Template if here => self.template_saved(body),
            Saved::Template => {}
        }
    }

    pub(super) fn server_save_bar(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let view = self.server_settings.as_ref()?;
        let dirty = self.server_dirty(cx);
        if !dirty && view.save == Save::Idle {
            return None;
        }
        let saving = view.save == Save::Saving;
        let (glyph, ink, title, detail): (Glyph, _, &str, Option<String>) = match &view.save {
            Save::Failed(error) => (Glyph::WarningCircle, palette::danger_ink(cx), "Couldn't save", Some(error.clone())),
            Save::Saving => (Glyph::Pen, palette::muted(cx), "Saving…", None),
            Save::Idle if view.closing => (Glyph::Pen, if view.refusal.shown() { palette::danger_ink(cx) } else { palette::accent_ink(cx) }, "Save before you close?", Some("Your changes are lost otherwise.".into())),
            Save::Idle if view.refusal.shown() => (Glyph::WarningCircle, palette::danger_ink(cx), CAREFUL, None),
            Save::Idle => (Glyph::Pen, palette::muted(cx), "Unsaved changes", None),
        };
        let wrong = self.unsaveable(cx);
        let title_ink = if view.refusal.shown() { palette::danger_ink(cx) } else { palette::strong(cx) };
        let detail = wrong.map(str::to_owned).or(detail);
        let closing = view.closing;
        let reset = ui::Button::new("ss-reset").variant(ui::ButtonVariant::Ghost).disabled(saving).child(if closing { "Discard changes" } else { "Reset" }).on_click(cx.listener(move |this, _, window, cx| {
            if closing {
                this.close_server_settings(true, cx);
            } else {
                this.reset_server_draft(window, cx);
            }
        }));
        let save = ui::Button::new("ss-save").disabled(wrong.is_some()).loading(saving.then_some("Saving")).child("Save changes").on_click(cx.listener(move |this, _, _, cx| this.save_server_settings(closing, cx)));
        let bar = ui::Popover::bar("ss-savebar", cx)
            .child(div().text_color(ink).flex_none().child(Icon::new(glyph).size(ui::ICON_XL)))
            .child(ui::col().min_h_0().flex_1().child(div().font_weight(FontWeight::MEDIUM).text_color(title_ink).child(title)).children(detail.map(|d| div().text_size(ui::TEXT_XS).line_height(px(DETAIL_LINE)).text_color(palette::muted(cx)).child(d))))
            .child(ui::row().items_stretch().gap_2().flex_none().child(reset).child(save));
        Some(ui::foot_dock(bar, "ss-savebar-in"))
    }

    // The last reversible change on this page, with its Undo.
    pub(super) fn undo_bar(&self, page: Page, cx: &mut Context<Self>) -> Option<AnyElement> {
        let undo = self.server_settings.as_ref()?.undo.clone().filter(|u| u.page == page)?;
        let button = ui::Button::new("ss-undo").variant(ui::ButtonVariant::Secondary).child("Undo").on_click(cx.listener(move |this, _, _, cx| {
            if let Some(view) = &mut this.server_settings {
                view.undo = None;
            }
            this.settings_call(undo.call.clone(), move |this, result, cx| match result {
                Ok(_) => this.reload_server_page(page, cx),
                Err(error) => this.show_toast(error, cx),
            }, cx);
        }));
        let dismiss = ui::Button::new("ss-undo-dismiss").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconSm).icon(Glyph::X).tooltip_text("Dismiss").on_click(cx.listener(|this, _, _, cx| {
            if let Some(view) = &mut this.server_settings {
                view.undo = None;
            }
            cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
        }));
        Some(ui::Alert::with_actions(Notice::Info, Glyph::CheckCircle, self.server_settings.as_ref()?.undo.as_ref()?.label.clone(), "", ui::row().items_stretch().gap_1().child(button).child(dismiss), cx).into_any_element())
    }

    pub(crate) fn offer_undo(&mut self, label: impl Into<String>, call: Call, cx: &mut Context<Self>) {
        if let Some(view) = &mut self.server_settings {
            view.undo = Some(Undo { label: label.into(), call, page: view.page });
        }
        cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
    }

    pub(crate) fn reload_server_page(&mut self, page: Page, cx: &mut Context<Self>) {
        if let Some(view) = &mut self.server_settings {
            view.loaded.remove(&page);
        }
        if self.server_settings.as_ref().is_some_and(|v| v.page == page) {
            self.open_server_page(page, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_role_needs_a_name_that_fits() {
        let named = |name: String| role_problem(&RoleDraft { name, ..Default::default() });
        assert!(named("  ".into()).is_some() && named("x".repeat(101)).is_some());
        assert_eq!(named("Mods".into()), None);
    }

    #[test]
    fn a_draft_discord_would_refuse_cant_be_sent() {
        let draft = |name: &str, description: Option<String>| Overview { name: name.into(), description, ..Default::default() };
        assert!(problem(&draft("a", None)).is_some());
        assert!(problem(&draft("Night Owls", Some("x".repeat(DESCRIPTION_MAX + 1)))).is_some());
        assert!(problem(&draft("Night Owls", Some("Hi".into()))).is_none());
    }
}
