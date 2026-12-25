// Looking around a public server before joining it. Discord gives this session the server's channels to read; leaving
// for anywhere else gives them back, and so does a new session.
use gpui_kit::{Context, Window, prelude::*};
use serde_json::json;

use super::refusal;
use crate::{Waffle, discord::Method, ui};

impl Waffle {
    /// Opens a server you may not be in yet, to read.
    pub(crate) fn preview_guild(&mut self, id: String, cx: &mut Context<Self>) {
        if self.guilds.iter().any(|g| g.id == id) {
            return self.open_joined_guild(id, cx);
        }
        let Some(client) = self.client.clone() else { return };
        self.stop_preview(cx);
        self.join.previewing = Some(id.clone());
        let session = self.gateway_session.clone();
        cx.spawn(async move |this, cx| {
            let answer = client.preview_guild(&id, &session).await;
            this.update(cx, |this, cx| {
                // Gone elsewhere since.
                if this.join.previewing.as_ref() != Some(&id) {
                    return;
                }
                match answer {
                    Ok(_) => this.open_joined_guild(id, cx),
                    Err(error) => {
                        this.join.previewing = None;
                        this.show_failure(refusal::line(&error), cx);
                    }
                }
            })
            .ok();
        })
        // lint-allow(detached-task): ends when its one request answers, and holds only a WeakEntity
        .detach();
    }

    /// Whether `guild_id` is a server you're only looking around in.
    pub(crate) fn previewing(&self, guild_id: Option<&String>) -> bool {
        guild_id.is_some_and(|id| self.guilds.iter().any(|g| &g.id == id && g.previewing))
    }

    /// Joins the server you're looking around in.
    pub(crate) fn join_previewed(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.join.previewing.clone().filter(|_| !self.join.joining_previewed) else { return };
        let Some(client) = self.client.clone() else { return };
        self.join.joining_previewed = true;
        cx.spawn(async move |this, cx| {
            let answer = client.join_guild(&id).await;
            this.update(cx, |this, cx| {
                this.join.joining_previewed = false;
                match answer {
                    Ok(_) => this.previewed_joined(&id, cx),
                    Err(error) => {
                        this.show_failure(refusal::line(&error), cx);
                        this.stop_preview_elsewhere(cx);
                    }
                }
                cx.notify(); // lint-allow(global-notify): joining moves the server in the rail and frees its channels and composer
            })
            .ok();
        })
        // lint-allow(detached-task): ends when its one request answers, and holds only a WeakEntity
        .detach();
        cx.notify(); // lint-allow(global-notify): Join Server sits in the notice bar, the composer and the channel list's menu
    }

    /// The button that joins it, beside whatever a preview can't do.
    pub(crate) fn join_previewed_button(&self, id: &'static str, cx: &mut Context<Self>) -> ui::Button {
        ui::Button::new(id).loading(self.join.joining_previewed.then_some("Joining…")).child("Join Server").on_click(cx.listener(|this, _, _, cx| this.join_previewed(cx)))
    }

    /// Back to where you were before looking around, or Friends.
    pub(crate) fn leave_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = &self.join.previewing {
            self.history.forget(id);
        }
        match self.history.can_step_back() {
            true => self.navigate(false, window, cx),
            false => self.show_no_channel(None, cx),
        }
    }

    fn previewed_joined(&mut self, id: &str, cx: &mut Context<Self>) {
        self.join.previewing.take_if(|p| p == id);
        if let Some(guild) = self.guilds.iter_mut().find(|g| g.id == id) {
            guild.previewing = false;
        }
        self.join.just_joined.insert(id.to_owned());
        // It may have gone with the preview while the request was out: then it opens when Discord sends it.
        match self.guilds.iter().any(|g| g.id == id) {
            true => self.on_joined(id, cx),
            false => self.joining = Some(id.to_owned()),
        }
    }

    /// Ends the preview once another place is open.
    pub(crate) fn stop_preview_elsewhere(&mut self, cx: &mut Context<Self>) {
        if self.join.previewing.is_some() && self.guild_id != self.join.previewing {
            self.stop_preview(cx);
        }
    }

    fn stop_preview(&mut self, cx: &mut Context<Self>) {
        // A join on its way out keeps the server.
        let Some(id) = self.join.previewing.take_if(|_| !self.join.joining_previewed) else { return };
        self.joining.take_if(|j| *j == id);
        self.guild_removed(&id, cx);
        self.rest(Method::DELETE, format!("/users/@me/guilds/{id}"), Some(json!({ "lurking": true })), |_, _| {}, cx);
    }
}
