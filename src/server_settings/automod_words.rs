// What an AutoMod rule looks for: words, regex patterns, what it lets through, Discord's word lists, or how many
// mentions are too many. The fields the rule editor shows for it, and what stops them from being saved.
use gpui_kit::{
    AnyElement, App, AppContext, Context, Entity, Focusable, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window,
    component::input::{Input, InputEvent, InputState, Textarea, TextareaState},
};
use serde_json::Value;

use super::{
    api::{Trigger, automod},
    lists::Rule,
};
use crate::{Waffle, ui};

const NAME_LIMIT: usize = 100;
const WORDS_LIMIT: usize = 1000;
const WORD_LENGTH: usize = 60;
const REGEX_LIMIT: usize = 10;
const REGEX_LENGTH: usize = 260;
const MENTIONS: std::ops::RangeInclusive<u8> = 1..=50;

// Discord's own word lists, in its order.
const PRESETS: [(u8, &str); 3] = [(1, "Severe Profanity"), (3, "Insults & Slurs"), (2, "Sexual Content")];

/// A rule's trigger beyond its plain words.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Content {
    pub regex: Vec<String>,
    pub allow: Vec<String>,
    pub presets: Vec<u8>, // lint-allow(unbounded-growth): Discord has three word lists, and a list is added only when it isn't here
    pub limit: u8,
    pub raid: bool,
}

impl Content {
    pub fn parse(meta: &Value) -> Self {
        let texts = |key: &str| meta[key].as_array().into_iter().flatten().filter_map(|w| w.as_str().map(str::to_owned)).collect();
        Content {
            regex: texts("regex_patterns"),
            allow: texts("allow_list"),
            presets: meta["presets"].as_array().into_iter().flatten().filter_map(|p| p.as_u64().and_then(|p| u8::try_from(p).ok())).collect(),
            limit: meta["mention_total_limit"].as_u64().and_then(|l| u8::try_from(l).ok()).unwrap_or(0),
            raid: meta["mention_raid_protection_enabled"].as_bool().unwrap_or(false),
        }
    }
}

/// The editor's boxes for one rule.
pub struct Fields {
    trigger_type: u8,
    name: Entity<InputState>,
    words: Entity<TextareaState>,
    regex: Entity<TextareaState>,
    allow: Entity<TextareaState>,
    limit: Entity<InputState>,
    presets: Vec<u8>, // lint-allow(unbounded-growth): Discord has three word lists, and a list is added only when it isn't here
    raid: bool,
}

// The boxes' texts, apart from the window so what's wrong with them can be tested.
struct Texts {
    name: String,
    words: String,
    regex: String,
    allow: String,
    limit: String,
}

impl Fields {
    pub fn new(rule: &Rule, window: &mut Window, cx: &mut Context<Waffle>) -> Self {
        let line = |placeholder: &'static str, value: String, window: &mut Window, cx: &mut Context<Waffle>| {
            let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
            input.update(cx, |s, cx| s.set_value(value, window, cx));
            cx.subscribe(&input, Waffle::rule_box_changed).detach(); // lint-allow(detached-task): the subscription ends when the input entity it watches is dropped with the editor
            input
        };
        let name = line("Rule name", rule.name.clone(), window, cx);
        let limit = line("20", rule.content.limit.to_string(), window, cx);
        let area = |placeholder: &'static str, value: String, window: &mut Window, cx: &mut Context<Waffle>| {
            let input = cx.new(|cx| TextareaState::new(window, cx).placeholder(placeholder));
            input.update(cx, |s, cx| s.set_value(value, window, cx));
            cx.subscribe(&input, Waffle::rule_box_changed).detach(); // lint-allow(detached-task): the subscription ends when the input entity it watches is dropped with the editor
            input
        };
        Fields {
            trigger_type: rule.trigger_type,
            name,
            words: area("Words or phrases, separated by commas", rule.words.join(", "), window, cx),
            regex: area("One pattern per line", rule.content.regex.join("\n"), window, cx),
            allow: area("Words or phrases, separated by commas", rule.content.allow.join(", "), window, cx),
            limit,
            presets: rule.content.presets.clone(),
            raid: rule.content.raid,
        }
    }

    fn texts(&self, cx: &App) -> Texts {
        Texts {
            name: self.name.read(cx).value().to_string(),
            words: self.words.read(cx).value().to_string(),
            regex: self.regex.read(cx).value().to_string(),
            allow: self.allow.read(cx).value().to_string(),
            limit: self.limit.read(cx).value().to_string(),
        }
    }

    pub fn name(&self, cx: &App) -> String {
        self.name.read(cx).value().to_string()
    }

    // Everything in the boxes, as text.
    pub fn print(&self, cx: &App) -> Vec<String> {
        let Texts { name, words, regex, allow, limit } = self.texts(cx);
        let mut presets = self.presets.clone();
        presets.sort_unstable();
        vec![name, words, regex, allow, limit, format!("{presets:?} {}", self.raid)]
    }

    // The rule's name and trigger, or what stops the save.
    pub fn read(&self, cx: &App) -> Result<(String, Trigger), String> {
        build(self.trigger_type, &self.texts(cx), &self.presets, self.raid)
    }

    pub fn flip_preset(&mut self, preset: u8) {
        if self.presets.contains(&preset) {
            self.presets.retain(|p| *p != preset);
        } else {
            self.presets.push(preset);
        }
    }
}

pub fn split_words(text: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    for word in text.split([',', '\n']).map(str::trim).filter(|w| !w.is_empty()) {
        if !words.iter().any(|w| w == word) {
            words.push(word.to_owned());
        }
    }
    words
}

fn too_long(list: &[String], most: usize) -> Option<&String> {
    list.iter().find(|w| w.chars().count() > most)
}

fn build(trigger_type: u8, texts: &Texts, presets: &[u8], raid_protection: bool) -> Result<(String, Trigger), String> {
    let name = texts.name.trim().to_owned();
    if name.is_empty() || name.chars().count() > NAME_LIMIT {
        return Err(format!("Rule names are 1 to {NAME_LIMIT} characters."));
    }
    let (words, allow) = (split_words(&texts.words), split_words(&texts.allow));
    let regex: Vec<String> = texts.regex.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_owned).collect();
    let allow_limit = if trigger_type == automod::KEYWORD_PRESET { WORDS_LIMIT } else { 100 };
    if allow.len() > allow_limit {
        return Err(format!("A rule allows at most {allow_limit} words or phrases."));
    }
    if let Some(long) = too_long(&allow, WORD_LENGTH).or_else(|| too_long(&words, WORD_LENGTH)) {
        return Err(format!("\"{long}\" is over {WORD_LENGTH} characters."));
    }
    let trigger = match trigger_type {
        automod::KEYWORD | automod::MEMBER_PROFILE => {
            if words.is_empty() && regex.is_empty() {
                return Err("Add at least one word or pattern.".into());
            }
            if words.len() > WORDS_LIMIT {
                return Err(format!("A rule holds at most {WORDS_LIMIT} words."));
            }
            if regex.len() > REGEX_LIMIT || too_long(&regex, REGEX_LENGTH).is_some() {
                return Err(format!("A rule holds at most {REGEX_LIMIT} patterns of up to {REGEX_LENGTH} characters."));
            }
            if trigger_type == automod::KEYWORD { Trigger::Keyword { words, regex, allow } } else { Trigger::MemberProfile { words, regex, allow } }
        }
        automod::KEYWORD_PRESET => {
            if presets.is_empty() {
                return Err("Pick at least one word list.".into());
            }
            Trigger::Preset { presets: presets.to_vec(), allow }
        }
        automod::MENTION_SPAM => match texts.limit.trim().parse::<u8>().ok().filter(|l| MENTIONS.contains(l)) {
            Some(limit) => Trigger::MentionSpam { limit, raid_protection },
            None => return Err(format!("The mention limit is {} to {}.", MENTIONS.start(), MENTIONS.end())),
        },
        _ => Trigger::Spam,
    };
    Ok((name, trigger))
}

impl Waffle {
    fn rule_box_changed<T>(&mut self, _: Entity<T>, _: &InputEvent, cx: &mut Context<Self>) {
        cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
    }

    pub(super) fn ss_rule_fields(&self, fields: &Fields, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let area = |id: &'static str, title: &'static str, hint: &'static str, input: &Entity<TextareaState>, cx: &mut Context<Self>| {
            let focus = input.read(cx).focus_handle(cx);
            ui::Field::new(title, cx)
                .child(ui::Textarea::new(id, Textarea::new(input).appearance(false).px_0().text_size(ui::TEXT_SM), &focus))
                .child(ui::FieldDescription::new(hint, None, cx))
                .into_any_element()
        };
        let line = |id: &'static str, title: &'static str, input: &Entity<InputState>, cx: &mut Context<Self>| {
            let focus = input.read(cx).focus_handle(cx);
            ui::Field::new(title, cx).child(ui::Input::new(id, Input::new(input).appearance(false), &focus)).into_any_element()
        };
        let mut out = vec![line("ss-rule-name", "Rule name", &fields.name, cx)];
        let kind = fields.trigger_type;
        if matches!(kind, automod::KEYWORD | automod::MEMBER_PROFILE) {
            out.push(area("ss-rule-words", "Words or phrases", "Not case-sensitive. * matches any letters.", &fields.words, cx));
            out.push(area("ss-rule-regex", "Regex patterns (advanced)", "Rust-flavored regex, one per line, 10 at most.", &fields.regex, cx));
        }
        if kind == automod::KEYWORD_PRESET {
            let rows = PRESETS.iter().enumerate().map(|(i, &(preset, title))| {
                let row = ui::Item::setting(SharedString::from(format!("ss-rule-preset-{preset}")), i > 0, cx).child(ui::settings_text(title, None::<&str>, cx)).child(ui::Switch::new(SharedString::from(format!("ss-rule-preset-switch-{preset}"))).checked(fields.presets.contains(&preset)));
                ui::settings_choice(row, cx).on_click(cx.listener(move |this, _, _, cx| this.edit_rule(cx, |e| e.fields.flip_preset(preset)))).into_any_element()
            });
            out.push(ui::settings_group("Word lists", cx).child(ui::Card::new(cx).children(rows)).into_any_element());
        }
        if matches!(kind, automod::KEYWORD | automod::MEMBER_PROFILE | automod::KEYWORD_PRESET) {
            out.push(area("ss-rule-allow", "Allow words or phrases", "These are let through even when they match.", &fields.allow, cx));
        }
        if kind == automod::MENTION_SPAM {
            out.push(line("ss-rule-limit", "Unique mentions per message", &fields.limit, cx));
            let row = ui::Item::setting("ss-rule-raid", false, cx).child(ui::settings_text("Enable mention raid detection", Some("Steps in when many members mention at once."), cx)).child(ui::Switch::new("ss-rule-raid-switch").checked(fields.raid));
            out.push(ui::Card::new(cx).child(ui::settings_choice(row, cx).on_click(cx.listener(|this, _, _, cx| this.edit_rule(cx, |e| e.fields.raid = !e.fields.raid)))).into_any_element());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(words: &str, regex: &str, limit: &str) -> Texts {
        Texts { name: " Words ".into(), words: words.into(), regex: regex.into(), allow: String::new(), limit: limit.into() }
    }

    #[test]
    fn words_split_on_commas_and_lines_and_patterns_on_lines_alone() {
        let (name, trigger) = build(automod::KEYWORD, &texts("a, b\na", "x{1,2}\n\ny", ""), &[], false).unwrap();
        assert_eq!(name, "Words");
        assert_eq!(trigger, Trigger::Keyword { words: vec!["a".into(), "b".into()], regex: vec!["x{1,2}".into(), "y".into()], allow: vec![] });
    }

    #[test]
    fn what_discord_would_refuse_is_named_first() {
        assert!(build(automod::KEYWORD, &texts("", "", ""), &[], false).is_err());
        assert!(build(automod::KEYWORD, &texts(&"x".repeat(61), "", ""), &[], false).is_err());
        assert!(build(automod::KEYWORD_PRESET, &texts("", "", ""), &[], false).is_err());
        assert!(build(automod::MENTION_SPAM, &texts("", "", "51"), &[], true).is_err());
        assert_eq!(build(automod::MENTION_SPAM, &texts("", "", "50"), &[], true).unwrap().1, Trigger::MentionSpam { limit: 50, raid_protection: true });
    }

    #[test]
    fn a_rule_keeps_everything_discord_stored() {
        let meta = serde_json::json!({ "regex_patterns": ["a+"], "allow_list": ["ok"], "presets": [1, 3], "mention_total_limit": 7, "mention_raid_protection_enabled": true });
        assert_eq!(Content::parse(&meta), Content { regex: vec!["a+".into()], allow: vec!["ok".into()], presets: vec![1, 3], limit: 7, raid: true });
    }
}
