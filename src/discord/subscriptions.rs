// Channels a server sells through a role subscription.
use super::{Channel, ChannelKind, Guild, Role, VIEW_CHANNEL, perm};

impl Guild {
    /// Whether `channel` (or the channel a thread hangs off) is open to subscribers alone: nothing in it is forwarded.
    pub fn sells_channel(&self, me: &str, channel: &Channel) -> bool {
        let selling = self.has_feature("ROLE_SUBSCRIPTIONS_ENABLED") && (self.has_feature("CREATOR_MONETIZABLE") || self.has_feature("CREATOR_MONETIZABLE_PROVISIONAL"));
        if !selling {
            return false;
        }
        let (_, mine) = self.acting_as(me);
        let sold = |role: &&Role| role.subscription.is_some_and(|on_sale| on_sale || mine.contains(&role.id));
        let channel = self.overwrite_source(channel);
        let needed = match channel.kind {
            ChannelKind::Voice => VIEW_CHANNEL | perm::CONNECT,
            _ => VIEW_CHANNEL,
        };
        let given = |id: &str| channel.overwrites.iter().find(|o| o.id == id);
        if self.roles.iter().filter(sold).any(|role| given(&role.id).is_some_and(|o| o.allow & needed == needed && o.deny & needed == 0)) {
            return true;
        }
        // A server closed to everyone else opens all its channels to a subscriber role that can see them.
        let closed = self.roles.iter().find(|r| r.id == self.id).is_some_and(|r| r.permissions & VIEW_CHANNEL == 0);
        closed && given(&self.id).is_none_or(|o| o.deny & VIEW_CHANNEL == 0) && self.roles.iter().filter(sold).any(|r| r.permissions & VIEW_CHANNEL != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discord::Overwrite;

    fn server(on_sale: bool, everyone: u64) -> Guild {
        let roles = vec![Role { id: "1".into(), permissions: everyone, ..Default::default() }, Role { id: "5".into(), permissions: VIEW_CHANNEL, subscription: Some(on_sale), ..Default::default() }];
        Guild { id: "1".into(), roles, features: vec!["ROLE_SUBSCRIPTIONS_ENABLED".into(), "CREATOR_MONETIZABLE".into()], ..Default::default() }
    }

    fn room(allow: u64) -> Channel {
        let overwrites = if allow == 0 { Vec::new() } else { vec![Overwrite { id: "5".into(), allow, deny: 0, member: false }] };
        let parsed = crate::discord::parse_channel(&serde_json::json!({ "id": "9", "name": "vault", "type": 0 }), "1").expect("a text channel");
        Channel { overwrites, ..parsed }
    }

    #[test]
    fn a_channel_opened_by_a_sold_role_is_sold() {
        assert!(server(true, VIEW_CHANNEL).sells_channel("me", &room(VIEW_CHANNEL)));
        assert!(!server(true, VIEW_CHANNEL).sells_channel("me", &room(0)));
        assert!(!server(false, VIEW_CHANNEL).sells_channel("me", &room(VIEW_CHANNEL)), "no longer sold, and not yours");
        assert!(!Guild { features: Vec::new(), ..server(true, VIEW_CHANNEL) }.sells_channel("me", &room(VIEW_CHANNEL)));
    }

    #[test]
    fn a_server_only_subscribers_can_see_sells_every_channel() {
        assert!(server(true, 0).sells_channel("me", &room(0)));
    }
}
