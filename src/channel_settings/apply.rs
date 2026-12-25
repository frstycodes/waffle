// Permission changes that ask first and then go out at once, past the save bar: making a channel private or open,
// syncing it with its category, and taking a role or member off it. Everything else edited here stays unsent.
use super::*;
use crate::discord::VIEW_CHANNEL;

impl Waffle {
    pub(super) fn ask_private(&mut self, on: bool, cx: &mut Context<Self>) {
        let Some(channel) = self.settings_channel() else { return };
        let (name, raw_type) = (channel_label(channel), channel.raw_type);
        let (title, body, verb) = match on {
            true => ("Make this channel private?", format!("{name} will become private and visible to select members and roles."), "Make Private"),
            false => ("Make this channel open to everyone?", format!("Everyone in the server will be able to see {name}."), "Make Open"),
        };
        self.confirm(title, body, verb, move |this, _, cx| {
            let Some((everyone, mut next)) = this.channel_settings.as_ref().map(|v| (v.guild_id.clone(), v.base.overwrites.clone())) else { return };
            let me = this.my_id().to_owned();
            set_private(&mut next, &everyone, raw_type, on);
            // Closing the door from inside: whoever does it keeps their own way in.
            if this.overwrites_cost_me(&next, VIEW_CHANNEL | perm::MANAGE_ROLES) {
                set_tri(&mut next, &me, true, crate::overwrites::private_bits(raw_type) | perm::MANAGE_ROLES, ui::Tri::Allow);
            }
            this.apply_overwrites(next, cx);
        }, cx);
    }

    pub(super) fn ask_sync(&mut self, category: &Channel, cx: &mut Context<Self>) {
        let Some(channel) = self.settings_channel() else { return };
        let (body, next) = (format!("Would you like to sync {} permissions with {}?", channel.name, category.name), category.overwrites.clone());
        self.confirm("Sync permissions?", body, "Sync Permissions", move |this, _, cx| {
            if this.overwrites_cost_me(&next, VIEW_CHANNEL) {
                return this.alert("Pretty sure you don't want to do this", "This would take the channel away from you as well. Give the category to one of your roles, or yourself, before trying again.", cx);
            }
            this.apply_overwrites(next.clone(), cx);
        }, cx);
    }

    // One only added here, and never saved, goes without asking.
    pub(super) fn ask_remove_target(&mut self, id: String, who: &str, cx: &mut Context<Self>) {
        let Some(view) = self.channel_settings.as_ref() else { return };
        if !view.base.overwrites.iter().any(|o| o.id == id) {
            return self.edit_draft(cx, |d| d.overwrites.retain(|o| o.id != id));
        }
        let body = format!("Are you sure you want to delete {who} permissions? This action cannot be undone.");
        self.confirm_delete("Delete Permission Settings", body, "Delete", move |this, _, cx| {
            let Some(mut next) = this.channel_settings.as_ref().map(|v| v.base.overwrites.clone()) else { return };
            next.retain(|o| o.id != id);
            if this.overwrites_cost_me(&next, VIEW_CHANNEL) {
                return this.alert("Pretty sure you don't want to do this", "This would take the channel away from you as well. Add another of your roles, or yourself, before trying again.", cx);
            }
            this.apply_overwrites(next, cx);
        }, cx);
    }

    fn apply_overwrites(&mut self, next: Vec<Overwrite>, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        let Some(view) = self.channel_settings.as_mut().filter(|v| v.save != Save::Saving) else { return };
        view.save = Save::Saving;
        let (guild_id, id, session) = (view.guild_id.clone(), view.channel_id.clone(), view.session);
        let body = json!({ "permission_overwrites": next.iter().map(|o| json!({ "id": o.id, "type": u8::from(o.member), "allow": o.allow.to_string(), "deny": o.deny.to_string() })).collect::<Vec<_>>() });
        cx.notify(); // lint-allow(global-notify): the dialog is built by render_root, not by a column
        cx.spawn(async move |this, cx| {
            let answer = client.call(Method::PATCH, format!("/channels/{id}"), Some(body)).await;
            this.update(cx, |this, cx| {
                let error = match answer {
                    Ok(v) => {
                        if let Some(channel) = parse_channel(&v, &guild_id) {
                            this.on_event(Event::ChannelUpsert { guild_id, channel }, cx);
                        }
                        None
                    }
                    Err(error) => Some(error),
                };
                match this.channel_settings.as_mut().filter(|v| v.session == session) {
                    Some(view) => view.save = error.map_or(Save::Idle, Save::Failed),
                    None => _ = error.map(|error| this.show_toast(error, cx)),
                }
                cx.notify(); // lint-allow(global-notify): the dialog is built by render_root, not by a column
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): one request: ends when it returns
    }
}

fn channel_label(channel: &Channel) -> String {
    if matches!(channel.raw_type, 2 | 4 | 13) { channel.name.clone() } else { format!("#{}", channel.name) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_text_channels_wear_a_hash() {
        let named = |raw_type: u64| {
            let mut channel = crate::discord::parse_channel(&serde_json::json!({ "id": "c", "type": raw_type, "name": "lounge" }), "g").expect("a channel");
            channel.raw_type = raw_type as _;
            channel_label(&channel)
        };
        assert_eq!((named(0), named(2), named(4)), ("#lounge".to_owned(), "lounge".to_owned(), "lounge".to_owned()));
    }
}
