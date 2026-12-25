// Duplicate Channel: a name for the copy, which keeps the original's permissions, user limit and bitrate.
use gpui_kit::{AppContext as _, Context, Entity, Focusable, IntoElement, ParentElement, Render, SharedString, Styled, Subscription, WeakEntity, Window, component::input::{Input, InputEvent, InputState}, div};
use serde_json::{Value, json};

use super::reshape;
use crate::{
    Waffle, admin_dialog,
    discord::{Channel, ChannelKind, Method},
    palette,
    server_settings::api::Call,
    ui,
};

pub(crate) struct DuplicateChannel {
    waffle: WeakEntity<Waffle>,
    guild_id: String,
    source: Channel,
    category: Option<String>,
    name: Entity<InputState>,
    busy: bool,
    error: Option<SharedString>,
    _subscription: Subscription,
}

// The copy's body: a private channel's overwrites must go with it, or the copy is open to everyone.
fn copy_body(name: &str, source: &Channel) -> Value {
    let overwrites: Vec<Value> = source.overwrites.iter().map(|o| json!({ "id": o.id, "type": u8::from(o.member), "allow": o.allow.to_string(), "deny": o.deny.to_string() })).collect();
    let mut body = json!({ "name": name, "type": source.raw_type, "permission_overwrites": overwrites, "nsfw": source.props.nsfw, "topic": source.topic, "rate_limit_per_user": source.props.slowmode });
    if let Some(parent) = &source.parent_id {
        body["parent_id"] = json!(parent);
    }
    if source.kind == ChannelKind::Voice {
        body["bitrate"] = json!(source.props.bitrate);
        body["user_limit"] = json!(source.props.user_limit);
        body["rtc_region"] = json!(source.props.rtc_region);
        body["video_quality_mode"] = json!(if source.props.video_full { 2 } else { 1 });
    }
    body
}

impl DuplicateChannel {
    fn create(&mut self, cx: &mut Context<Self>) {
        let name = self.name.read(cx).value().trim().to_owned();
        if name.is_empty() || self.busy {
            return;
        }
        (self.busy, self.error) = (true, None);
        let call = Call::new(Method::POST, format!("/guilds/{}/channels", self.guild_id), Some(copy_body(&name, &self.source)));
        let view = cx.weak_entity();
        self.waffle
            .update(cx, |this, cx| {
                this.server_call(call, move |this, result, cx| match result {
                    Ok(_) if view.upgrade().is_some() => this.close_admin_dialog(cx),
                    Ok(_) => {}
                    Err(error) => admin_dialog::refused(&view, error, |v, error| (v.busy, v.error) = (false, Some(error)), this, cx),
                }, cx);
            })
            .ok();
        cx.notify();
    }
}

impl Render for DuplicateChannel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("DuplicateChannel");
        let empty = self.name.read(cx).value().trim().is_empty();
        let focus = self.name.read(cx).focus_handle(cx);
        let input = ui::Input::new("duplicate-channel-name", Input::new(&self.name).appearance(false), &focus);
        let under = self.category.as_ref().map(|c| format!("in {c}")).unwrap_or_default();
        ui::col()
            .gap_4()
            .child(admin_dialog::head("Duplicate Channel", under, cx))
            .child(div().line_height(ui::LINE_SM).text_color(palette::text(cx)).child(format!("A new channel will be created with the same permissions, user limit and bitrate as {}.", self.source.name)))
            .child(ui::Field::new("Channel Name", cx).child(input))
            .children(self.error.clone().map(|e| ui::FieldError::new(e, cx)))
            .child(admin_dialog::actions(&self.waffle, "Create Channel", ui::ButtonVariant::Default, !empty, self.busy.then_some("Creating"), |v: &mut Self, _, cx| v.create(cx), cx))
    }
}

impl Waffle {
    pub(crate) fn open_duplicate_channel(&mut self, guild_id: String, source: Channel, window: &mut Window, cx: &mut Context<Self>) {
        let category = source.parent_id.as_ref().and_then(|p| self.guilds.iter().find(|g| g.id == guild_id)?.channels.iter().find(|c| &c.id == p)).map(|c| c.name.clone());
        let waffle = cx.weak_entity();
        let view = cx.new(|cx| {
            let name = cx.new(|cx| InputState::new(window, cx).default_value(source.name.clone()));
            let kind = source.raw_type;
            let subscription = cx.subscribe_in(&name, window, move |this: &mut DuplicateChannel, name, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => this.create(cx),
                _ => {
                    name.update(cx, |state, cx| reshape(state, kind.into(), window, cx));
                    cx.notify(); // lint-allow(global-notify): notifies the dialog's own entity, not Waffle
                }
            });
            name.update(cx, |state, cx| state.focus(window, cx));
            DuplicateChannel { waffle, guild_id, source, category, name, busy: false, error: None, _subscription: subscription }
        });
        self.open_admin_dialog(view, ui::DIALOG_SM, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discord::parse_channel;

    #[test]
    fn a_private_voice_channel_stays_private_when_copied() {
        let source = parse_channel(&json!({ "id": "5", "type": 2, "name": "Staff", "parent_id": "c", "bitrate": 96000, "user_limit": 4, "rtc_region": "tokyo", "video_quality_mode": 2, "permission_overwrites": [{ "id": "g", "type": 0, "allow": "0", "deny": "1024" }] }), "g").unwrap();
        let body = copy_body("Staff 2", &source);
        assert_eq!(body["permission_overwrites"], json!([{ "id": "g", "type": 0, "allow": "0", "deny": "1024" }]));
        assert_eq!((body["parent_id"].as_str(), body["bitrate"].as_u64(), body["user_limit"].as_u64()), (Some("c"), Some(96000), Some(4)));
        assert_eq!((body["rtc_region"].as_str(), body["video_quality_mode"].as_u64()), (Some("tokyo"), Some(2)));
    }

    #[test]
    fn a_text_copy_has_no_voice_fields() {
        let source = parse_channel(&json!({ "id": "5", "type": 0, "name": "general" }), "g").unwrap();
        assert!(copy_body("general-2", &source).get("bitrate").is_none());
    }
}
