//! Who `<@id>` is when nothing loaded says: someone who never spoke here, or left. The server's members are asked
//! first, then the account itself; until an answer comes the mention reads @unknown-user.
use std::{collections::HashSet, time::Duration};

use gpui_kit::{Context, Pixels, Point};

use crate::{
    RightPanel, Waffle,
    discord::{Message, Method, parse_user},
    members::Members,
};

// How long a server gets to answer before the account is asked for by itself.
const SERVER_ANSWERS_IN: Duration = Duration::from_secs(3);
// Accounts asked for one by one at a time; a message that names more keeps the rest unnamed.
const MOST: usize = 10;

fn mentioned<'a>(text: &'a str, ids: &mut Vec<&'a str>) {
    for (at, _) in text.match_indices("<@") {
        let rest = &text[at + 2..];
        let Some((id, _)) = rest.strip_prefix('!').unwrap_or(rest).split_once('>') else { continue };
        if !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) && !ids.contains(&id) {
            ids.push(id);
        }
    }
}

// The people `messages` name in their text and embeds, in order.
fn named(messages: &[Message]) -> Vec<&str> {
    let mut ids = Vec::new();
    for m in messages {
        mentioned(&m.content, &mut ids);
        for embed in &m.embeds {
            embed.description.iter().for_each(|text| mentioned(text, &mut ids));
            embed.fields.iter().for_each(|(_, text, _)| mentioned(text, &mut ids));
        }
    }
    ids
}

impl Waffle {
    pub(crate) fn look_up_mentions(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        let pane = if let RightPanel::Thread(pane) = &self.right_panel { Some(&pane.thread.id) } else { None };
        let feeds = self.channel.iter().map(|c| &c.id).chain(pane).filter_map(|id| self.feeds.get(id));
        let guild_id = self.guild_id.clone();
        let store = self.members.read(cx);
        let members = guild_id.as_ref().and_then(|g| store.by_guild.get(g));
        let mut unknown: Vec<String> = Vec::new();
        for feed in feeds {
            let ids = named(&feed.messages);
            if ids.is_empty() {
                continue;
            }
            let known: HashSet<&str> = feed.messages.iter().flat_map(|m| std::iter::once(&m.author).chain(&m.mentions)).chain(self.me.iter()).map(|u| u.id.as_str()).collect();
            let new = |id: &&str| !known.contains(id) && !store.strangers.contains_key(*id) && !members.is_some_and(|m| m.contains_key(*id));
            unknown.extend(ids.into_iter().filter(new).map(str::to_owned));
        }
        unknown.sort_unstable();
        unknown.dedup();
        unknown.truncate(MOST);
        if unknown.is_empty() {
            return;
        }
        self.members.update(cx, |m, _| m.strangers.extend(unknown.iter().map(|id| (id.clone(), None))));
        if let Some(guild_id) = &guild_id {
            client.request_members(guild_id, unknown.clone());
        }
        cx.spawn(async move |this, cx| {
            if guild_id.is_some() {
                cx.background_executor().timer(SERVER_ANSWERS_IN).await;
            }
            for id in unknown {
                let Ok(answered) = this.update(cx, |this, cx| guild_id.as_ref().and_then(|g| this.members.read(cx).by_guild.get(g)).is_some_and(|m| m.contains_key(&id))) else { return };
                if answered {
                    continue;
                }
                let Ok(user) = client.call(Method::GET, format!("/users/{id}"), None).await else { continue };
                let name = parse_user(&user).name;
                this.update(cx, |this, cx| Members::write(&this.members, cx, |m| m.strangers.insert(id, Some(name)))).ok();
            }
        })
        // lint-allow(detached-task): ends after its few lookups, and holds only a WeakEntity
        .detach();
    }

    // The profile of someone only a mention names: their account is asked for first, and nothing opens once you've
    // gone elsewhere.
    pub(crate) fn open_unknown_profile(&mut self, id: String, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        let here = self.channel.as_ref().map(|c| c.id.clone());
        cx.spawn(async move |this, cx| {
            let found = client.call(Method::GET, format!("/users/{id}"), None).await;
            this.update(cx, |this, cx| {
                if this.channel.as_ref().map(|c| &c.id) != here.as_ref() {
                    return;
                }
                match found {
                    Ok(user) => this.open_profile(parse_user(&user), at, cx),
                    Err(error) => this.show_failure(error, cx),
                }
            })
            .ok();
        })
        // lint-allow(detached-task): one request, then it ends; it holds only a WeakEntity
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discord::Embed;

    #[test]
    fn finds_the_people_a_message_names() {
        let embed = Embed { description: Some("by <@3>".into()), ..Default::default() };
        let m = Message { content: "<@1> <@!2> <@&9> <#8> <@1> <@x> <@".into(), embeds: vec![embed], ..Default::default() };
        assert_eq!(named(&[m]), ["1", "2", "3"]);
    }
}
