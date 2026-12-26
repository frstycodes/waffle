// The gate over an age-restricted channel: until you agree for its server (remembered per account), the channel
// shows a notice with Continue and Go Back instead of its messages. Accounts Discord has marked under 18 get a
// notice with no way through.
use std::collections::HashSet;

use gpui_kit::{AnyElement, Context, Window, prelude::*};

use crate::{
    Waffle,
    discord::Channel,
    icons::Glyph,
    mascot::Mood,
    menu::{Entry, item},
    part::Column,
    ui::{self},
};

const ASK_TITLE: &str = "Age-Restricted Channel";
const ASK_BODY: &str = "This channel contains adult content marked as age-restricted. Do you wish to proceed?";
// A channel whose server marked it as holding spoilers.
const SPOILER_FLAG: u64 = 1 << 21;
const SPOILER_TITLE: &str = "Spoiler Channel";
const SPOILER_BODY: &str = "This channel may contain spoilers. Do you wish to see the contents of this channel?";
const UNDERAGE_TITLE: &str = "Sorry, you're not old enough to view this age-restricted channel";
const UNDERAGE_BODY: &str = "You need to be 18 or older in order to view age-restricted channels on Discord.";

const SERVER_TITLE: &str = "Age-Restricted Server";
const SERVER_BODY: &str = "This server is limited to adults (18+) and may contain sensitive content.";
const SERVER_UNDERAGE_BODY: &str = "This server is limited to adults (18+) and may contain sensitive content. Your account is in the teen age group.";

pub(crate) fn is_spoiler(channel: &Channel) -> bool {
    channel.props.flags & SPOILER_FLAG != 0
}

// The channel whose spoiler mark covers this one: its own, or the parent's.
fn spoiler_source<'a>(channel: &'a Channel, parent: Option<&'a Channel>) -> Option<&'a Channel> {
    Some(channel).filter(|c| is_spoiler(c)).or(parent.filter(|p| is_spoiler(p)))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Gate {
    Ask,
    Underage,
    Spoiler,
    // The whole server is for adults.
    Server,
    ServerUnderage,
}

// The servers this account agreed to open age-restricted channels in, and the spoiler channels it has opened.
#[derive(Default)]
pub(crate) struct AgeGate {
    account: String,
    agreed: HashSet<String>,
}

impl AgeGate {
    pub(crate) fn load(account: &str) -> Self {
        let agreed = file(account).and_then(|path| std::fs::read_to_string(path).ok()).map(|text| text.split_whitespace().map(str::to_owned).collect()).unwrap_or_default();
        Self { account: account.to_owned(), agreed }
    }

    pub(crate) fn agreed_in(&self, guild_id: &str) -> bool {
        self.agreed.contains(guild_id)
    }

    // `id` is a server's, or a spoiler channel's.
    fn agree(&mut self, id: &str) {
        if self.agreed.insert(id.to_owned()) {
            self.save();
        }
    }

    fn save(&self) {
        let Some(path) = file(&self.account) else { return };
        let text = self.agreed.iter().map(String::as_str).collect::<Vec<_>>().join("\n");
        crate::store::io(move || drop(crate::store::write_atomic(&path, text.as_bytes())));
    }
}

fn file(account: &str) -> Option<std::path::PathBuf> {
    crate::store::valid_id(account).then_some(())?;
    Some(crate::data_dir()?.join(format!("age-gate-{account}")))
}

// `nsfw_allowed` is the account's own answer from Discord: Some(false) is under 18.
// A thread or post is as restricted as its `parent`, whose marks its own payload leaves out.
pub(crate) fn gate_for(channel: &Channel, parent: Option<&Channel>, guild_id: Option<&str>, nsfw_allowed: Option<bool>, agreed: &HashSet<String>) -> Option<Gate> {
    let guild_id = guild_id?;
    let spoiler = spoiler_source(channel, parent).filter(|c| !agreed.contains(&c.id)).map(|_| Gate::Spoiler);
    if !channel.props.nsfw && !parent.is_some_and(|p| p.props.nsfw) {
        return spoiler;
    }
    if nsfw_allowed == Some(false) {
        return Some(Gate::Underage);
    }
    (!agreed.contains(guild_id)).then_some(Gate::Ask).or(spoiler)
}

// A server marked for adults asks before any of its channels do; agreeing covers its age-restricted channels too.
fn server_gate(guild_id: &str, nsfw_level: u8, nsfw_allowed: Option<bool>, agreed: &HashSet<String>) -> Option<Gate> {
    match (matches!(nsfw_level, 1 | 3), nsfw_allowed) {
        (false, _) => None,
        (true, Some(false)) => Some(Gate::ServerUnderage),
        (true, _) => (!agreed.contains(guild_id)).then_some(Gate::Server),
    }
}

impl Waffle {
    fn server_gate_in(&self, guild_id: Option<&str>) -> Option<Gate> {
        let guild = self.guilds.iter().find(|g| Some(g.id.as_str()) == guild_id)?;
        server_gate(&guild.id, guild.nsfw_level, self.my_account.nsfw_allowed, &self.age_gate.agreed)
    }

    pub(crate) fn age_gate_for(&self, channel: &Channel) -> Option<Gate> {
        let own = || gate_for(channel, self.thread_parent(channel).as_ref(), self.guild_id.as_deref(), self.my_account.nsfw_allowed, &self.age_gate.agreed);
        self.server_gate_in(self.guild_id.as_deref()).or_else(own)
    }

    // The same for a channel that isn't the one open.
    pub(crate) fn gated_in(&self, channel: &Channel, guild_id: Option<&str>) -> bool {
        self.server_gate_in(guild_id).is_some() || gate_for(channel, self.thread_parent(channel).as_ref(), guild_id, self.my_account.nsfw_allowed, &self.age_gate.agreed).is_some()
    }

    pub(crate) fn render_age_gate(&self, gate: Gate, channel: &Channel, cx: &mut Context<Self>) -> AnyElement {
        let (title, body) = match gate {
            Gate::Ask => (ASK_TITLE, ASK_BODY),
            Gate::Underage => (UNDERAGE_TITLE, UNDERAGE_BODY),
            Gate::Spoiler => (SPOILER_TITLE, SPOILER_BODY),
            Gate::Server => (SERVER_TITLE, SERVER_BODY),
            Gate::ServerUnderage => (SERVER_TITLE, SERVER_UNDERAGE_BODY),
        };
        let declined = channel.id.clone();
        let covers = spoiler_source(channel, self.thread_parent(channel).as_ref()).map(|c| c.id.clone());
        let nope = ui::Button::new("age-gate-nope").variant(ui::ButtonVariant::Secondary).child("Go Back").on_click(cx.listener(move |this, _, window, cx| this.decline_age_gate(&declined, window, cx)));
        let proceed = ui::Button::new("age-gate-continue").child("Continue").on_click(cx.listener(move |this, _, _, cx| this.accept_age_gate(gate, covers.clone(), cx)));
        let actions = ui::row().gap_3().child(nope).when(!matches!(gate, Gate::Underage | Gate::ServerUnderage), |r| r.child(proceed));
        ui::row().size_full().justify_center().child(ui::Empty::new("age-gate", Mood::Idle, title, body, cx).gap_3().child(actions)).into_any_element()
    }

    // `covers` is the channel whose spoiler mark asked.
    fn accept_age_gate(&mut self, gate: Gate, covers: Option<String>, cx: &mut Context<Self>) {
        let id = if gate == Gate::Spoiler { covers } else { self.guild_id.clone() };
        let Some(id) = id else { return };
        self.age_gate.agree(&id);
        self.redraw(Column::Main, cx);
        self.redraw(Column::Panel, cx);
    }

    /// "Re-hide Spoiler Channel" in the menu of one you opened.
    pub(crate) fn rehide_entry(&self, channel: &Channel) -> Option<Entry> {
        let id = channel.id.clone();
        let shown = channel.props.flags & SPOILER_FLAG != 0 && self.age_gate.agreed.contains(&id);
        let entry = item("Re-hide Spoiler Channel", move |this, _, cx| {
            this.age_gate.agreed.remove(&id);
            this.age_gate.save();
            this.redraw(Column::Main, cx);
        });
        shown.then(|| entry.icon(Glyph::EyeSlash).entry())
    }

    fn decline_age_gate(&mut self, channel_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.channel.as_ref().is_none_or(|c| c.id != channel_id) {
            return self.close_panel(cx);
        }
        if self.history.can_step_back() {
            return self.navigate(false, window, cx);
        }
        self.show_no_channel(self.guild_id.clone(), cx);
        cx.notify(); // lint-allow(global-notify): leaving the channel changes the sidebar's selection, the header and the main column
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channel(nsfw: bool) -> Channel {
        let channel: Channel = crate::discord::parse_channel(&serde_json::json!({ "id": "1", "name": "general", "type": 0, "nsfw": nsfw }), "1").expect("a text channel parses");
        channel
    }

    #[test]
    fn asks_once_per_server_for_age_restricted_channels() {
        let mut agreed = HashSet::new();
        assert_eq!(gate_for(&channel(true), None, Some("1"), None, &agreed), Some(Gate::Ask));
        assert_eq!(gate_for(&channel(true), None, Some("1"), Some(true), &agreed), Some(Gate::Ask));
        assert_eq!(gate_for(&channel(false), None, Some("1"), None, &agreed), None);
        assert_eq!(gate_for(&channel(true), None, None, None, &agreed), None);
        agreed.insert("1".to_owned());
        assert_eq!(gate_for(&channel(true), None, Some("1"), Some(true), &agreed), None);
        assert_eq!(gate_for(&channel(true), None, Some("2"), Some(true), &agreed), Some(Gate::Ask));
    }

    #[test]
    fn a_server_for_adults_asks_whatever_the_channel() {
        let mut agreed = HashSet::new();
        assert_eq!(server_gate("1", 0, None, &agreed), None);
        assert_eq!(server_gate("1", 2, Some(false), &agreed), None, "marked safe");
        assert_eq!(server_gate("1", 3, Some(true), &agreed), Some(Gate::Server));
        agreed.insert("1".to_owned());
        assert_eq!(server_gate("1", 1, Some(true), &agreed), None);
        assert_eq!(server_gate("1", 1, Some(false), &agreed), Some(Gate::ServerUnderage));
    }

    #[test]
    fn a_spoiler_channel_asks_for_itself() {
        let mut spoiler = channel(false);
        spoiler.props.flags = SPOILER_FLAG;
        let mut agreed = HashSet::from(["9".to_owned()]);
        assert_eq!(gate_for(&spoiler, None, Some("9"), None, &agreed), Some(Gate::Spoiler));
        agreed.insert(spoiler.id.clone());
        assert_eq!(gate_for(&spoiler, None, Some("9"), None, &agreed), None);
    }

    #[test]
    fn a_thread_is_gated_as_its_parent_is() {
        let mut agreed = HashSet::new();
        let mut thread = channel(false);
        thread.id = "2".into();
        assert_eq!(gate_for(&thread, Some(&channel(true)), Some("9"), None, &agreed), Some(Gate::Ask));
        assert_eq!(gate_for(&thread, Some(&channel(true)), Some("9"), Some(false), &agreed), Some(Gate::Underage));
        let mut spoiler = channel(false);
        spoiler.props.flags = SPOILER_FLAG;
        assert_eq!(gate_for(&thread, Some(&spoiler), Some("9"), None, &agreed), Some(Gate::Spoiler));
        agreed.insert(spoiler.id.clone());
        assert_eq!(gate_for(&thread, Some(&spoiler), Some("9"), None, &agreed), None, "opening the parent opens its threads");
    }

    #[test]
    fn under_18_never_gets_through() {
        let agreed = HashSet::from(["1".to_owned()]);
        assert_eq!(gate_for(&channel(true), None, Some("1"), Some(false), &agreed), Some(Gate::Underage));
    }
}
