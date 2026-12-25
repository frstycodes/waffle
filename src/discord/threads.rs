// Threads as the gateway tells of them: who joined and left, our own settings in each, and the lists it syncs.
use super::*;

/// One person's membership of a thread. Our own carries our mute and notification level; a field Discord left
/// out of an update is None.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ThreadMembership {
    pub thread_id: String,
    // Absent on the entries a sync sends, which are all ours.
    pub user_id: Option<String>,
    pub muted: Option<bool>,
    pub mute_end: Option<String>,
    pub flags: Option<u64>,
    pub joined_at: Option<i64>,
}

impl ThreadMembership {
    // `thread_id` for entries that name only their person (THREAD_MEMBERS_UPDATE).
    fn parse(d: &Value, thread_id: Option<&str>) -> Option<Self> {
        Some(Self {
            thread_id: d["id"].as_str().or(thread_id)?.to_owned(),
            user_id: d["user_id"].as_str().map(str::to_owned),
            muted: d["muted"].as_bool(),
            mute_end: d["mute_config"]["end_time"].as_str().map(str::to_owned),
            flags: d["flags"].as_u64(),
            joined_at: iso_ms(&d["join_timestamp"]),
        })
    }
}

/// THREAD_MEMBERS_UPDATE: who came and went.
#[derive(Clone, Debug, Default)]
pub struct ThreadMembersChange {
    pub guild_id: String,
    pub thread_id: String,
    pub joined: Vec<ThreadMembership>,
    // Those of `joined` Discord sent whole.
    pub people: Vec<Member>,
    pub left: Vec<String>,
    // A few member ids for the faces beside the thread, when sent.
    pub preview: Option<Vec<String>>,
    pub count: Option<u32>,
}

/// THREAD_LIST_SYNC: the active threads of `channel_ids`, or of the whole server when that is None.
#[derive(Clone, Debug, Default)]
pub struct ThreadSync {
    pub guild_id: String,
    pub channel_ids: Option<Vec<String>>,
    pub threads: Vec<Channel>,
    pub ours: Vec<ThreadMembership>,
}

impl Client {
    /// A change to a thread, whose refusals the app words itself by their code.
    pub async fn thread_call(&self, method: Method, path: String, body: Option<Value>) -> Result<Value, ApiError> {
        let (status, body) = self.call_raw(method, path, body).await?;
        match status {
            200..=299 => Ok(body),
            _ => Err(ApiError { status, code: body["code"].as_u64(), text: error_text(status, &body) }),
        }
    }
}

pub(super) fn thread_event(kind: &str, d: &Value) -> Option<Event> {
    match kind {
        "THREAD_MEMBER_UPDATE" => ThreadMembership::parse(d, None).map(Event::ThreadMember),
        "THREAD_MEMBERS_UPDATE" => {
            let (guild_id, thread_id) = (d["guild_id"].as_str()?.to_owned(), d["id"].as_str()?.to_owned());
            let added = || d["added_members"].as_array().into_iter().flatten();
            Some(Event::ThreadMembers(Box::new(ThreadMembersChange {
                joined: added().filter_map(|m| ThreadMembership::parse(&json!({ "user_id": m["user_id"], "muted": m["muted"], "mute_config": m["mute_config"], "flags": m["flags"], "join_timestamp": m["join_timestamp"] }), Some(&thread_id))).collect(),
                people: added().filter_map(|m| thread_person(m, &guild_id)).collect(),
                left: strings(&d["removed_member_ids"]),
                preview: d["member_ids_preview"].is_array().then(|| strings(&d["member_ids_preview"])),
                count: d["member_count"].as_u64().map(|n| n as u32),
                guild_id,
                thread_id,
            })))
        }
        "THREAD_MEMBER_LIST_UPDATE" => {
            let guild_id = d["guild_id"].as_str()?.to_owned();
            let members = d["members"].as_array().into_iter().flatten().filter_map(|m| thread_person(m, &guild_id)).collect();
            Some(Event::ThreadMemberList { thread_id: d["thread_id"].as_str()?.to_owned(), members, guild_id })
        }
        "THREAD_LIST_SYNC" => {
            let guild_id = d["guild_id"].as_str()?.to_owned();
            Some(Event::ThreadSync(Box::new(ThreadSync {
                channel_ids: d["channel_ids"].is_array().then(|| strings(&d["channel_ids"])),
                threads: d["threads"].as_array().into_iter().flatten().filter_map(|t| parse_channel(t, &guild_id)).collect(),
                ours: d["members"].as_array().into_iter().flatten().filter_map(|m| ThreadMembership::parse(m, None)).collect(),
                guild_id,
            })))
        }
        _ => None,
    }
}

fn thread_person(m: &Value, guild_id: &str) -> Option<Member> {
    let member = &m["member"];
    member["user"].is_object().then(|| Member {
        user: parse_member_user(member, &member["user"], Some(guild_id)),
        roles: strings(&member["roles"]),
        presence: parse_presence(&m["presence"]),
        boosting_since: member["premium_since"].as_str().map(str::to_owned),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_thread_s_joiners_carry_their_settings() {
        let d = json!({
            "id": "t", "guild_id": "g", "member_count": 2, "removed_member_ids": ["9"], "member_ids_preview": ["7"],
            "added_members": [{ "id": "t", "user_id": "7", "flags": 2, "muted": true, "mute_config": { "end_time": "2030-01-01T00:00:00+00:00" }, "join_timestamp": "1970-01-01T00:00:01+00:00", "member": { "user": { "id": "7", "username": "wren" }, "roles": ["r"] } }],
        });
        let Some(Event::ThreadMembers(change)) = thread_event("THREAD_MEMBERS_UPDATE", &d) else { panic!("a members change") };
        assert_eq!((change.thread_id.as_str(), change.left.as_slice()), ("t", ["9".to_owned()].as_slice()));
        assert_eq!((change.joined[0].joined_at, change.joined[0].muted, change.joined[0].flags), (Some(1000), Some(true), Some(2)));
        assert_eq!(change.people[0].roles, ["r"]);
        assert_eq!(change.preview.as_deref(), Some(["7".to_owned()].as_slice()));
    }

    #[test]
    fn a_sync_says_which_channels_it_covers() {
        let d = json!({ "guild_id": "g", "channel_ids": ["c"], "threads": [{ "id": "t", "type": 11, "parent_id": "c" }], "members": [{ "id": "t", "user_id": "7", "flags": 1 }] });
        let Some(Event::ThreadSync(sync)) = thread_event("THREAD_LIST_SYNC", &d) else { panic!("a sync") };
        assert_eq!((sync.channel_ids.as_deref(), sync.threads.len(), sync.ours.len()), (Some(["c".to_owned()].as_slice()), 1, 1));
        let Some(Event::ThreadSync(all)) = thread_event("THREAD_LIST_SYNC", &json!({ "guild_id": "g", "threads": [] })) else { panic!("a sync") };
        assert_eq!(all.channel_ids, None);
    }
}
