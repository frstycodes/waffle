// The AutoMod rule open for editing: the bar that names it, and the question before its edits are dropped.
use gpui_kit::{AnyElement, App, Context, FontWeight, IntoElement, ParentElement, StatefulInteractiveElement, Styled, Window};

use super::{access::Page, lists::Rule};
use crate::{Waffle, palette, ui};

fn asks(name: &str) -> String {
    format!("You have unsaved changes to the \"{name}\" AutoMod rule. Are you sure you want to stop editing without saving?")
}

impl Waffle {
    // The open rule's name while it holds edits.
    pub(super) fn rule_unsaved(&self, cx: &App) -> Option<String> {
        self.server_settings.as_ref()?.lists.rule_edit.as_ref().filter(|e| e.dirty(cx)).map(|e| e.name(cx))
    }

    // Asks before the open rule's edits are dropped, then goes on with `then`. False when there's nothing to ask.
    pub(super) fn ask_unsaved_rule(&mut self, then: impl Fn(&mut Waffle, &mut Window, &mut Context<Waffle>) + 'static, cx: &mut Context<Self>) -> bool {
        let Some(name) = self.rule_unsaved(cx) else { return false };
        self.confirm("Unsaved Changes", asks(&name), "Stop Editing", move |this, window, cx| {
            this.close_rule_edit(cx);
            then(this, window, cx);
        }, cx);
        true
    }

    // The pen on a rule: opens it, or closes it when it's the one open.
    pub(super) fn switch_rule_edit(&mut self, rule: Rule, window: &mut Window, cx: &mut Context<Self>) {
        let was_open = self.server_settings.as_ref().and_then(|v| v.lists.rule_edit.as_ref()).is_some_and(|e| e.id == rule.id);
        let target = rule.clone();
        let asked = self.ask_unsaved_rule(move |this, window, cx| {
            if !was_open {
                this.toggle_rule_edit(&target, window, cx);
            }
        }, cx);
        if !asked {
            self.toggle_rule_edit(&rule, window, cx);
        }
    }

    pub(super) fn rule_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let view = self.server_settings.as_ref().filter(|v| v.page == Page::AutoMod)?;
        let edit = view.lists.rule_edit.as_ref()?;
        let title = ui::line(format!("Currently Editing \"{}\" Rule", edit.name(cx))).flex_1().font_weight(FontWeight::MEDIUM).text_color(palette::strong(cx));
        let cancel = ui::Button::new("ss-rule-cancel").variant(ui::ButtonVariant::Ghost).disabled(edit.saving).child("Cancel").on_click(cx.listener(|this, _, _, cx| {
            if !this.ask_unsaved_rule(|_, _, _| {}, cx) {
                this.close_rule_edit(cx);
            }
        }));
        let save = ui::Button::new("ss-rule-save").loading(edit.saving.then_some("Saving")).child("Save Changes").on_click(cx.listener(|this, _, _, cx| this.save_rule_edit(cx)));
        let bar = ui::Popover::bar("ss-rule-bar", cx).child(title).child(ui::row().items_stretch().flex_none().gap_2().child(cancel).child(save));
        Some(ui::foot_dock(bar, "ss-rule-bar-in").into_any_element())
    }
}
