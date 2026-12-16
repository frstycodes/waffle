// Desktop notifications for a reaction to your message and for a friend coming online, each behind its own
// Notifications setting. They follow the message rules' quiet states: Do Not Disturb, quiet mode, a muted
// place, the channel you're looking at and blocked or ignored people.
use super::{Level, Waffle, post};
use crate::{
    discord::{Emoji, Relation, Status},
    settings::ReactionNotifications,
};

impl Waffle {
    pub(crate) fn notify_reaction(&self, channel_id: &str, message_id: &str, reactor: &str, emoji: &Emoji, cx: &gpui_kit::App) {
        let Some(me) = &self.me else { return };
        let mode = self.prefs.reaction_notifications;
        if !self.prefs.desktop_notifications || mode == ReactionNotifications::Never || reactor == me.id || self.is_quiet() || self.hidden_author(reactor).is_some() {
            return;
        }
        if self.window_active && self.channel.as_ref().is_some_and(|c| c.id == channel_id) {
            return;
        }
        let Some(message) = self.feeds.get(channel_id).and_then(|f| f.messages.iter().find(|m| m.id == message_id)) else { return };
        if message.author.id != me.id {
            return;
        }
        let rules = self.rules_for(message, cx);
        if !reaction_allowed(mode, rules.dm, rules.muted, rules.level) {
            return;
        }
        let guild_id = self.guild_id_of(message);
        let emoji = if emoji.id.is_some() { format!(":{}:", emoji.name) } else { emoji.name.clone() };
        let body = match crate::p2p::app::summary(message) {
            Some(summary) => format!("Shared {summary}"),
            None if message.content.is_empty() => "your message".to_owned(),
            None => message.content.clone(),
        };
        let link = format!("https://discord.com/channels/{}/{channel_id}/{message_id}", guild_id.as_deref().unwrap_or("@me"));
        post(&format!("{} reacted {emoji}", self.user_name(reactor, cx)), &body, link);
    }

    pub(crate) fn notify_friend_online(&self, user_id: &str, now: Status, cx: &gpui_kit::App) {
        let was = self.presences.read(cx).get(user_id).map_or(Status::Offline, |p| p.status);
        if !friend_came_online(was, now) || !self.prefs.desktop_notifications || !self.prefs.friend_online_notifications || self.is_quiet() {
            return;
        }
        if !self.relationships.iter().any(|r| r.kind == Relation::Friend && r.user.id == user_id) {
            return;
        }
        post(&self.user_name(user_id, cx), "is online", "https://discord.com/channels/@me".to_owned());
    }

    fn is_quiet(&self) -> bool {
        self.my_status == Status::Dnd || self.account_settings.quiet_mode
    }
}

fn reaction_allowed(mode: ReactionNotifications, dm: bool, muted: bool, level: Level) -> bool {
    if muted || level == Level::Nothing {
        return false;
    }
    match mode {
        ReactionNotifications::Everywhere => true,
        ReactionNotifications::DmsOnly => dm,
        ReactionNotifications::Never => false,
    }
}

fn friend_came_online(was: Status, now: Status) -> bool {
    was == Status::Offline && now != Status::Offline
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reactions_follow_the_chosen_scope_and_mutes() {
        use ReactionNotifications::*;
        assert!(reaction_allowed(Everywhere, false, false, Level::All));
        assert!(!reaction_allowed(DmsOnly, false, false, Level::All));
        assert!(reaction_allowed(DmsOnly, true, false, Level::All));
        assert!(!reaction_allowed(Never, true, false, Level::All));
        assert!(!reaction_allowed(Everywhere, true, true, Level::All), "muted");
        assert!(!reaction_allowed(Everywhere, true, false, Level::Nothing), "set to Nothing");
    }

    #[test]
    fn only_going_from_offline_to_present_counts_as_coming_online() {
        assert!(friend_came_online(Status::Offline, Status::Online));
        assert!(friend_came_online(Status::Offline, Status::Idle));
        assert!(!friend_came_online(Status::Idle, Status::Online));
        assert!(!friend_came_online(Status::Online, Status::Offline));
    }
}
