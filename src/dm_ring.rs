//! Starting a call in a DM: whether it may ring, and what stops it.
use gpui_kit::Context;

use crate::{
    Waffle,
    discord::{Channel, Method, Relation, User},
};

const BLOCKED: &str = "You cannot call a user you have blocked";
const UNAVAILABLE: &str = "Call Unavailable";

impl Waffle {
    // Why this DM can't be called now, for its buttons' tooltip: someone you blocked, or a voice outage.
    pub(crate) fn call_refused(&self, channel: &Channel) -> Option<&'static str> {
        let blocked = |user: &User| self.relationships.iter().any(|r| r.kind == Relation::Blocked && r.user.id == user.id);
        if channel.recipient.as_ref().is_some_and(blocked) {
            return Some(BLOCKED);
        }
        self.stage_ui.calls_out.contains(&channel.id).then_some(UNAVAILABLE)
    }

    // Joins a DM's call, ringing the others when nobody is in it yet. `video` turns the camera on once connected.
    pub(crate) fn start_dm_call(&mut self, channel: Channel, video: bool, cx: &mut Context<Self>) {
        self.start_dm_call_ringing(channel, video, true, cx);
    }

    // The same; without `ring` it starts quietly, as a shift-click on the call button does.
    pub(crate) fn start_dm_call_ringing(&mut self, channel: Channel, video: bool, ring: bool, cx: &mut Context<Self>) {
        if self.call.as_ref().is_some_and(|c| c.channel.id == channel.id) {
            return;
        }
        if let Some(why) = self.call_refused(&channel) {
            return self.show_failure(why, cx);
        }
        let ring = ring && self.dm_others(&channel.id).is_empty();
        let to = channel.clone();
        self.join_asking(None, to, cx, move |this, cx| match (ring, &this.client) {
            (true, Some(_)) if channel.recipient.is_some() => this.ring_if_allowed(channel.clone(), video, cx),
            _ => this.enter_dm_call(channel.clone(), video, ring, cx),
        });
    }

    fn enter_dm_call(&mut self, channel: Channel, video: bool, ring: bool, cx: &mut Context<Self>) {
        self.drop_my_ring(&channel.id);
        self.ring_on_connect = ring.then(|| channel.id.clone());
        self.enter_voice(None, channel, cx);
        self.camera_on_connect = video;
    }

    // A one-to-one call asks Discord first whether it may ring them; when it can't be called at all, says why.
    fn ring_if_allowed(&mut self, channel: Channel, video: bool, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        cx.spawn(async move |this, cx| {
            let reply = client.call(Method::GET, format!("/channels/{}/call", channel.id), None).await;
            this.update(cx, |this, cx| match reply {
                Ok(reply) => this.enter_dm_call(channel, video, reply["ringable"].as_bool().unwrap_or(true), cx),
                Err(error) => {
                    eprintln!("call {}: {error}", channel.id);
                    this.explain_no_call(&channel, cx);
                }
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): a one-shot request that ends when it returns, holding a WeakEntity
    }

    // Discord's "Start Call" refusal: only friends can be called, with the friend request one click away.
    fn explain_no_call(&mut self, channel: &Channel, cx: &mut Context<Self>) {
        let Some(user) = channel.recipient.clone() else { return };
        let friend = self.relationships.iter().any(|r| r.kind == Relation::Friend && r.user.id == user.id);
        if friend {
            return self.show_failure("Couldn't start the call. Try again in a moment.", cx);
        }
        self.confirm("Start Call", format!("You need to be friends with {} to start a call", user.name), "Send Friend Request", move |this, _, cx| this.befriend(user.clone(), cx), cx);
        self.set_dialog_plain();
        self.set_dialog_cancel("Okay");
    }
}
