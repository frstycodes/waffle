// Invites that aren't to a server: into a group DM, or to be someone's friend.
use gpui_kit::{App, Context, FontWeight, ParentElement, Styled, div};
use serde_json::Value;

use crate::{
    Waffle,
    discord::{Accepted, Channel, User, parse_dm, parse_user},
    palette,
    ui,
};

const GROUP_DM: u64 = 3;

#[derive(Clone, Debug)]
pub enum Personal {
    Group { from: User, group: Box<Channel>, members: Option<u64> },
    Friend(User),
}

pub fn parse(v: &Value) -> Option<Personal> {
    if v["guild"].is_object() || !v["inviter"].is_object() {
        return None;
    }
    let from = parse_user(&v["inviter"]);
    if !v["channel"].is_object() {
        return Some(Personal::Friend(from));
    }
    (v["channel"]["type"].as_u64() == Some(GROUP_DM)).then_some(())?;
    Some(Personal::Group { from, group: Box::new(parse_dm(&v["channel"], &Value::Null)?), members: v["approximate_member_count"].as_u64() })
}

impl Personal {
    pub fn accept_label(&self) -> &'static str {
        match self {
            Personal::Group { .. } => "Join Group",
            Personal::Friend(_) => "Add Friend",
        }
    }

    // The line above the name, the name, and the line under it.
    fn words(&self) -> (String, String, Option<String>) {
        match self {
            Personal::Group { from, group, members } => {
                let under = members.map(|n| if n == 1 { "1 Member".into() } else { format!("{} Members", crate::link_preview::grouped(n)) });
                match group.name.is_empty() {
                    true => ("You've been invited to join a group DM by".into(), from.name.clone(), under),
                    false => (format!("{} invited you to join", from.name), group.name.clone(), under),
                }
            }
            Personal::Friend(from) => ("Friend invite".into(), format!("{} invited you to chat", from.name), Some(format!("Accepting this invite will add {} as your friend on Discord.", from.name))),
        }
    }

    pub fn heading(&self, cx: &App) -> gpui_kit::Div {
        let (above, name, under) = self.words();
        let art = match self {
            Personal::Group { group, .. } if group.icon.is_some() => ui::Avatar::new(group.icon.clone().unwrap_or_default(), ui::AVATAR_XL),
            Personal::Group { from, .. } | Personal::Friend(from) => ui::Avatar::new(from.avatar.clone(), ui::AVATAR_XL),
        };
        ui::col()
            .pt_10()
            .px_7()
            .pb_7()
            .items_center()
            .text_center()
            .gap_1p5()
            .child(div().pb_2p5().child(art))
            .child(div().text_color(palette::muted(cx)).child(above))
            .child(div().text_size(ui::TEXT_LG).font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)).child(name))
            .children(under.map(|under| div().text_color(palette::muted(cx)).child(under)))
    }
}

impl Waffle {
    // An accepted invite: the server opens once it lands, a group opens now, a friend gets a word.
    pub(crate) fn invite_accepted(&mut self, accepted: Accepted, cx: &mut Context<Self>) {
        match accepted {
            Accepted::Server(guild_id) => {
                self.join.just_joined.insert(guild_id.clone());
                self.apply_invite_settings(&guild_id, cx);
                self.open_joined_guild(guild_id, cx);
            }
            Accepted::Group(group) => self.open_private_channel(*group, cx),
            Accepted::Friend => self.show_toast("Friend added", cx),
        }
    }

    // A DM or group Discord just handed us, wherever the window is now.
    pub(crate) fn open_private_channel(&mut self, group: Channel, cx: &mut Context<Self>) {
        self.upsert_dm(group.clone(), cx);
        let Some(group) = self.dms.iter().find(|d| d.id == group.id).cloned() else { return };
        let (this, main) = (cx.weak_entity(), self.main_window);
        // The main window's root is this view, so it can only be borrowed once this update ends.
        cx.defer(move |cx| {
            main.update(cx, |_, window, cx| {
                this.update(cx, |this, cx| {
                    this.guild_id = None;
                    this.open_channel(group, window, cx);
                })
            })
            .ok();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn tells_a_group_invite_from_a_friend_one() {
        let from = json!({ "id": "4", "username": "wren", "global_name": "Wren" });
        let friend = parse(&json!({ "type": 2, "code": "a", "inviter": from }));
        assert!(matches!(&friend, Some(Personal::Friend(u)) if u.name == "Wren"));
        let group = parse(&json!({ "type": 1, "code": "b", "inviter": from, "channel": { "id": "5", "type": 3, "name": "Tea" }, "approximate_member_count": 4 }));
        assert_eq!(group.as_ref().map(|g| g.words()), Some(("Wren invited you to join".into(), "Tea".into(), Some("4 Members".into()))));
        assert!(parse(&json!({ "type": 0, "guild": { "id": "9" }, "inviter": from })).is_none());
        assert!(parse(&json!({ "code": "b" })).is_none());
    }

    #[test]
    fn a_group_with_no_name_is_named_for_who_asked() {
        let from = json!({ "id": "4", "username": "wren" });
        let group = parse(&json!({ "inviter": from, "channel": { "id": "5", "type": 3, "name": null } })).expect("a group invite");
        assert_eq!(group.words().0, "You've been invited to join a group DM by");
    }
}
