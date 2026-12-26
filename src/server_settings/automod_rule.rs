// AutoMod's rule editor, opened under a rule's row: what it looks for (automod_words.rs), which actions it takes (block with an optional custom
// message, send an alert to a channel, time the member out) and which roles and channels it skips.
use gpui_kit::{
    AnyElement, App, AppContext, Context, Entity, Focusable, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window,
    component::{
        ActiveTheme,
        input::{Input, InputEvent, InputState},
    },
};

use super::{
    access::Page,
    api::{self, AutomodAction, AutomodRule, automod},
    automod_words::Fields,
    lists::Rule,
};
use crate::{Waffle, discord::{ChannelKind, perm}, icons::Glyph, palette, ui};

// A rule being made has no id from Discord yet: this, then its kind.
pub const FRESH: &str = "new-";

// The timeouts Discord's duration editor offers, in seconds.
const TIMEOUTS: [(u32, &str); 6] = [(60, "60 seconds"), (300, "5 minutes"), (600, "10 minutes"), (3600, "1 hour"), (86_400, "1 day"), (604_800, "1 week")];

// The rule being edited. An action is on when its field is set; the alert's channel is empty until picked.
pub struct RuleEdit {
    pub id: String,
    pub trigger_type: u8,
    // Not on Discord yet: saving creates it.
    fresh: bool,
    pub(super) saving: bool,
    // Everything as it was when the editor opened.
    opened: Vec<String>,
    pub fields: Fields,
    quarantine: bool,
    pub block: bool,
    pub message: Entity<InputState>,
    pub alert: Option<String>,
    pub timeout: Option<u32>,
    pub roles: Vec<String>, // lint-allow(unbounded-growth): Discord allows at most 20 exempt roles, and the picker drops what's chosen
    pub channels: Vec<String>, // lint-allow(unbounded-growth): Discord allows at most 50 exempt channels, and the picker drops what's chosen
}

impl RuleEdit {
    // All of it as text, for telling whether anything changed.
    fn print(&self, cx: &App) -> Vec<String> {
        let mut out = self.fields.print(cx);
        out.extend([self.message.read(cx).value().to_string(), format!("{:?}", (self.quarantine, self.block, &self.alert, self.timeout)), self.roles.join(","), self.channels.join(",")]);
        out
    }

    pub(super) fn dirty(&self, cx: &App) -> bool {
        self.print(cx) != self.opened
    }

    pub(super) fn name(&self, cx: &App) -> String {
        self.fields.name(cx)
    }
}

// Discord offers a timeout on keyword and mention-spam rules only.
fn can_timeout(trigger_type: u8) -> bool {
    matches!(trigger_type, automod::KEYWORD | automod::MENTION_SPAM)
}

// The actions as Discord stores them, or what stops the save.
fn build_actions(edit: &RuleEdit, message: &str) -> Result<Vec<AutomodAction>, &'static str> {
    if edit.trigger_type == automod::MEMBER_PROFILE {
        let mut actions = if edit.quarantine { vec![AutomodAction::Quarantine] } else { Vec::new() };
        match edit.alert.as_deref() {
            Some("") => return Err("Pick a channel for the alert."),
            Some(channel_id) => actions.push(AutomodAction::Alert { channel_id: channel_id.to_owned() }),
            None => {}
        }
        return if actions.is_empty() { Err("Please add at least one action to this rule.") } else { Ok(actions) };
    }
    actions_for(edit.block, message, edit.alert.as_deref(), edit.timeout, edit.trigger_type)
}

fn actions_for(block: bool, message: &str, alert: Option<&str>, timeout: Option<u32>, trigger_type: u8) -> Result<Vec<AutomodAction>, &'static str> {
    let mut actions = Vec::new();
    if block {
        let message = message.trim();
        if message.chars().count() > automod::MESSAGE_LIMIT {
            return Err("Custom messages are at most 150 characters.");
        }
        actions.push(AutomodAction::Block { custom_message: (!message.is_empty()).then(|| message.to_owned()) });
    }
    if let Some(channel_id) = alert {
        if channel_id.is_empty() {
            return Err("Pick a channel for the alert.");
        }
        actions.push(AutomodAction::Alert { channel_id: channel_id.to_owned() });
    }
    if let Some(seconds) = timeout.filter(|_| can_timeout(trigger_type)) {
        actions.push(AutomodAction::Timeout { seconds });
    }
    if actions.is_empty() {
        return Err("Please add at least one action to this rule.");
    }
    Ok(actions)
}

// What a rule does, for its row.
pub fn summary(actions: &[AutomodAction]) -> String {
    let names: Vec<&str> = actions
        .iter()
        .map(|a| match a {
            AutomodAction::Block { .. } => "Block message",
            AutomodAction::Alert { .. } => "Send alert",
            AutomodAction::Timeout { .. } => "Timeout member",
            AutomodAction::Quarantine => "Block member interactions",
        })
        .collect();
    names.join(" · ")
}

impl Waffle {
    pub(super) fn ss_rule_edit_button(&self, rule: &Rule, cx: &mut Context<Self>) -> AnyElement {
        let target = rule.clone();
        ui::Button::new(SharedString::from(format!("ss-rule-edit-{}", rule.id)))
            .variant(ui::ButtonVariant::Secondary)
            .size(ui::ButtonSize::IconSm)
            .icon(Glyph::Pen)
            .tooltip_text(format!("Edit {}", rule.name))
            .on_click(cx.listener(move |this, _, window, cx| this.switch_rule_edit(target.clone(), window, cx)))
            .into_any_element()
    }

    pub(super) fn ss_rule_editor(&self, rule_id: &str, cx: &mut Context<Self>) -> Option<AnyElement> {
        let view = self.server_settings.as_ref()?;
        let edit = view.lists.rule_edit.as_ref().filter(|e| e.id == rule_id)?;
        let guild = self.guilds.iter().find(|g| g.id == view.guild_id)?; // lint-allow(render-scan): one lookup of the open server per redraw, only while a rule's editor is open
        let channels = self.text_channels(&guild.id, ChannelKind::Text);
        let may_timeout = self.with_access(&guild.id, |me| me.has(perm::MODERATE_MEMBERS)).unwrap_or(false);

        let profile = edit.trigger_type == automod::MEMBER_PROFILE;
        let mut actions = vec![if profile {
            self.action_row("ss-rule-quarantine", "Block member interactions", "Prevents a member from using text, voice, or other interactions.", edit.quarantine, false, false, |e| e.quarantine = !e.quarantine, cx)
        } else {
            self.action_row("ss-rule-block", "Block message", "Stops the message before it posts.", edit.block, false, false, |e| e.block = !e.block, cx)
        }];
        if edit.block && !profile {
            let focus = edit.message.read(cx).focus_handle(cx);
            let field = ui::Field::new("Custom message", cx)
                .child(ui::Input::new("ss-rule-message", Input::new(&edit.message).appearance(false), &focus))
                .child(ui::FieldDescription::new("Shown to the member when AutoMod blocks their message.", None, cx));
            actions.push(ui::col().px_4().pb_3().child(field).into_any_element());
        }
        actions.push(self.action_row("ss-rule-alert", "Send alert", "Posts the flagged message to a channel.", edit.alert.is_some(), true, false, |e| e.alert = if e.alert.is_some() { None } else { Some(String::new()) }, cx));
        if let Some(channel) = &edit.alert {
            let picker = self.ss_picker("rule-alert", &channels, channel, "Pick a channel", |this, id, cx| this.edit_rule(cx, |e| e.alert = Some(id)), cx);
            actions.push(ui::col().px_4().pb_3().child(picker).into_any_element());
        }
        if can_timeout(edit.trigger_type) {
            actions.push(self.action_row("ss-rule-timeout", "Timeout member", "Temporarily stops them sending messages or joining voice.", edit.timeout.is_some(), true, !may_timeout, |e| e.timeout = if e.timeout.is_some() { None } else { Some(TIMEOUTS[0].0) }, cx));
            if let Some(seconds) = edit.timeout {
                let options: Vec<(String, String)> = TIMEOUTS.iter().map(|(s, label)| (s.to_string(), (*label).to_owned())).collect();
                let picker = self.ss_picker("rule-timeout", &options, &seconds.to_string(), "Pick a duration", |this, id, cx| this.edit_rule(cx, |e| e.timeout = id.parse().ok()), cx);
                actions.push(ui::col().px_4().pb_3().child(picker).into_any_element());
            }
        }

        let dark = cx.theme().is_dark();
        let mut chips: Vec<AnyElement> = edit.roles.iter().filter_map(|id| guild.roles.iter().find(|r| r.id == *id)).map(|r| {
            let color = if r.color == 0 { palette::faint(cx) } else { palette::role_ink(r.color, dark) };
            let id = r.id.clone();
            self.exemption_chip(format!("ss-rule-role-{id}"), ui::role_chip(r.name.clone(), color, cx), move |e| e.roles.retain(|r| *r != id), cx)
        }).collect();
        let named = edit.channels.iter().filter_map(|id| channels.iter().find(|(c, _)| c == id));
        for (id, name) in named {
            let id = id.clone();
            let chip = ui::pill(cx).child(name.clone());
            chips.push(self.exemption_chip(format!("ss-rule-channel-{id}"), chip, move |e| e.channels.retain(|c| *c != id), cx));
        }
        let role_options: Vec<(String, String)> = guild.roles.iter().filter(|r| r.id != guild.id && !edit.roles.contains(&r.id)).map(|r| (r.id.clone(), r.name.clone())).collect();
        let channel_options: Vec<(String, String)> = channels.iter().filter(|(id, _)| !edit.channels.contains(id)).cloned().collect();
        let add_role = (!role_options.is_empty()).then(|| self.ss_picker("rule-role", &role_options, "", "Add a role", |this, id, cx| this.edit_rule(cx, |e| e.roles.push(id)), cx));
        let add_channel = (!channel_options.is_empty() && !profile).then(|| self.ss_picker("rule-channel", &channel_options, "", "Add a channel", |this, id, cx| this.edit_rule(cx, |e| e.channels.push(id)), cx));
        let exemptions = ui::col()
            .gap_2()
            .child(ui::Field::new(if profile { "Allow certain roles (optional)" } else { "Allow certain roles or channels (optional)" }, cx))
            .children((!chips.is_empty()).then(|| ui::row().flex_wrap().gap_2().children(chips)))
            .child(ui::row().gap_2().items_start().children(add_role.map(|p| ui::col().flex_1().child(p))).children(add_channel.map(|p| ui::col().flex_1().child(p))))
            .child(ui::settings_caption("Members with Admin and Manage Server permissions are always excluded from filter rules.", cx));

        let content = self.ss_rule_fields(&edit.fields, cx);
        Some(ui::col().p_4().gap_4().children(content).child(ui::settings_group("Actions", cx).child(ui::Card::new(cx).children(actions))).child(exemptions).into_any_element())
    }

    // A switch row; `flip` changes the draft when it's clicked.
    #[allow(clippy::too_many_arguments)]
    fn action_row(&self, id: &'static str, title: &'static str, detail: &'static str, on: bool, line: bool, disabled: bool, flip: impl Fn(&mut RuleEdit) + 'static, cx: &mut Context<Self>) -> AnyElement {
        let row = ui::Item::setting(id, line, cx).child(ui::settings_text(title, Some(detail), cx)).child(ui::Switch::new(SharedString::from(format!("{id}-switch"))).checked(on));
        if disabled {
            return row.opacity(0.5).into_any_element();
        }
        ui::settings_choice(row, cx).on_click(cx.listener(move |this, _, _, cx| this.edit_rule(cx, &flip))).into_any_element()
    }

    fn exemption_chip(&self, id: String, chip: gpui_kit::Div, remove: impl Fn(&mut RuleEdit) + 'static, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.entity();
        let x = ui::chip_remove(SharedString::from(id), palette::muted(cx), palette::strong(cx), ui::REMOVE_GLYPH_SM, move |_, _, cx: &mut App| this.update(cx, |this, cx| this.edit_rule(cx, &remove)));
        chip.child(x).into_any_element()
    }

    pub(super) fn edit_rule(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut RuleEdit)) {
        if let Some(edit) = self.lists().and_then(|l| l.rule_edit.as_mut()) {
            change(edit);
        }
        cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
    }

    pub(super) fn toggle_rule_edit(&mut self, rule: &Rule, window: &mut Window, cx: &mut Context<Self>) {
        let was_open = self.server_settings.as_ref().and_then(|v| v.lists.rule_edit.as_ref()).is_some_and(|e| e.id == rule.id);
        if was_open {
            return self.close_rule_edit(cx);
        }
        let blocked = rule.actions.iter().find_map(|a| if let AutomodAction::Block { custom_message } = a { Some(custom_message.clone().unwrap_or_default()) } else { None });
        let message = cx.new(|cx| InputState::new(window, cx).placeholder("Enter your custom message"));
        message.update(cx, |s, cx| s.set_value(blocked.clone().unwrap_or_default(), window, cx));
        cx.subscribe(&message, |_, _, _: &InputEvent, cx| cx.notify()).detach(); // lint-allow(global-notify, detached-task): the server settings window is built by the root render over the columns, so every column's draw reads it; the subscription ends when the input entity it watches is dropped with the editor
        let find = |pick: fn(&AutomodAction) -> Option<String>| rule.actions.iter().find_map(pick);
        let edit = RuleEdit {
            id: rule.id.clone(),
            trigger_type: rule.trigger_type,
            fresh: rule.id.starts_with(FRESH),
            saving: false,
            opened: Vec::new(),
            fields: Fields::new(rule, window, cx),
            quarantine: rule.actions.contains(&AutomodAction::Quarantine),
            block: blocked.is_some(),
            message,
            alert: find(|a| if let AutomodAction::Alert { channel_id } = a { Some(channel_id.clone()) } else { None }),
            timeout: rule.actions.iter().find_map(|a| if let AutomodAction::Timeout { seconds } = a { Some(*seconds) } else { None }),
            roles: rule.exempt_roles.clone(),
            channels: rule.exempt_channels.clone(),
        };
        let edit = RuleEdit { opened: edit.print(cx), ..edit };
        if let Some(l) = self.lists() {
            l.rule_edit = Some(edit);
            l.picker = None;
        }
        cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
    }

    pub(super) fn close_rule_edit(&mut self, cx: &mut Context<Self>) {
        if let Some(l) = self.lists() {
            l.rule_edit = None;
            l.picker = None;
        }
        cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
    }

    pub(super) fn save_rule_edit(&mut self, cx: &mut Context<Self>) {
        let Some(view) = self.server_settings.as_ref() else { return };
        let Some(edit) = view.lists.rule_edit.as_ref() else { return };
        let message = edit.message.read(cx).value().to_string();
        let actions = match build_actions(edit, &message) {
            Ok(actions) => actions,
            Err(problem) => return self.show_toast(problem, cx),
        };
        let (name, trigger) = match edit.fields.read(cx) {
            Ok(read) => read,
            Err(problem) => return self.show_toast(problem, cx),
        };
        let (id, fresh, guild_id) = (edit.id.clone(), edit.fresh, view.guild_id.clone());
        let rule = AutomodRule { name, enabled: true, trigger, actions, exempt_roles: edit.roles.clone(), exempt_channels: edit.channels.clone() };
        let call = if fresh { api::create_automod_rule(&guild_id, &rule) } else { api::edit_automod_rule(&guild_id, &id, &rule) };
        self.edit_rule(cx, |e| e.saving = true);
        // The editor stays open with everything typed until Discord has taken it.
        self.settings_call(call, move |this, result, cx| {
            match result {
                Ok(_) => {
                    if this.lists().is_some_and(|l| l.rule_edit.as_ref().is_some_and(|e| e.id == id)) {
                        this.close_rule_edit(cx);
                    }
                    this.reload_server_page(Page::AutoMod, cx);
                }
                Err(error) => {
                    this.edit_rule(cx, |e| e.saving = false);
                    this.show_failure(error, cx);
                }
            }
        }, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actions_follow_the_toggles() {
        let all = actions_for(true, "  No spam  ", Some("c1"), Some(300), automod::KEYWORD).unwrap();
        assert_eq!(all, vec![AutomodAction::Block { custom_message: Some("No spam".into()) }, AutomodAction::Alert { channel_id: "c1".into() }, AutomodAction::Timeout { seconds: 300 }]);
        assert_eq!(actions_for(true, " ", None, None, automod::SPAM).unwrap(), vec![AutomodAction::Block { custom_message: None }]);
    }

    #[test]
    fn timeout_needs_a_keyword_or_mention_rule() {
        assert_eq!(actions_for(true, "", None, Some(60), automod::SPAM).unwrap().len(), 1);
        assert_eq!(actions_for(true, "", None, Some(60), automod::MENTION_SPAM).unwrap().len(), 2);
    }

    #[test]
    fn refuses_what_discord_would() {
        assert_eq!(actions_for(false, "", None, None, automod::KEYWORD), Err("Please add at least one action to this rule."));
        assert_eq!(actions_for(false, "", Some(""), None, automod::KEYWORD), Err("Pick a channel for the alert."));
        assert!(actions_for(true, &"x".repeat(151), None, None, automod::KEYWORD).is_err());
        assert!(actions_for(true, &"x".repeat(150), None, None, automod::KEYWORD).is_ok());
    }

    #[test]
    fn rows_summarise_actions() {
        let actions = [AutomodAction::Block { custom_message: None }, AutomodAction::Timeout { seconds: 60 }];
        assert_eq!(summary(&actions), "Block message · Timeout member");
    }
}
