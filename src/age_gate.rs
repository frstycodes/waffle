// The gate over an age-restricted channel: until you agree for its server (remembered per account), the channel
// shows a notice with Continue and Nope instead of its messages. Accounts Discord has marked under 18 get a
// notice with no way through.
use std::collections::HashSet;

use gpui_kit::{AnyElement, Context, Window, prelude::*};

use crate::{
    Waffle,
    discord::Channel,
    mascot::Mood,
    part::Column,
    ui::{self},
};

const ASK_TITLE: &str = "Age-Restricted Channel";
const ASK_BODY: &str = "This channel contains adult content marked as age-restricted. Do you wish to proceed?";
const UNDERAGE_TITLE: &str = "Sorry, you're not old enough to view this age-restricted channel";
const UNDERAGE_BODY: &str = "You need to be 18 or older in order to view age-restricted channels on Discord.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Gate {
    Ask,
    Underage,
}

// The servers this account agreed to open age-restricted channels in.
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

    fn agree(&mut self, guild_id: &str) {
        if !self.agreed.insert(guild_id.to_owned()) {
            return;
        }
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
pub(crate) fn gate_for(channel: &Channel, guild_id: Option<&str>, nsfw_allowed: Option<bool>, agreed: &HashSet<String>) -> Option<Gate> {
    let guild_id = guild_id.filter(|_| channel.props.nsfw)?;
    if nsfw_allowed == Some(false) {
        return Some(Gate::Underage);
    }
    (!agreed.contains(guild_id)).then_some(Gate::Ask)
}

impl Waffle {
    pub(crate) fn age_gate_for(&self, channel: &Channel) -> Option<Gate> {
        gate_for(channel, self.guild_id.as_deref(), self.my_account.nsfw_allowed, &self.age_gate.agreed)
    }

    pub(crate) fn render_age_gate(&self, gate: Gate, cx: &mut Context<Self>) -> AnyElement {
        let (title, body) = match gate {
            Gate::Ask => (ASK_TITLE, ASK_BODY),
            Gate::Underage => (UNDERAGE_TITLE, UNDERAGE_BODY),
        };
        let nope = ui::Button::new("age-gate-nope").variant(ui::ButtonVariant::Secondary).child("Nope").on_click(cx.listener(|this, _, window, cx| this.decline_age_gate(window, cx)));
        let proceed = ui::Button::new("age-gate-continue").child("Continue").on_click(cx.listener(|this, _, _, cx| this.accept_age_gate(cx)));
        let actions = ui::row().gap_3().child(nope).when(gate == Gate::Ask, |r| r.child(proceed));
        ui::row().size_full().justify_center().child(ui::Empty::new("age-gate", Mood::Idle, title, body, cx).gap_3().child(actions)).into_any_element()
    }

    fn accept_age_gate(&mut self, cx: &mut Context<Self>) {
        let Some(guild_id) = self.guild_id.clone() else { return };
        self.age_gate.agree(&guild_id);
        self.redraw(Column::Main, cx);
    }

    fn decline_age_gate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
        assert_eq!(gate_for(&channel(true), Some("1"), None, &agreed), Some(Gate::Ask));
        assert_eq!(gate_for(&channel(true), Some("1"), Some(true), &agreed), Some(Gate::Ask));
        assert_eq!(gate_for(&channel(false), Some("1"), None, &agreed), None);
        assert_eq!(gate_for(&channel(true), None, None, &agreed), None);
        agreed.insert("1".to_owned());
        assert_eq!(gate_for(&channel(true), Some("1"), Some(true), &agreed), None);
        assert_eq!(gate_for(&channel(true), Some("2"), Some(true), &agreed), Some(Gate::Ask));
    }

    #[test]
    fn under_18_never_gets_through() {
        let agreed = HashSet::from(["1".to_owned()]);
        assert_eq!(gate_for(&channel(true), Some("1"), Some(false), &agreed), Some(Gate::Underage));
    }
}
