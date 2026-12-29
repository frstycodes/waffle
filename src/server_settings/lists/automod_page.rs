// The AutoMod page: Discord's preset rules, set up or not, then the server's own word rules.
use gpui_kit::{AnyElement, ClickEvent, Context, InteractiveElement, IntoElement, ParentElement, Pixels, Point, SharedString, StatefulInteractiveElement, Styled, Window, div};

use super::{
    Page, Rule,
    api::{self, AutomodAction, AutomodRule, Trigger, automod},
};
use crate::{
    Waffle,
    channel_settings::Load,
    icons::Glyph,
    menu::item,
    server_settings::{
        automod_rule,
        automod_words::{Content, split_words},
        view::{failed, loading_rows},
    },
    ui::{self, OnPress as _},
};

// Discord's preset rules, in its order: what "Set up" creates for each.
fn preset(trigger_type: u8) -> AutomodRule {
    let block = vec![AutomodAction::Block { custom_message: None }];
    let (name, trigger) = match trigger_type {
        automod::MENTION_SPAM => ("Block Mention Spam", Trigger::MentionSpam { limit: 20, raid_protection: true }),
        automod::SPAM => ("Block Suspected Spam Content", Trigger::Spam),
        _ => ("Block Commonly Flagged Words", Trigger::Preset { presets: vec![1, 2, 3], allow: Vec::new() }),
    };
    AutomodRule { name: name.into(), enabled: true, trigger, actions: block, exempt_roles: Vec::new(), exempt_channels: Vec::new() }
}

// Discord keeps this many custom word rules per server.
const CUSTOM_RULES: usize = 6;

// The profile-name rule as it starts: no words yet, so it is filled in before it exists.
fn profile_rule() -> Rule {
    Rule { id: format!("{}{}", automod_rule::FRESH, automod::MEMBER_PROFILE), name: "Block Words in Member Profile Names".into(), enabled: true, trigger_type: automod::MEMBER_PROFILE, content: Content::default(), actions: vec![AutomodAction::Quarantine], ..Default::default() }
}

impl Waffle {
    pub(super) fn ss_automod_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(view) = self.server_settings.as_ref() else { return Vec::new() };
        let guild_id = view.guild_id.clone();
        let rules = match &view.lists.rules {
            Load::Loading => return vec![loading_rows()],
            Load::Failed(e) => return vec![failed("Couldn't load AutoMod rules", e, cx)],
            Load::Ready(rules) => rules.clone(),
        };
        let mut rows: Vec<AnyElement> = Vec::new();
        for (i, kind) in [automod::MENTION_SPAM, automod::SPAM, automod::KEYWORD_PRESET].into_iter().enumerate() {
            let template = preset(kind);
            match rules.iter().find(|r| r.trigger_type == kind) {
                Some(rule) => rows.push(self.ss_rule_row(&guild_id, rule, i > 0, window, cx)),
                None => {
                    let call = api::create_automod_rule(&guild_id, &template);
                    let call = std::cell::Cell::new(Some(call));
                    rows.push(
                        ui::Item::setting(SharedString::from(format!("ss-automod-{kind}")), i > 0, cx)
                            .child(ui::settings_text(template.name.clone(), Some("Not set up"), cx))
                            .child(ui::Button::new(SharedString::from(format!("ss-automod-setup-{kind}"))).variant(ui::ButtonVariant::Secondary).child("Set up").on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(call) = call.take() {
                                    this.act_and_reload(call, Page::AutoMod, cx);
                                }
                            })))
                            .into_any_element(),
                    );
                }
            }
        }
        let made = rules.iter().filter(|r| r.trigger_type == automod::KEYWORD).count();
        let custom: Vec<AnyElement> = rules.iter().filter(|r| r.trigger_type == automod::KEYWORD).enumerate().map(|(i, r)| self.ss_rule_row(&guild_id, r, i > 0, window, cx)).collect();
        let words = ui::InputGroup::search("ss-automod-words", &view.lists.words, cx);
        let add = ui::Button::new("ss-automod-add").size(ui::ButtonSize::Lg).child("Create rule").on_click(cx.listener(move |this, _, _, cx| {
            let Some(view) = &this.server_settings else { return };
            let words = split_words(&view.lists.words.read(cx).value());
            if words.is_empty() {
                return;
            }
            let rule = AutomodRule { name: "Block Custom Words".into(), enabled: true, trigger: Trigger::Keyword { words, regex: Vec::new(), allow: Vec::new() }, actions: vec![AutomodAction::Block { custom_message: None }], exempt_roles: Vec::new(), exempt_channels: Vec::new() };
            let g = view.guild_id.clone();
            this.act_and_reload(api::create_automod_rule(&g, &rule), Page::AutoMod, cx);
        }));
        let more = (made < CUSTOM_RULES).then(|| ui::row().gap_3().child(div().flex_1().child(words)).child(add));
        let members = match rules.iter().find(|r| r.trigger_type == automod::MEMBER_PROFILE) {
            Some(rule) => self.ss_rule_row(&guild_id, rule, false, window, cx),
            None => {
                let rule = profile_rule();
                let editor = self.ss_rule_editor(&rule.id, cx);
                let row = ui::Item::setting("ss-automod-profile", false, cx)
                    .child(ui::settings_text(rule.name.clone(), Some("Not set up"), cx))
                    .child(ui::Button::new("ss-automod-setup-profile").variant(ui::ButtonVariant::Secondary).child("Set up").on_click(cx.listener(move |this, _, window, cx| this.switch_rule_edit(rule.clone(), window, cx))));
                ui::col().child(row).children(editor).into_any_element()
            }
        };
        let drafted = self.ss_rule_editor(&crate::server_settings::automod_open::fresh_keyword_id(), cx);
        vec![
            ui::settings_group("Members", cx).child(ui::Card::new(cx).child(members)).into_any_element(),
            ui::settings_group("Rules", cx).child(ui::Card::new(cx).id("ss-automod").children(rows)).child(ui::settings_caption("Matching messages are blocked before they post. Admins and members with Manage server are exempt.", cx)).into_any_element(),
            ui::settings_group("Custom words", cx).child(ui::Card::new(cx).children(custom).children(drafted)).children(more).child(ui::settings_caption("Up to six custom word rules. Separate words with commas; * matches any letters.", cx)).into_any_element(),
        ]
    }

    fn open_rule_menu(&mut self, guild_id: &str, rule: &Rule, at: Point<Pixels>, cx: &mut Context<Self>) {
        let mut entries = Vec::new();
        if self.developer_mode {
            let id = rule.id.clone();
            entries.push(item("Copy AutoMod Rule ID", move |this, _, cx| this.copy_text(id.clone(), cx)).icon(Glyph::Id).entry());
        }
        let (guild_id, rule) = (guild_id.to_owned(), rule.clone());
        entries.push(item("Delete Rule", move |this, _, cx| this.ask_delete_rule(&guild_id, &rule, cx)).danger().icon(Glyph::Trash).entry());
        self.open_menu(at, entries, cx);
    }

    fn ask_delete_rule(&mut self, guild_id: &str, rule: &Rule, cx: &mut Context<Self>) {
        let community = self.guilds.iter().any(|g| g.id == guild_id && g.has_feature(crate::joining::features::COMMUNITY));
        if community && rule.trigger_type == automod::MENTION_SPAM {
            return self.alert("Cannot delete rule", "The Mention Spam AutoMod rule cannot be deleted from community servers. Please disable the rule instead.", cx);
        }
        let (g, id) = (guild_id.to_owned(), rule.id.clone());
        self.confirm_delete("Remove Rule", format!("Are you sure you want to remove the \"{}\" AutoMod rule?", rule.name), "Remove Rule", move |this, _, cx| this.act_and_reload(api::delete_automod_rule(&g, &id), Page::AutoMod, cx), cx);
    }

    fn ss_rule_row(&self, guild_id: &str, rule: &Rule, line: bool, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (g, id, enabled) = (guild_id.to_owned(), rule.id.clone(), rule.enabled);
        let detail = if rule.words.is_empty() { Some(automod_rule::summary(&rule.actions)).filter(|s| !s.is_empty()) } else { Some(rule.words.join(", ")) };
        let toggle = ui::Switch::new(SharedString::from(format!("ss-rule-switch-{}", rule.id))).checked(enabled);
        let delete = {
            let (g, rule) = (guild_id.to_owned(), rule.clone());
            ui::Button::new(SharedString::from(format!("ss-rule-more-{}", rule.id))).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconSm).icon(Glyph::MoreVertical).tooltip_text("More options").on_press(cx.listener(move |this, event: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.open_rule_menu(&g, &rule, event.position(), cx);
            }))
        };
        let row = ui::Item::setting(SharedString::from(format!("ss-rule-{}", rule.id)), line, cx).child(ui::settings_text(rule.name.clone(), detail, cx)).child(self.ss_rule_edit_button(rule, cx)).child(delete).child(toggle);
        let editor = self.ss_rule_editor(&rule.id, cx);
        // Low stakes and reversible: flips at once, flips back if Discord refuses.
        let (g2, menu_rule) = (guild_id.to_owned(), rule.clone());
        let row = ui::settings_choice(row, cx)
            .on_mouse_down(gpui_kit::MouseButton::Right, cx.listener(move |this, event: &gpui_kit::MouseDownEvent, _, cx| this.open_rule_menu(&g2, &menu_rule, event.position, cx)))
            .on_click(cx.listener(move |this, _, _, cx| {
                let flip = |this: &mut Waffle, on: bool| {
                    if let Some(Load::Ready(rules)) = this.lists().map(|l| &mut l.rules)
                        && let Some(r) = rules.iter_mut().find(|r| r.id == id) {
                            r.enabled = on;
                        }
                };
                flip(this, !enabled);
                let id2 = id.clone();
                this.settings_call(api::set_automod_enabled(&g, &id, !enabled), move |this, r, cx| {
                    if let Err(e) = r {
                        if let Some(Load::Ready(rules)) = this.lists().map(|l| &mut l.rules)
                            && let Some(r) = rules.iter_mut().find(|r| r.id == id2) {
                                r.enabled = enabled;
                            }
                        this.show_toast(e, cx);
                    }
                }, cx);
                cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
            }));
        ui::col().child(row).children(editor).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn presets_match_their_trigger() {
        assert_eq!(preset(automod::MENTION_SPAM).body()["trigger_type"], 5);
        assert_eq!(preset(automod::SPAM).body()["trigger_type"], 3);
        assert_eq!(preset(automod::KEYWORD_PRESET).body()["trigger_metadata"]["presets"], json!([1, 2, 3]));
    }
}
