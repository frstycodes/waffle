// The servers and DMs offered at the end of the setup: the ones you open most, by Discord's own count.
use std::collections::HashMap;

use base64::{Engine, engine::general_purpose::STANDARD};
use gpui_kit::SharedString;

use crate::{
    Waffle,
    discord::Channel,
    recent_commands::{Field, Usage, fields, item_usage},
};

// FrecencyUserSettings `guild_and_channel_frecency`: `{ 1: map<fixed64 id, FrecencyItem> }`, one entry a server, a
// server's channel or a DM (as Discord counts them).
const GUILD_AND_CHANNEL_FRECENCY: u64 = 12;
const DAY_MS: u64 = 86_400_000;

#[derive(Clone)]
pub(super) enum Kind {
    Server { icon: Option<String> },
    Dm(Box<Channel>),
}

#[derive(Clone)]
pub(super) struct Place {
    pub id: String,
    pub name: SharedString,
    pub mentions: u32,
    pub kind: Kind,
}

// Ids by how often and how lately you opened them, most first; empty when `settings` can't be read.
pub fn frequent(settings: &str, now: u64) -> Vec<String> {
    let usage = STANDARD.decode(settings).ok().and_then(|proto| usage(&proto)).unwrap_or_default();
    let mut ranked: Vec<(f64, String)> = usage.into_iter().map(|(id, usage)| (score(&usage, now), id)).filter(|(score, _)| *score > 0.).collect();
    ranked.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    ranked.into_iter().map(|(_, id)| id).collect()
}

fn usage(proto: &[u8]) -> Option<HashMap<String, Usage>> {
    let mut found = HashMap::new();
    for (field, value) in fields(proto)? {
        let (GUILD_AND_CHANNEL_FRECENCY, Field::Bytes(map)) = (field, value) else { continue };
        for (field, value) in fields(map)? {
            let (1, Field::Bytes(entry)) = (field, value) else { continue };
            let (mut id, mut usage) = (None, Usage::default());
            for (field, value) in fields(entry)? {
                match (field, value) {
                    (1, Field::Fixed(bytes)) => id = bytes.try_into().ok().map(u64::from_le_bytes),
                    (2, Field::Bytes(item)) => usage = item_usage(item)?,
                    _ => {}
                }
            }
            if let Some(id) = id {
                found.insert(id.to_string(), usage);
            }
        }
    }
    Some(found)
}

// Discord's weights for this list, by whole days since a visit, and its frecency: ceil(visits × weight / samples).
fn score(usage: &Usage, now: u64) -> f64 {
    let weight = |days: u64| match days {
        0 => 100.,
        1 => 70.,
        2..=3 => 50.,
        4..=6 => 30.,
        _ => 10.,
    };
    let recent = &usage.recent_uses;
    if recent.is_empty() {
        return 0.;
    }
    let total: f64 = recent.iter().map(|&at| weight(now.saturating_sub(at) / DAY_MS)).sum();
    (f64::from(usage.total_uses) * total / recent.len() as f64).ceil()
}

// The most used first; then, for an account Discord hasn't counted yet, the newest DMs and the first servers by turns.
fn order(frequent: &[String], servers: &[String], dms: &[String], most: usize) -> Vec<String> {
    let longest = servers.len().max(dms.len());
    let turns = (0..longest).flat_map(|i| [dms.get(i), servers.get(i)]).flatten();
    let mut picked: Vec<String> = Vec::new();
    for id in frequent.iter().filter(|id| servers.contains(id) || dms.contains(id)).chain(turns) {
        if picked.len() == most {
            break;
        }
        if !picked.contains(id) {
            picked.push(id.clone());
        }
    }
    picked
}

impl Waffle {
    pub(super) fn usual_places(&self, frequent: &[String], most: usize) -> Vec<Place> {
        let in_folders = self.folders.iter().flat_map(|folder| &folder.guild_ids).filter(|id| self.guilds.iter().any(|guild| guild.id == **id));
        let loose = self.guilds.iter().map(|guild| &guild.id).filter(|id| !self.folders.iter().any(|folder| folder.guild_ids.contains(id)));
        let servers: Vec<String> = in_folders.chain(loose).cloned().collect();
        let hidden = |dm: &Channel| dm.recipient.as_ref().is_some_and(|user| self.hidden_author(&user.id).is_some());
        let dms: Vec<String> = self.dms.iter().filter(|dm| !hidden(dm)).map(|dm| dm.id.clone()).collect();
        order(frequent, &servers, &dms, most).into_iter().filter_map(|id| self.usual_place(id)).collect()
    }

    fn usual_place(&self, id: String) -> Option<Place> {
        if let Some(guild) = self.guilds.iter().find(|guild| guild.id == id) {
            let (_, mentions) = self.guild_badge(guild);
            return Some(Place { id, name: guild.name.clone().into(), mentions, kind: Kind::Server { icon: guild.icon.as_ref().map(|url| url.replace("size=96", "size=256")) } });
        }
        let dm = self.dms.iter().find(|dm| dm.id == id)?;
        let name = dm.recipient.as_ref().map_or(&dm.name, |user| &user.name);
        Some(Place { mentions: self.mention_count(&id), id, name: name.clone().into(), kind: Kind::Dm(Box::new(dm.clone())) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes_field(number: u8, bytes: &[u8]) -> Vec<u8> {
        [&[number << 3 | 2, bytes.len() as u8], bytes].concat()
    }

    fn entry(id: u64, visits: u8, at: u8) -> Vec<u8> {
        let key = [&[1 << 3 | 1], id.to_le_bytes().as_slice()].concat();
        let item = [vec![1 << 3, visits], bytes_field(2, &[at])].concat();
        bytes_field(1, &[key, bytes_field(2, &item)].concat())
    }

    #[test]
    fn the_most_visited_comes_first() {
        let list = [entry(11, 3, 5), entry(22, 9, 5), entry(33, 1, 5)].concat();
        let settings = STANDARD.encode([bytes_field(6, &[8, 1]), bytes_field(12, &list)].concat());
        assert_eq!(frequent(&settings, 10), ["22", "11", "33"]);
        assert!(frequent("not base64", 10).is_empty());
    }

    #[test]
    fn a_visit_counts_for_less_as_it_ages() {
        let visit = Usage { total_uses: 1, recent_uses: vec![1] };
        assert_eq!([0, 1, 3, 6, 40].map(|days| score(&visit, 1 + days * DAY_MS)), [100., 70., 50., 30., 10.]);
    }

    #[test]
    fn without_a_count_dms_and_servers_take_turns() {
        let ids = |ids: &[&str]| ids.iter().map(|id| id.to_string()).collect::<Vec<_>>();
        let (servers, dms) = (ids(&["s1", "s2", "s3"]), ids(&["d1"]));
        assert_eq!(order(&[], &servers, &dms, 5), ["d1", "s1", "s2", "s3"]);
        assert_eq!(order(&ids(&["gone", "s3"]), &servers, &dms, 3), ["s3", "d1", "s1"]);
        assert!(order(&[], &[], &[], 5).is_empty());
    }
}
