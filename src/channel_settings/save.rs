// The unsaved edits of channel settings: what they're compared with, how they survive a save and someone
// else's change, and the requests that send them. The comparison is with the channel as last seen by this
// window, not the live one, so another admin's change never shows up as an edit of ours.
use gpui_kit::AnyWindowHandle;

use super::*;
use crate::server_settings::session::rebase;

impl Draft {
    fn rebase(&mut self, base: &Draft, fresh: &Draft) {
        rebase!(self, base, fresh; name, topic, announcement);
        let (props, was, now) = (&mut self.props, &base.props, &fresh.props);
        rebase!(
            props, was, now;
            nsfw, slowmode, bitrate, user_limit, rtc_region, video_full, archive_after, tags, require_tag, sort_by_creation, gallery, match_all, default_reaction, template,
        );
        self.overwrites = rebase_overwrites(&self.overwrites, &base.overwrites, &fresh.overwrites);
    }
}

// Per role or member: an overwrite edited here stays, every other follows `fresh`.
fn rebase_overwrites(draft: &[Overwrite], base: &[Overwrite], fresh: &[Overwrite]) -> Vec<Overwrite> {
    let find = |list: &[Overwrite], id: &str| list.iter().find(|o| o.id == id).cloned();
    let mut ids: Vec<&str> = Vec::new();
    for o in fresh.iter().chain(draft) {
        if !ids.contains(&o.id.as_str()) {
            ids.push(&o.id);
        }
    }
    ids.into_iter()
        .filter_map(|id| {
            let mine = find(draft, id);
            if mine == find(base, id) { find(fresh, id) } else { mine }
        })
        .collect()
}

// The name and topic boxes follow the channel wherever they still hold what `was` had.
fn follow_texts(name: Entity<InputState>, topic: Entity<TextareaState>, was: &Draft, now: &Draft, window: AnyWindowHandle, cx: &mut Context<Waffle>) {
    let (was, now) = (was.clone(), now.clone());
    window
        .update(cx, |_, window, cx| {
            if was.name != now.name && name.read(cx).value() == was.name.as_str() {
                name.update(cx, |s, cx| s.set_value(now.name.clone(), window, cx));
            }
            if was.topic != now.topic && topic.read(cx).value() == was.topic.as_str() {
                topic.update(cx, |s, cx| s.set_value(now.topic.clone(), window, cx));
            }
        })
        .ok();
}

impl Waffle {
    pub(super) fn current_draft(&self, cx: &App) -> Option<Draft> {
        let view = self.channel_settings.as_ref()?;
        Some(Draft { name: view.name.read(cx).value().to_string(), topic: view.topic.read(cx).value().to_string(), ..view.draft.clone() })
    }

    pub(super) fn channel_dirty(&self, cx: &App) -> bool {
        let (Some(view), Some(draft)) = (self.channel_settings.as_ref(), self.current_draft(cx)) else { return false };
        !patch_body(&view.base, &draft).is_empty() || !overwrite_ops(&view.base.overwrites, &draft.overwrites).is_empty()
    }

    // Opens a page picked by hand, unless this one holds edits. Whether it did.
    pub(super) fn switch_channel_page(&mut self, page: Page, cx: &mut Context<Self>) -> bool {
        let Some(view) = &self.channel_settings else { return false };
        if view.page != page && self.channel_dirty(cx) {
            self.refuse_channel_leave(cx);
            return false;
        }
        if let Some(view) = &mut self.channel_settings {
            (view.page, view.select) = (page, None);
            view.scroll.set_offset(Default::default());
        }
        cx.notify(); // lint-allow(global-notify): the dialog is built by render_root, not by a column
        true
    }

    // A channel's name takes only standard emoji; a server's own goes in by its name.
    pub(crate) fn add_channel_name_emoji(&mut self, emoji: &crate::Emoji, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.channel_settings.as_ref().map(|v| v.name.clone()) else { return };
        name.update(cx, |state, cx| {
            state.insert(emoji.name.clone(), window, cx);
            state.focus(window, cx);
        });
    }

    // Why the edits can't be saved as they stand, while there are some.
    pub(super) fn channel_draft_problem(&self, cx: &App) -> Option<String> {
        refusal(&self.channel_settings.as_ref()?.base, &self.current_draft(cx)?)
    }

    // Before each draw: a channel that changed since is taken as the new baseline, under the edits.
    pub(super) fn follow_settings_channel(&mut self, live: &Channel, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = &mut self.channel_settings else { return };
        let (was, now) = (Draft::of(&view.base), Draft::of(live));
        if was == now || view.save == Save::Saving {
            return;
        }
        view.draft.rebase(&was, &now);
        view.base = live.clone();
        let (name, topic) = (view.name.clone(), view.topic.clone());
        if was.name != now.name && name.read(cx).value() == was.name.as_str() {
            name.update(cx, |s, cx| s.set_value(now.name.clone(), window, cx));
        }
        if was.topic != now.topic && topic.read(cx).value() == was.topic.as_str() {
            topic.update(cx, |s, cx| s.set_value(now.topic.clone(), window, cx));
        }
    }

    pub(super) fn edit_draft(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Draft)) {
        if let Some(view) = &mut self.channel_settings {
            change(&mut view.draft);
            crate::overwrites::forget_empty_everyone(&mut view.draft.overwrites, &view.base.overwrites, &view.guild_id);
            view.select = None;
            if view.save != Save::Saving {
                view.save = Save::Idle;
            }
        }
        cx.notify(); // lint-allow(global-notify): the dialog is built by render_root, not by a column
    }

    pub(super) fn reset_channel_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(channel) = self.channel_settings.as_ref().map(|v| v.base.clone()) else { return };
        let forum = forum::ForumUi::default();
        let Some(view) = &mut self.channel_settings else { return };
        (view.draft, view.forum) = (Draft::of(&channel), forum);
        (view.save, view.closing) = (Save::Idle, false);
        view.refusal.clear();
        view.name.update(cx, |s, cx| s.set_value(channel.name.clone(), window, cx));
        view.topic.update(cx, |s, cx| s.set_value(channel.topic.clone().unwrap_or_default(), window, cx));
        cx.notify(); // lint-allow(global-notify): the dialog is built by render_root, not by a column
    }

    // Sends the edits, then reads the channel back so what's shown is what Discord kept. Nothing changes
    // locally until Discord answers; a refusal stays in the bar in Discord's words.
    pub(super) fn save_channel_settings(&mut self, close_after: bool, window: AnyWindowHandle, cx: &mut Context<Self>) {
        let (Some(client), Some(sent)) = (self.client.clone(), self.current_draft(cx)) else { return };
        let Some(view) = &mut self.channel_settings else { return };
        if let Some(why) = refusal(&view.base, &sent) {
            view.save = Save::Failed(why);
            return cx.notify(); // lint-allow(global-notify): the dialog is built by render_root, not by a column
        }
        view.save = Save::Saving;
        view.refusal.clear();
        let (guild_id, channel, session) = (view.guild_id.clone(), view.base.clone(), view.session);
        let body = patch_body(&channel, &sent);
        let mut requests: Vec<(Method, String, Option<Value>)> = Vec::new();
        if !body.is_empty() {
            requests.push((Method::PATCH, format!("/channels/{}", channel.id), Some(Value::Object(body))));
        }
        requests.extend(overwrite_ops(&channel.overwrites, &sent.overwrites).iter().map(|op| op.request(&channel.id)));
        cx.notify(); // lint-allow(global-notify): the dialog is built by render_root, not by a column
        cx.spawn(async move |this, cx| {
            let mut failed = None;
            for (method, path, body) in requests {
                if let Err(error) = client.call(method, path, body).await {
                    failed = Some(error);
                    break;
                }
            }
            let fresh = client.call(Method::GET, format!("/channels/{}", channel.id), None).await.ok().and_then(|v| parse_channel(&v, &guild_id));
            this.update(cx, |this, cx| {
                if let Some(fresh) = fresh.clone() {
                    this.on_event(Event::ChannelUpsert { guild_id: guild_id.clone(), channel: fresh }, cx);
                }
                let Some(view) = this.channel_settings.as_mut().filter(|v| v.session == session) else {
                    if let Some(error) = failed {
                        this.show_toast(error, cx);
                    }
                    return;
                };
                if let Some(fresh) = fresh {
                    // What went through is no longer an edit; what a refusal left behind still is.
                    let (was, now) = (if failed.is_some() { Draft::of(&view.base) } else { sent }, Draft::of(&fresh));
                    view.draft.rebase(&was, &now);
                    view.base = fresh;
                    let (name, topic) = (view.name.clone(), view.topic.clone());
                    follow_texts(name, topic, &was, &now, window, cx);
                } else if failed.is_none() {
                    view.base = accepted(&channel, &sent);
                }
                let Some(view) = &mut this.channel_settings else { return };
                view.save = failed.clone().map_or(Save::Idle, Save::Failed);
                if close_after && failed.is_none() && !this.channel_dirty(cx) {
                    this.channel_settings = None;
                }
                cx.notify(); // lint-allow(global-notify): the dialog is built by render_root, not by a column
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): one request that ends when Discord answers the save, holding only a WeakEntity
    }
}

// Why these edits can't be sent as they stand.
fn refusal(base: &Channel, draft: &Draft) -> Option<String> {
    let (name, topic) = (draft.name.trim().chars().count(), draft.topic.trim().chars().count());
    let cap = topic_max(base.raw_type);
    match () {
        _ if name == 0 => Some("Channel name can't be empty.".into()),
        _ if name > NAME_MAX => Some(format!("Channel names are at most {NAME_MAX} characters.")),
        _ if topic > cap => Some(format!("That's {} characters over the limit of {cap}.", topic - cap)),
        _ => None,
    }
}

// The channel with a save applied, for when Discord took it but couldn't be asked what it kept.
fn accepted(base: &Channel, sent: &Draft) -> Channel {
    let mut channel = base.clone();
    channel.name = sent.name.trim().to_owned();
    channel.topic = Some(sent.topic.trim().to_owned()).filter(|t| !t.is_empty());
    channel.props = sent.props.clone().into();
    channel.overwrites = sent.overwrites.clone();
    if sent.announcement != (base.raw_type == ANNOUNCEMENT) {
        channel.raw_type = if sent.announcement { ANNOUNCEMENT } else { 0 };
    }
    channel
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channel(name: &str) -> Channel {
        parse_channel(&json!({ "id": "c", "type": 0, "name": name, "topic": "Plays" }), "g").expect("a text channel")
    }

    fn deny(id: &str, bits: u64) -> Overwrite {
        Overwrite { id: id.into(), deny: bits, ..Default::default() }
    }

    #[test]
    fn a_name_discord_reshaped_is_not_an_edit() {
        let sent = Draft { name: "My Chan".into(), ..Draft::of(&channel("clips")) };
        let fresh = channel("my-chan");
        let mut draft = sent.clone();
        draft.rebase(&sent, &Draft::of(&fresh));
        assert!(patch_body(&fresh, &draft).is_empty());
    }

    #[test]
    fn an_edit_made_while_saving_stays() {
        let sent = Draft::of(&channel("clips"));
        let mut draft = sent.clone();
        draft.props.slowmode = 30;
        let fresh = Channel { name: "plays".into(), ..channel("clips") };
        draft.rebase(&sent, &Draft::of(&fresh));
        assert_eq!(Value::Object(patch_body(&fresh, &draft)), json!({ "rate_limit_per_user": 30 }));
    }

    #[test]
    fn someone_elses_change_is_neither_ours_nor_undone() {
        let base = Channel { overwrites: vec![deny("a", 1), deny("b", 1)], ..channel("clips") };
        let mut draft = Draft::of(&base);
        draft.overwrites[1].deny = 2;
        let live = Channel { topic: Some("New topic".into()), overwrites: vec![deny("a", 4), deny("b", 1), deny("c", 8)], ..channel("clips") };
        draft.rebase(&Draft::of(&base), &Draft::of(&live));
        assert!(patch_body(&live, &draft).is_empty());
        assert_eq!(overwrite_ops(&live.overwrites, &draft.overwrites), vec![crate::overwrites::OverwriteOp::Put(deny("b", 2))]);
    }

    #[test]
    fn an_overwrite_removed_on_either_side_is_gone() {
        let base = [deny("a", 1), deny("b", 1)];
        assert_eq!(rebase_overwrites(&base[..1], &base, &base), base[..1], "removed here");
        assert_eq!(rebase_overwrites(&base, &base, &base[1..]), base[1..], "removed by someone else");
    }

    #[test]
    fn limits_are_said_before_sending() {
        let base = channel("clips");
        let of = |name: &str, topic: usize| refusal(&base, &Draft { name: name.into(), topic: "x".repeat(topic), ..Draft::of(&base) });
        assert_eq!(of("ok", 1024), None);
        assert!(of(" ", 0).is_some() && of(&"x".repeat(101), 0).is_some() && of("ok", 1025).is_some());
    }
}
