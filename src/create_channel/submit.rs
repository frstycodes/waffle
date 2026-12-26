// Sending the Create Channel dialog: it stays open and busy until Discord answers, so a refusal is said in it
// with everything typed still there.
use gpui_kit::Context;

use super::{Creator, create_body};
use crate::{Waffle, server_settings::api::Call, discord::Method};

impl super::CreateChannel {
    pub(crate) fn is_under(&self, channel_id: &str) -> bool {
        self.parent.as_deref() == Some(channel_id)
    }
}

impl Waffle {
    pub(crate) fn submit_create_channel(&mut self, cx: &mut Context<Self>) {
        let name = self.dialog_input.read(cx).value().trim().to_owned();
        let me = self.my_id().to_owned();
        let Some(form) = self.create_channel.as_mut().filter(|f| !name.is_empty() && !f.busy) else { return };
        let Some(guild) = self.guilds.iter().find(|g| g.id == form.guild_id) else { return };
        let creator = Creator { id: &me, roles: &guild.my_roles, elevated: guild.permissions(&me) == u64::MAX };
        let body = create_body(&name, form.kind, form.private, form.parent.as_deref(), &guild.id, &form.picked, &creator);
        let call = Call::new(Method::POST, format!("/guilds/{}/channels", form.guild_id), Some(body));
        let session = form.session;
        (form.busy, form.error) = (true, None);
        self.redraw_overlays(cx);
        self.server_call(call, move |this, result, cx| {
            let Some(form) = this.create_channel.as_mut().filter(|f| f.session == session) else {
                if let Err(error) = result {
                    this.show_toast(error, cx);
                }
                return;
            };
            match result {
                Ok(_) => this.create_channel = None,
                Err(error) => (form.busy, form.error) = (false, Some(error.into())),
            }
            this.redraw_overlays(cx);
        }, cx);
    }
}
