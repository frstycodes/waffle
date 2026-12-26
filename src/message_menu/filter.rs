// Selected text into a server's AutoMod: "Filter (2 Words)" lists its keyword rules, and picking one adds the
// selection to it. And Configure, on the line that greets a new member.
use gpui_kit::Context;
use serde_json::Value;

use super::request::coded;
use crate::{
    Waffle,
    discord::{Message, Method, perm::MANAGE_GUILD},
    icons::Glyph,
    menu::{Entry, item, submenu},
    server_settings::access::Page,
};

pub(crate) const JOIN: u8 = 7;
// AutoMod's keyword trigger, how many such rules a server holds, and the words one filter takes.
const KEYWORD: u64 = 1;
const MOST_RULES: usize = 6;
const MOST_WORDS: usize = 1000;

#[derive(Clone, Default)]
pub(crate) enum Rules {
    #[default]
    Unasked,
    Loading,
    // The keyword rules as Discord sent them: an edit sends a rule's whole trigger back.
    Ready(Vec<Value>),
    Failed,
}

impl Waffle {
    fn managed_guild(&self, channel_id: &str) -> Option<String> {
        self.guilds.iter().find(|g| g.channel(channel_id).is_some()).filter(|_| self.can_in(channel_id, MANAGE_GUILD)).map(|g| g.id.clone())
    }

    // Asked for once the menu has selected text to filter.
    pub(super) fn load_filter_rules(&mut self, channel_id: &str, cx: &mut Context<Self>) {
        let (Some(guild_id), Some(client)) = (self.managed_guild(channel_id), self.client.clone()) else { return };
        self.menu_under.rules = Rules::Loading;
        let text = self.menu_under.text.clone();
        cx.spawn(async move |this, cx| {
            let timer = cx.background_executor().clone();
            let answer = coded(&client, Method::GET, format!("/guilds/{guild_id}/auto-moderation/rules"), None, &timer).await;
            this.update(cx, |this, cx| {
                // Another menu opened meanwhile, over something else.
                if this.menu_under.text != text || !matches!(this.menu_under.rules, Rules::Loading) {
                    return;
                }
                this.menu_under.rules = match answer {
                    Ok(Value::Array(rules)) => Rules::Ready(rules.into_iter().filter(|r| r["trigger_type"].as_u64() == Some(KEYWORD)).collect()),
                    _ => Rules::Failed,
                };
                cx.notify(); // lint-allow(waffle-notify, global-notify): the open menu is drawn by the root, over the columns
            })
            .ok();
        })
        // lint-allow(detached-task): one request, then it ends; holds only a WeakEntity
        .detach();
    }

    pub(super) fn filter_entry(&self, message: &Message) -> Option<Entry> {
        let text = &self.menu_under.text;
        let words = text.split(' ').count();
        let guild_id = self.managed_guild(&message.channel_id).filter(|_| !text.is_empty() && words <= MOST_WORDS)?;
        let create = |label: &'static str| {
            let (guild_id, text) = (guild_id.clone(), text.clone());
            item(label, move |this, window, cx| this.open_new_automod_rule(guild_id.clone(), &text, window, cx))
        };
        let inside = match &self.menu_under.rules {
            Rules::Unasked | Rules::Loading => vec![item("Loading", |_, _, _| {}).disabled().entry()],
            Rules::Failed => vec![item("Something went wrong! Please try again.", |_, _, _| {}).disabled().entry()],
            Rules::Ready(rules) if rules.is_empty() => vec![create("Create AutoMod Rule").entry()],
            Rules::Ready(rules) => {
                let mut rows: Vec<Entry> = rules.iter().map(|rule| self.rule_entry(&guild_id, rule)).collect();
                if rules.len() < MOST_RULES {
                    rows.extend([Entry::Separator, create("Create New AutoMod Rule").entry()]);
                }
                rows
            }
        };
        Some(submenu(if words == 1 { "Filter (1 Word)".to_owned() } else { format!("Filter ({words} Words)") }, inside).icon(Glyph::Shield).entry())
    }

    fn rule_entry(&self, guild_id: &str, rule: &Value) -> Entry {
        let name = rule["name"].as_str().unwrap_or_default().to_owned();
        let (guild_id, rule, word) = (guild_id.to_owned(), rule.clone(), self.menu_under.text.clone());
        let hint = does(&rule);
        item(name.clone(), move |this, _, cx| {
            let (guild_id, rule, word) = (guild_id.clone(), rule.clone(), word.clone());
            this.confirm("Add Keyword To Rule", format!("Are you sure you want to add {word} to {name} AutoMod rule?"), "Confirm", move |this, _, cx| this.add_keyword(&guild_id, &rule, &word, cx), cx);
        })
        .hint(hint)
        .entry()
    }

    fn add_keyword(&mut self, guild_id: &str, rule: &Value, word: &str, cx: &mut Context<Self>) {
        let (Some(client), Some(id)) = (self.client.clone(), rule["id"].as_str()) else { return };
        let (path, body) = (format!("/guilds/{guild_id}/auto-moderation/rules/{id}"), serde_json::json!({ "trigger_metadata": with_keyword(&rule["trigger_metadata"], word) }));
        cx.spawn(async move |this, cx| {
            let timer = cx.background_executor().clone();
            let answer = coded(&client, Method::PATCH, path, Some(body), &timer).await;
            this.update(cx, |this, cx| match answer {
                Ok(_) => this.show_toast("Success!", cx),
                Err(refused) => this.show_failure(refused.text, cx),
            })
            .ok();
        })
        // lint-allow(detached-task): one request, then it ends; holds only a WeakEntity
        .detach();
    }

    pub(super) fn configure_entry(&self, message: &Message) -> Option<Entry> {
        self.managed_guild(&message.channel_id).filter(|_| message.kind == JOIN)?;
        let channel_id = message.channel_id.clone();
        Some(item("Configure", move |this, window, cx| this.configure_greeting(&channel_id, window, cx)).icon(Glyph::Settings).entry())
    }

    /// The settings of the lines that greet new members in `channel_id`'s server.
    pub(crate) fn configure_greeting(&mut self, channel_id: &str, window: &mut gpui_kit::Window, cx: &mut Context<Self>) {
        let Some(guild_id) = self.managed_guild(channel_id) else { return };
        self.open_server_settings(guild_id, window, cx);
        self.open_server_page(Page::Engagement, cx);
    }
}

// The trigger with one more keyword and everything else as it was.
fn with_keyword(trigger: &Value, word: &str) -> Value {
    let mut trigger = trigger.clone();
    match trigger["keyword_filter"].as_array_mut() {
        Some(words) if words.iter().any(|w| w == word) => {}
        Some(words) => words.push(word.into()),
        None => trigger["keyword_filter"] = serde_json::json!([word]),
    }
    trigger
}

// What a rule does to a message it catches, in Discord's order.
fn does(rule: &Value) -> String {
    let has = |kind: u64| rule["actions"].as_array().is_some_and(|all| all.iter().any(|a| a["type"].as_u64() == Some(kind)));
    [(1, "Block message"), (2, "Send alert"), (3, "Timeout member")].into_iter().filter(|(kind, _)| has(*kind)).map(|(_, words)| words).collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_keyword_joins_the_rule_and_keeps_the_rest_of_it() {
        let trigger = serde_json::json!({ "keyword_filter": ["spam"], "regex_patterns": ["a+"], "allow_list": ["ok"] });
        let after = with_keyword(&trigger, "free nitro");
        assert_eq!(after, serde_json::json!({ "keyword_filter": ["spam", "free nitro"], "regex_patterns": ["a+"], "allow_list": ["ok"] }));
        assert_eq!(with_keyword(&after, "spam"), after, "a word it has isn't added twice");
    }

    #[test]
    fn a_rule_says_what_it_does() {
        let rule = serde_json::json!({ "actions": [{ "type": 3 }, { "type": 1 }] });
        assert_eq!(does(&rule), "Block message, Timeout member");
    }
}
