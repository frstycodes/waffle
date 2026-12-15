// Enable Community's channel step: which channel holds the rules and which gets Discord's announcements, each
// an existing text channel, nothing, or one Discord creates ("Create one for me").
use gpui_kit::{AnyElement, Context, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled};

use super::api;
use crate::{Waffle, discord::ChannelKind, ui};

// What a picker's id means to Discord's PATCH: nothing, a new channel ("1"), or a channel's id.
const NONE: &str = "null";
const CREATE: &str = "1";

// The two choices, as picker ids. Empty is untouched: rules default to a new channel, updates to nothing.
#[derive(Default)]
pub struct Enable {
    rules: String,
    updates: String,
}

impl Enable {
    fn rules(&self) -> &str {
        if self.rules.is_empty() { CREATE } else { &self.rules }
    }

    fn updates(&self) -> &str {
        if self.updates.is_empty() { NONE } else { &self.updates }
    }
}

fn channel_value(choice: &str) -> Option<&str> {
    (choice != NONE).then_some(choice)
}

impl Waffle {
    pub(super) fn ss_enable_community(&mut self, guild_id: &str, features: &[String], cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(enable) = self.server_settings.as_ref().map(|v| &v.lists.enable) else { return Vec::new() };
        let (rules, updates) = (enable.rules().to_owned(), enable.updates().to_owned());
        let mut options = vec![(NONE.to_owned(), "None".to_owned()), (CREATE.to_owned(), "Create one for me".to_owned())];
        options.extend(self.text_channels(guild_id, ChannelKind::Text));

        let rules_picker = self.ss_picker("enable-rules", &options, &rules, "None", |this, id, cx| this.set_enable(cx, |e| e.rules = id), cx);
        let updates_picker = self.ss_picker("enable-updates", &options, &updates, "None", |this, id, cx| this.set_enable(cx, |e| e.updates = id), cx);
        let rules_field = ui::Field::new("Rules or Guidelines Channel", cx).child(rules_picker).child(ui::FieldDescription::new("Optionally select a channel for your server rules or guidelines, or choose None.", None, cx));
        let updates_field = ui::Field::new("Community Updates Channel", cx)
            .child(updates_picker)
            .child(ui::FieldDescription::new("This is the channel where Discord will send relevant updates for Community admins and moderators. As some info might be sensitive, we recommend selecting a role-restricted channel.", None, cx));

        let (guild_id, features) = (guild_id.to_owned(), features.to_vec());
        let enable = ui::Button::new("ss-community-enable").child("Enable Community").on_click(cx.listener(move |this, _, _, cx| {
            let call = api::enable_community(&guild_id, &features, channel_value(&rules), channel_value(&updates));
            this.server_call(call, |this, r, cx| match r {
                Ok(body) => {
                    if let Some(view) = &mut this.server_settings {
                        view.info = crate::channel_settings::Load::Ready(super::view::Info::parse(&body));
                    }
                }
                Err(e) => this.show_toast(e, cx),
            }, cx);
        }));
        vec![
            ui::settings_group("Set up the basics", cx)
                .child(ui::Card::new(cx).id("ss-community-channels").p_4().gap_4().child(rules_field).child(updates_field))
                .child(ui::settings_caption("Tell us which channel has your server rules and which channel we should send announcements to!", cx))
                .into_any_element(),
            ui::row().items_stretch().justify_end().child(enable).into_any_element(),
        ]
    }

    fn set_enable(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Enable)) {
        if let Some(l) = self.lists() {
            change(&mut l.enable);
        }
        cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_wire_values() {
        let mut enable = Enable::default();
        assert_eq!((enable.rules(), enable.updates()), (CREATE, NONE));
        enable.updates = "42".into();
        assert_eq!(channel_value(enable.updates()), Some("42"));
        assert_eq!(channel_value(NONE), None);
    }
}
