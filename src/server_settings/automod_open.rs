// A new AutoMod rule started from words picked elsewhere (a message's selection), open in the page's editor.
use gpui_kit::{Context, Window};

use super::{
    access::Page,
    api::{AutomodAction, automod},
    automod_rule::FRESH,
    automod_words::split_words,
    lists::Rule,
};
use crate::Waffle;

/// The id a custom word rule carries in the editor until Discord gives it one.
pub fn fresh_keyword_id() -> String {
    format!("{FRESH}{}", automod::KEYWORD)
}

pub fn keyword_rule(words: Vec<String>) -> Rule {
    Rule { id: fresh_keyword_id(), name: "Block Custom Words".into(), enabled: true, trigger_type: automod::KEYWORD, words, actions: vec![AutomodAction::Block { custom_message: None }], ..Default::default() }
}

impl Waffle {
    /// Create AutoMod Rule: the server's AutoMod page with a new rule open on `text`'s words.
    pub(crate) fn open_new_automod_rule(&mut self, guild_id: String, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.open_server_settings(guild_id, window, cx);
        self.open_server_page(Page::AutoMod, cx);
        self.toggle_rule_edit(&keyword_rule(split_words(text)), window, cx);
    }
}
