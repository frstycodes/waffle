//! Who people are to you: relationships as Discord sends them, and the name to show for someone.
use gpui_kit::Context;
use serde_json::Value;

use crate::{
    Waffle,
    discord::{Channel, Relation, Relationship, User},
};

// Outside a server: the nickname you gave a friend, else the name they show. A server's own nickname comes
// first inside it (`member_name`).
pub(crate) fn friend_name<'a>(relationships: &'a [Relationship], user: &'a User) -> &'a str {
    nickname(relationships, &user.id).unwrap_or(&user.name)
}

pub(crate) fn nickname<'a>(relationships: &'a [Relationship], user_id: &str) -> Option<&'a str> {
    relationships.iter().find(|r| r.user.id == user_id && r.kind == Relation::Friend)?.nickname.as_deref()
}

// What a group without a name of its own is called.
pub(crate) fn group_name(relationships: &[Relationship], recipients: &[User]) -> String {
    recipients.iter().map(|u| friend_name(relationships, u)).collect::<Vec<_>>().join(", ")
}

// What a DM is called: a 1:1 by the friend's name, an unnamed group by its members', a named group as it is.
fn dm_name(relationships: &[Relationship], channel: &Channel, was: &[Relationship]) -> Option<String> {
    let names = |from: &[Relationship]| channel.recipients.iter().map(|u| friend_name(from, u).to_owned()).collect::<Vec<_>>().join(", ");
    if let Some(user) = &channel.recipient {
        return Some(friend_name(relationships, user).to_owned());
    }
    let derived = channel.recipients.iter().map(|u| u.name.as_str()).collect::<Vec<_>>().join(", ");
    (channel.name == derived || channel.name == names(was)).then(|| names(relationships))
}

impl Waffle {
    pub(crate) fn friend_name<'a>(&'a self, user: &'a User) -> &'a str {
        friend_name(&self.relationships, user)
    }

    pub(crate) fn friend_nickname(&self, user_id: &str) -> Option<&str> {
        nickname(&self.relationships, user_id)
    }

    // Requests that count: not spam, and not from someone you ignore.
    pub(crate) fn incoming_requests(&self) -> impl Iterator<Item = &Relationship> {
        self.relationships.iter().filter(|r| r.kind == Relation::Incoming && !self.filtered_request(r))
    }

    pub(crate) fn filtered_request(&self, r: &Relationship) -> bool {
        r.kind == Relation::Incoming && (r.spam || self.ignored.contains(&r.user.id))
    }

    // The DM lists and the open DM carry the name every surface draws, so friend nicknames go in here. `was` is
    // the relationships those names were last made from.
    pub(crate) fn name_dms(&mut self, was: &[Relationship]) {
        let relationships = &self.relationships;
        for channel in self.dms.iter_mut().chain(&mut self.dm_requests).chain(&mut self.channel) {
            if matches!(channel.raw_type, 1 | 3)
                && let Some(name) = dm_name(relationships, channel, was)
            {
                channel.name = name;
            }
        }
    }

    pub(crate) fn relationship_changed(&mut self, user_id: &str, relationship: Option<Relationship>) {
        let was = self.relationships.clone();
        let known = self.relationships.iter().position(|r| r.user.id == user_id).map(|i| self.relationships.remove(i));
        if let Some(mut relationship) = relationship {
            if relationship.user.name.is_empty()
                && let Some(known) = known
            {
                relationship.user = known.user;
            }
            if relationship.ignored {
                self.ignored.insert(user_id.to_owned());
            }
            self.relationships.push(relationship);
        }
        self.name_dms(&was);
    }

    // RELATIONSHIP_UPDATE, with only what changed; ignoring someone arrives here too, whether or not they are
    // anything else to you.
    pub(crate) fn relationship_patched(&mut self, patch: &Value) {
        let Some(user_id) = patch["id"].as_str() else { return };
        if let Some(ignored) = patch["user_ignored"].as_bool() {
            match ignored {
                true => self.ignored.insert(user_id.to_owned()),
                false => self.ignored.remove(user_id),
            };
        }
        let was = self.relationships.clone();
        patch_relationship(&mut self.relationships, user_id, patch);
        self.name_dms(&was);
    }

    // Your nickname for a friend shows at once; Discord's refusal brings the old one back.
    pub(crate) fn set_friend_nickname(&mut self, user_id: &str, nickname: Option<String>, cx: &mut Context<Self>) {
        let before = self.friend_nickname(user_id).map(str::to_owned);
        if before == nickname {
            return;
        }
        let put = |this: &mut Waffle, id: &str, nickname: Option<String>| {
            let was = this.relationships.clone();
            if let Some(r) = this.relationships.iter_mut().find(|r| r.user.id == id) {
                r.nickname = nickname;
            }
            this.name_dms(&was);
        };
        let (a, b, shown) = (user_id.to_owned(), user_id.to_owned(), nickname.clone());
        self.rest_optimistic(
            crate::discord::Method::PATCH,
            format!("/users/@me/relationships/{user_id}"),
            Some(serde_json::json!({ "nickname": nickname })),
            move |this, _| put(this, &a, shown),
            move |this, _| put(this, &b, before),
            cx,
        );
    }
}

fn patch_relationship(relationships: &mut Vec<Relationship>, user_id: &str, patch: &Value) {
    let kind = patch["type"].as_u64().map(Relation::parse);
    let at = relationships.iter().position(|r| r.user.id == user_id);
    match (at, kind) {
        (Some(at), Some(None)) => {
            relationships.remove(at);
        }
        (Some(at), kind) => {
            let known = &mut relationships[at];
            if let Some(Some(kind)) = kind {
                known.kind = kind;
            }
            known.apply(patch);
        }
        (None, Some(Some(kind))) => {
            let mut added = Relationship { user: crate::discord::parse_user(&patch["user"]), kind, ..Default::default() };
            added.apply(patch);
            added.user.id = user_id.to_owned();
            relationships.push(added);
        }
        (None, _) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn person(id: &str, name: &str) -> User {
        User { id: id.into(), name: name.into(), ..Default::default() }
    }

    fn friend(id: &str, name: &str, nickname: Option<&str>) -> Relationship {
        Relationship { user: person(id, name), nickname: nickname.map(str::to_owned), ..Default::default() }
    }

    #[test]
    fn a_friends_nickname_replaces_their_name() {
        let people = [friend("1", "Wren", Some("birdie")), friend("2", "Moss", None)];
        assert_eq!(friend_name(&people, &person("1", "Wren")), "birdie");
        assert_eq!(friend_name(&people, &person("2", "Moss")), "Moss");
        assert_eq!(friend_name(&people, &person("3", "Toma")), "Toma");
    }

    #[test]
    fn groups_keep_a_chosen_name_and_follow_nicknames_otherwise() {
        let mut group = crate::discord::parse_channel(&json!({ "id": "9", "type": 0 }), "").expect("a channel");
        group.recipients = vec![person("1", "Wren"), person("2", "Moss")];
        let (none, set) = ([], [friend("1", "Wren", Some("birdie"))]);
        group.name = "Wren, Moss".into();
        assert_eq!(dm_name(&set, &group, &none).as_deref(), Some("birdie, Moss"));
        group.name = "birdie, Moss".into();
        assert_eq!(dm_name(&none, &group, &set).as_deref(), Some("Wren, Moss"));
        group.name = "raid night".into();
        assert_eq!(dm_name(&set, &group, &none), None);
    }

    #[test]
    fn an_update_keeps_what_it_leaves_out() {
        let mut people = vec![friend("1", "Wren", Some("birdie"))];
        people[0].since = Some("2023".into());
        patch_relationship(&mut people, "1", &json!({ "id": "1", "type": 1, "user_ignored": true }));
        assert_eq!((people[0].nickname.as_deref(), people[0].since.as_deref(), people[0].ignored), (Some("birdie"), Some("2023"), true));
        patch_relationship(&mut people, "1", &json!({ "id": "1", "nickname": null }));
        assert_eq!(people[0].nickname, None);
        patch_relationship(&mut people, "1", &json!({ "id": "1", "type": 0 }));
        assert!(people.is_empty());
    }
}
