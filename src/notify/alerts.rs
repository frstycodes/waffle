// Desktop notifications for a reaction to your message and for a friend coming online, each behind its own
// Notifications setting. They follow the message rules' quiet states: Do Not Disturb, quiet mode, a muted
// place, the channel you're looking at and blocked or ignored people.
use super::{DM_WITH, Level, Note, PENDING, Waffle, message_link, post_note};
use crate::discord::{Emoji, Relation, Relationship, Status};

// The account's reaction_notifications.
const REACTIONS_DMS_ONLY: u8 = 1;
const REACTIONS_NEVER: u8 = 2;

impl Waffle {
    pub(crate) fn notify_reaction(&self, channel_id: &str, message_id: &str, reactor: &str, emoji: &Emoji, cx: &gpui_kit::App) {
        let Some(me) = &self.me else { return };
        let mode = self.account_settings.reaction_notifications;
        if !self.prefs.desktop_notifications || mode == REACTIONS_NEVER || reactor == me.id || self.is_quiet() || self.hidden_author(reactor).is_some() {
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
        let avatar = self.avatar_of(reactor, cx);
        post_note(Note {
            title: self.user_name(reactor, cx),
            body: self.reaction_body(message, emoji, cx),
            link: message_link(self.guild_id_of(message).as_deref(), channel_id, message_id),
            avatar,
            image: None,
            reply: false,
        });
    }

    pub(crate) fn notify_friend_online(&self, user_id: &str, now: Status, cx: &gpui_kit::App) {
        let was = self.presences.read(cx).get(user_id).map_or(Status::Offline, |p| p.status);
        if !friend_came_online(was, now) || !self.prefs.desktop_notifications || !self.account_settings.friend_online_notifications || self.is_quiet() {
            return;
        }
        if !self.relationships.iter().any(|r| r.kind == Relation::Friend && r.user.id == user_id) {
            return;
        }
        let (title, avatar) = (self.user_name(user_id, cx), self.avatar_of(user_id, cx));
        post_note(Note { title, body: "is online".to_owned(), link: format!("{DM_WITH}{user_id}"), avatar, image: None, reply: false });
    }

    // Discord says when someone's game is worth telling you about; only a person you know has a name here.
    pub(crate) fn notify_activity_start(&self, user_id: &str, game: &str, cx: &gpui_kit::App) {
        if !self.prefs.desktop_notifications || self.is_quiet() || self.hidden_author(user_id).is_some() {
            return;
        }
        let friend = self.relationships.iter().map(|r| &r.user).find(|u| u.id == user_id).cloned();
        let Some(user) = friend.or_else(|| self.known_users(cx).into_iter().find(|u| u.id == user_id)) else { return };
        let body = format!("{} started playing {game}!", self.notice_name(user_id, &user.name));
        post_note(Note { title: "Somebody Playin'".to_owned(), body, link: format!("{DM_WITH}{user_id}"), avatar: Some(user.avatar), image: None, reply: false });
    }

    // A reminder you set coming due; a click goes to its message. False when nothing may be posted.
    pub(crate) fn notify_reminder(&self, message: &crate::discord::Message, cx: &gpui_kit::App) -> bool {
        if !self.prefs.desktop_notifications || self.is_quiet() {
            return false;
        }
        let link = message_link(self.guild_id_of(message).as_deref(), &message.channel_id, &message.id);
        post_note(Note { title: "⏰ Reminder Due".to_owned(), body: self.notice_body(message, cx), link, avatar: None, image: None, reply: false });
        true
    }

    // Someone's friend request arriving, or yours accepted. Call before the change is applied.
    pub(crate) fn notify_relationship(&self, user_id: &str, now: Option<&Relationship>) {
        let Some(now) = now.filter(|_| self.prefs.desktop_notifications && !self.is_quiet()) else { return };
        let was = self.relationships.iter().find(|r| r.user.id == user_id);
        if !now.should_notify {
            return;
        }
        let Some(news) = friend_news(was.map(|r| r.kind), now.kind).filter(|n| *n != FriendNews::Asked || !self.filtered_request(now)) else { return };
        // Discord leaves the user out of an update to someone it already named.
        let user = if now.user.name.is_empty() { was.map_or(&now.user, |r| &r.user) } else { &now.user };
        let (body, link) = match news {
            FriendNews::Asked => ("Sent a friend request.", format!("{PENDING}{user_id}")),
            FriendNews::Accepted => ("Accepted your friend request.", format!("{DM_WITH}{user_id}")),
        };
        post_note(Note { title: user.name.clone(), body: body.to_owned(), link, avatar: Some(user.avatar.clone()), image: None, reply: false });
    }

    // What Discord's server words itself: a stream starting, a friendship anniversary, a friend's new profile.
    // Not verified: that this session receives them, and `route` naming a channel's path.
    pub(crate) fn notify_push(&self, push: &crate::discord::Push) {
        // Waffle words these two itself, from the presence and the reaction.
        let own = ["friend_online", "reaction"].iter().any(|kind| push.kind.contains(kind));
        if own || !self.prefs.desktop_notifications || self.is_quiet() {
            return;
        }
        let link = if push.route.starts_with("/channels/") { format!("https://discord.com{}", push.route) } else { String::new() };
        post_note(Note { title: push.title.clone(), body: push.body.clone(), link, avatar: push.icon.clone(), image: None, reply: false });
    }

    fn avatar_of(&self, user_id: &str, cx: &gpui_kit::App) -> Option<String> {
        let friend = self.relationships.iter().find(|r| r.user.id == user_id).map(|r| r.user.avatar.clone());
        friend.or_else(|| self.known_users(cx).into_iter().find(|u| u.id == user_id).map(|u| u.avatar))
    }

    pub(crate) fn is_quiet(&self) -> bool {
        self.my_status == Status::Dnd || self.account_settings.quiet_mode
    }
}

fn reaction_allowed(mode: u8, dm: bool, muted: bool, level: Level) -> bool {
    if muted || level == Level::Nothing {
        return false;
    }
    match mode {
        REACTIONS_NEVER => false,
        REACTIONS_DMS_ONLY => dm,
        _ => true,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FriendNews {
    Asked,
    Accepted,
}

fn friend_news(was: Option<Relation>, now: Relation) -> Option<FriendNews> {
    match (was, now) {
        (Some(Relation::Incoming), Relation::Incoming) => None,
        (_, Relation::Incoming) => Some(FriendNews::Asked),
        (Some(Relation::Outgoing), Relation::Friend) => Some(FriendNews::Accepted),
        _ => None,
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
        assert!(reaction_allowed(0, false, false, Level::All));
        assert!(!reaction_allowed(REACTIONS_DMS_ONLY, false, false, Level::All));
        assert!(reaction_allowed(REACTIONS_DMS_ONLY, true, false, Level::All));
        assert!(!reaction_allowed(REACTIONS_NEVER, true, false, Level::All));
        assert!(!reaction_allowed(0, true, true, Level::All), "muted");
        assert!(!reaction_allowed(0, true, false, Level::Nothing), "set to Nothing");
    }

    #[test]
    fn a_request_and_its_acceptance_are_news_once() {
        assert_eq!(friend_news(None, Relation::Incoming), Some(FriendNews::Asked));
        assert_eq!(friend_news(Some(Relation::Incoming), Relation::Incoming), None);
        assert_eq!(friend_news(Some(Relation::Outgoing), Relation::Friend), Some(FriendNews::Accepted));
        assert_eq!(friend_news(Some(Relation::Incoming), Relation::Friend), None, "accepting one yourself");
        assert_eq!(friend_news(None, Relation::Outgoing), None);
    }

    #[test]
    fn only_going_from_offline_to_present_counts_as_coming_online() {
        assert!(friend_came_online(Status::Offline, Status::Online));
        assert!(friend_came_online(Status::Offline, Status::Idle));
        assert!(!friend_came_online(Status::Idle, Status::Online));
        assert!(!friend_came_online(Status::Online, Status::Offline));
    }
}
