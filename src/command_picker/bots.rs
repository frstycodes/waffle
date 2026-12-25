//! `@bot words`: the bot's own commands those words may mean, offered over the box.
use super::*;
use crate::{
    composer::suggest::{Autocomplete as Offer, Suggestion},
    settings::proto::picks::Pick,
};

const OFFERED: usize = 10;

// The commands of `app` that `words` may mean, best first: ones they start, then one named by the first word.
fn meant(index: &CommandIndex, app: &str, words: &str) -> Vec<usize> {
    let words = words.to_lowercase();
    let first = words.split_whitespace().next().unwrap_or_default();
    let rank = |c: &AppCommand| match command_tier(c, &words) {
        Some(tier @ 0..=2) => Some(tier),
        _ => (c.name().to_lowercase() == first).then_some(3),
    };
    let mut found: Vec<(u8, usize)> = index.commands.iter().enumerate().filter(|(_, c)| c.application_id == app).filter_map(|(i, c)| Some((rank(c)?, i))).collect();
    found.sort_unstable();
    found.into_iter().take(OFFERED).map(|(_, i)| i).collect()
}

impl Waffle {
    // The bot whose mention the box opens with, and what follows it.
    fn asked_bot(&self, cx: &App) -> Option<(String, Range<usize>)> {
        let state = self.composer.read(cx);
        let content = state.content();
        let chip = content.tokens().iter().find(|t| t.range().start == 0)?;
        let id = chip.token().id().strip_prefix("<@")?.strip_suffix('>')?.to_owned();
        let member = self.guild_id.as_ref().and_then(|g| self.members.read(cx).by_guild.get(g)?.get(&id));
        let here = self.compose_channel();
        let friend = here.into_iter().flat_map(|c| c.recipients.iter().chain(&c.recipient)).find(|u| u.id == id);
        let author = || here.and_then(|c| self.feeds.get(&c.id)?.messages.iter().rev().map(|m| &m.author).find(|u| u.id == id));
        member.or(friend).or_else(author).filter(|u| u.bot)?;
        Some((id, chip.range().end..content.text().len()))
    }

    /// The commands to offer for a message that opens by naming a bot.
    /// Not verified: that a bot's application goes by the bot's own id, true of all but the oldest ones.
    pub(crate) fn suggest_bot_commands(&mut self, cx: &mut Context<Self>) -> Option<Offer> {
        if self.account_settings.pick(Pick::CommandSuggestions) == 0 || self.composing_unmade() {
            return None;
        }
        let (bot, after) = self.asked_bot(cx)?;
        self.ensure_command_index(cx);
        let text = self.composer.read(cx).value();
        let words = text[after].trim();
        if words.is_empty() || words.contains('\n') {
            return None;
        }
        let index = self.ready_index()?;
        let app = index.apps.iter().find(|a| a.id == bot)?;
        let grown = self.takes_adult_commands();
        let row = |i: usize| {
            let command = &index.commands[i];
            Suggestion { label: format!("/{}", command.display_name()), insert: String::new(), wire: String::new(), lead: SuggestLead::AppCommand(Box::new(app.clone()), i), detail: Some(command.description.clone()), color: None }
        };
        let mut offer = Offer::new(0..text.len(), &text);
        offer.group(format!("Commands matching {words}"), meant(&index, &bot, words).into_iter().filter(|i| grown || !super::adult::is_adult(&index.commands[*i])).map(row).collect());
        offer.optional = true;
        offer.any()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_find_the_bots_own_commands() {
        let command = |app: &str, name: &str| AppCommand { application_id: app.into(), path: name.split(' ').map(str::to_owned).collect(), ..Default::default() };
        let index = CommandIndex { commands: vec![command("7", "queue"), command("7", "play"), command("9", "play"), command("7", "playlist")], ..Default::default() };
        assert_eq!(meant(&index, "7", "pla"), [1, 3]);
        assert_eq!(meant(&index, "7", "Play some jazz"), [1], "the first word names one");
        assert!(meant(&index, "7", "please help").is_empty());
    }
}
