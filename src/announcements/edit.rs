// A followed channel's own name and where its posts land, both kept on the follow's webhook.
use gpui_kit::{AppContext as _, Context, Entity, Focusable, IntoElement, ParentElement, Render, SharedString, Styled, WeakEntity, Window, component::input::{Input, InputEvent, InputState}};
use serde_json::{Value, json};

use super::Followed;
use crate::{
    Waffle, admin_dialog,
    channel_settings::Load,
    discord::{ChannelKind, Method},
    server_settings::api::Call,
    ui,
};

const NAME_LIMIT: usize = 80;

// What changed, or None when nothing did or the name is empty.
fn change(before: &Followed, name: &str, channel_id: &str) -> Option<Value> {
    let name = name.trim();
    let mut body = json!({});
    if name != before.name {
        body["name"] = json!(name);
    }
    if channel_id != before.channel_id {
        body["channel_id"] = json!(channel_id);
    }
    (!name.is_empty() && body.as_object().is_some_and(|b| !b.is_empty())).then_some(body)
}

struct EditFollowed {
    waffle: WeakEntity<Waffle>,
    guild_id: String,
    before: Followed,
    name: Entity<InputState>,
    channel_id: String,
    channels: Vec<(String, String)>,
    choosing: bool,
    busy: bool,
    error: Option<SharedString>,
}

impl EditFollowed {
    fn save(&mut self, cx: &mut Context<Self>) {
        let Some(body) = change(&self.before, &self.name.read(cx).value(), &self.channel_id) else { return };
        (self.busy, self.error) = (true, None);
        cx.notify();
        let call = Call::new(Method::PATCH, format!("/webhooks/{}", self.before.id), Some(body.clone()));
        let (view, guild_id, id) = (cx.weak_entity(), self.guild_id.clone(), self.before.id.clone());
        self.waffle
            .update(cx, |this, cx| {
                this.server_call(call, move |this, result, cx| match result {
                    Ok(_) => {
                        if let Some(Load::Ready(list)) = this.announcements.followed.get_mut(&guild_id)
                            && let Some(followed) = list.iter_mut().find(|f| f.id == id)
                        {
                            followed.name = body["name"].as_str().map_or_else(|| followed.name.clone(), str::to_owned);
                            followed.channel_id = body["channel_id"].as_str().map_or_else(|| followed.channel_id.clone(), str::to_owned);
                        }
                        if view.upgrade().is_some() {
                            this.close_admin_dialog(cx);
                        }
                        cx.notify(); // lint-allow(global-notify): the Integrations page is drawn outside the columns, by the settings window
                    }
                    Err(error) => admin_dialog::refused(&view, error, |form, error| (form.busy, form.error) = (false, Some(error)), this, cx),
                }, cx);
            })
            .ok();
    }
}

impl Render for EditFollowed {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("EditFollowed");
        let focus = self.name.read(cx).focus_handle(cx);
        let about = format!("#{} from {}", self.before.source_channel, self.before.source_guild);
        let name = ui::Field::new("Announcement Name", cx).child(ui::Input::new("followed-name", Input::new(&self.name).appearance(false), &focus));
        let select = admin_dialog::select("followed-channel", &self.channels, &self.channel_id, "Pick a channel", self.choosing, |v: &mut Self, open| v.choosing = open, |v, id, _| v.channel_id = id, cx);
        let ready = change(&self.before, &self.name.read(cx).value(), &self.channel_id).is_some();
        ui::col()
            .gap_4()
            .child(admin_dialog::head("Edit followed channel", about, cx))
            .child(name)
            .child(ui::Field::new("Posting to", cx).child(select))
            .children(self.error.clone().map(|e| ui::FieldError::new(e, cx)))
            .child(admin_dialog::actions(&self.waffle, "Save", ui::ButtonVariant::Default, ready, self.busy.then_some("Saving"), |v: &mut Self, _, cx| v.save(cx), cx))
    }
}

impl Waffle {
    pub(crate) fn edit_followed(&mut self, guild_id: &str, followed: &Followed, window: &mut Window, cx: &mut Context<Self>) {
        let (waffle, channels) = (cx.weak_entity(), self.text_channels(guild_id, ChannelKind::Text));
        let (before, guild_id) = (followed.clone(), guild_id.to_owned());
        let name = cx.new(|cx| InputState::new(window, cx).default_value(before.name.clone()).validate(|text, _| text.chars().count() <= NAME_LIMIT));
        let view = cx.new(|cx| {
            cx.subscribe(&name, |view: &mut EditFollowed, _, event: &InputEvent, cx| match event {
                InputEvent::PressEnter { .. } => view.save(cx),
                InputEvent::Change => cx.notify(), // lint-allow(global-notify): notifies the dialog's own entity, not Waffle
                _ => {}
            })
            .detach(); // lint-allow(detached-task): the subscription ends with the input entity it watches
            EditFollowed { waffle, guild_id, channel_id: before.channel_id.clone(), before, name, channels, choosing: false, busy: false, error: None }
        });
        self.open_admin_dialog(view, ui::DIALOG_SM, cx);
    }

    /// The first followed channel's dialog, for the demo scene.
    #[cfg(debug_assertions)]
    pub(crate) fn demo_edit_followed(&mut self, guild_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Load::Ready(list)) = self.announcements.followed.get(guild_id) else { return };
        if let Some(followed) = list.first().cloned() {
            self.edit_followed(guild_id, &followed, window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_changed_is_sent() {
        let before = Followed { id: "1".into(), name: "Bevy".into(), channel_id: "7".into(), source_guild: "Bevy".into(), source_icon: None, source_channel: "news".into() };
        assert_eq!(change(&before, "Bevy ", "7"), None);
        assert_eq!(change(&before, "  ", "8"), None, "a webhook needs a name");
        assert_eq!(change(&before, "Engine news", "7"), Some(json!({ "name": "Engine news" })));
        assert_eq!(change(&before, "Bevy", "8"), Some(json!({ "channel_id": "8" })));
    }
}
