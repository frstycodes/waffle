// A thread being written in the side pane: its name, whether it's private, and in the composer below its first
// message, which makes the thread and goes into it.
use std::path::PathBuf;

use gpui_kit::{
    AnyElement, Context, Entity, Focusable, SharedString, Subscription, Window,
    component::input::{Input, InputEvent, InputState},
    div,
    prelude::*,
    px,
};
use serde_json::json;

use super::thread::ThreadPane;
use crate::{
    RightPanel, Waffle,
    attachments::Fit,
    discord::{Channel, Event, Message, Method, is_unmade, parse_thread, unmade_id},
    icons::Glyph,
    palette,
    part::Column,
    thread_state::{NAME_MAX, name_from_message, new_thread_body, thread_kinds},
    ui,
};

const COMPOSER_HINT: &str = "Enter a message to start the conversation!";

pub(crate) struct NewThread {
    parent: Channel,
    guild_id: String,
    // The message it starts from, which stands in for a first message of its own.
    message: Option<Message>,
    name: Entity<InputState>,
    // Whether the channel takes both kinds, so there is a choice to make.
    choice: bool,
    private: bool,
    creating: bool,
    error: Option<Problem>,
    _name_events: Subscription,
}

#[derive(Clone, Debug, PartialEq)]
enum Problem {
    Name,
    Message,
    Refused(SharedString),
}

// What to POST where, or what is missing first.
fn request(typed: &str, parent: &Channel, message: Option<&Message>, private: bool, has_text: bool) -> Result<(String, serde_json::Value), Problem> {
    let name = typed.trim();
    match message {
        Some(message) => {
            let name = if name.is_empty() { name_from_message(message) } else { name.to_owned() };
            Ok((format!("/channels/{}/messages/{}/threads", parent.id, message.id), new_thread_body(&name, parent, false, true)))
        }
        None if name.is_empty() => Err(Problem::Name),
        None if !has_text => Err(Problem::Message),
        None => Ok((format!("/channels/{}/threads", parent.id), new_thread_body(name, parent, private, false))),
    }
}

impl Waffle {
    /// The threads we may start in `channel`: (public, private).
    pub(crate) fn new_thread_kinds(&self, channel: &Channel) -> (bool, bool) {
        let guild = self.guilds.iter().find(|g| g.channels.iter().any(|c| c.id == channel.id));
        guild.map_or((false, false), |g| thread_kinds(channel, g.channel_permissions(self.my_id(), channel)))
    }

    /// "Create Thread" on a channel: the pane, with whatever was typed for the channel moved into it.
    pub(crate) fn open_create_thread(&mut self, channel: Channel, window: &mut Window, cx: &mut Context<Self>) {
        self.open_new_thread(channel, None, window, cx);
    }

    /// "Create Thread" on a message.
    pub(crate) fn create_thread(&mut self, message: Message, window: &mut Window, cx: &mut Context<Self>) {
        let parent = self.guilds.iter().find_map(|g| g.channels.iter().find(|c| c.id == message.channel_id)).cloned();
        if let Some(parent) = parent {
            self.open_new_thread(parent, Some(message), window, cx);
        }
    }

    fn open_new_thread(&mut self, parent: Channel, message: Option<Message>, window: &mut Window, cx: &mut Context<Self>) {
        let (public, private) = self.new_thread_kinds(&parent);
        if !public && (!private || message.is_some()) {
            return;
        }
        let Some(guild_id) = self.guilds.iter().find(|g| g.channels.iter().any(|c| c.id == parent.id)).map(|g| g.id.clone()) else { return };
        let id = unmade_id(message.as_ref().map_or(&parent.id, |m| &m.id));
        let raw = json!({ "id": id, "type": 11, "name": "New Thread", "parent_id": parent.id, "thread_metadata": {} });
        let Some(mut placeholder) = parse_thread(&raw, &guild_id) else { return };
        if let Some(meta) = placeholder.thread.as_mut() {
            meta.joined = true;
        }
        let hint = message.as_ref().map_or_else(|| "New Thread".to_owned(), name_from_message);
        let name = cx.new(|cx| InputState::new(window, cx).placeholder(hint).validate(|text, _| text.chars().count() <= NAME_MAX));
        if let Some(kept) = self.drafts.thread_name(&id).map(str::to_owned) {
            name.update(cx, |state, cx| state.set_value(kept, window, cx));
        }
        let events = cx.subscribe_in(&name, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::Change => {
                this.keep_new_thread_name(cx);
                this.clear_new_thread_error(cx);
            }
            InputEvent::PressEnter { .. } => {
                this.use_compose(true, cx);
                this.submit(false, window, cx);
            }
            _ => {}
        });
        // What the channel's composer held belongs to the thread now, unless one was already being written.
        self.use_compose(false, cx);
        let moved = (!self.drafts.has(&id) && self.channel.as_ref().is_some_and(|c| c.id == parent.id)).then(|| self.composer.read(cx).content()).filter(|c| !c.text().trim().is_empty());
        self.show_thread_pane(&placeholder, cx);
        if let RightPanel::Thread(pane) = &mut self.right_panel {
            let choice = public && private && message.is_none();
            pane.draft = Some(NewThread { parent: parent.clone(), guild_id, message, name: name.clone(), choice, private: !public, creating: false, error: None, _name_events: events });
        }
        self.open_thread_compose(&placeholder, window, cx);
        self.composer.update(cx, |state, cx| state.set_placeholder(COMPOSER_HINT, window, cx));
        if let Some(content) = moved {
            self.composer.update(cx, |state, cx| state.set_value(content, window, cx));
            self.has_draft = true;
            self.stash_draft(cx);
            self.use_compose(false, cx);
            self.composer.update(cx, |state, cx| state.set_value("", window, cx));
            self.has_draft = !self.pending_files.is_empty();
            self.drafts.clear(&parent.id);
            self.save_drafts_soon(cx);
            self.use_compose(true, cx);
        }
        name.update(cx, |state, cx| state.focus(window, cx));
    }

    /// Closes the thread pane, asking first when it holds a thread being written.
    pub(crate) fn close_thread_pane(&mut self, cx: &mut Context<Self>) {
        let Some((id, draft)) = self.thread_pane().and_then(|p| Some((p.thread.id.clone(), p.draft.as_ref()?))) else { return self.close_panel(cx) };
        let named = !draft.name.read(cx).value().trim().is_empty();
        let creating = draft.creating;
        self.use_compose(true, cx);
        let written = named || !self.pending_files.is_empty() || !self.composer.read(cx).value().trim().is_empty();
        if !written || creating {
            return self.close_panel(cx);
        }
        self.confirm_discard(move |this, window, cx| this.discard_new_thread(&id, window, cx), cx);
    }

    fn discard_new_thread(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.thread_pane().filter(|p| p.thread.id == id).and_then(|p| Some(p.draft.as_ref()?.name.clone())) else { return };
        name.update(cx, |state, cx| state.set_value("", window, cx));
        self.use_compose(true, cx);
        self.composer.update(cx, |state, cx| state.set_value("", window, cx));
        self.pending_files.clear();
        self.has_draft = false;
        self.use_compose(false, cx);
        self.drafts.clear(id);
        self.drafts.name_thread(id, "");
        self.save_drafts_soon(cx);
        self.close_panel(cx);
    }

    /// Discord's question before something half-written is thrown away.
    pub(crate) fn confirm_discard(&mut self, discard: impl Fn(&mut Waffle, &mut Window, &mut Context<Waffle>) + 'static, cx: &mut Context<Self>) {
        self.confirm("Are you sure you want to go?", "Any changes you made will be lost if you exit now.", "Exit", discard, cx);
        self.set_dialog_cancel("Back to editing");
    }

    fn new_thread_mut(&mut self) -> Option<&mut NewThread> {
        match &mut self.right_panel {
            RightPanel::Thread(pane) => pane.draft.as_mut(),
            _ => None,
        }
    }

    // The name waits with the message's draft, so another thread opened in the pane doesn't take it.
    fn keep_new_thread_name(&mut self, cx: &mut Context<Self>) {
        let Some((id, name)) = self.thread_pane().and_then(|p| Some((p.thread.id.clone(), p.draft.as_ref()?.name.read(cx).value().to_string()))) else { return };
        self.drafts.name_thread(&id, &name);
    }

    fn clear_new_thread_error(&mut self, cx: &mut Context<Self>) {
        if self.new_thread_mut().is_some_and(|draft| draft.error.take().is_some()) {
            self.redraw(Column::Panel, cx);
        }
    }

    /// Whether sending has to wait for a thread that isn't made yet. It's made now, and `then` runs with the composer
    /// in it; when it can't be, the pane says why and `then` is dropped.
    pub(crate) fn make_thread_first(&mut self, has_message: bool, then: impl FnOnce(&mut Waffle, &mut Context<Waffle>) + 'static, cx: &mut Context<Self>) -> bool {
        let Some(placeholder) = self.compose_thread.as_ref().map(|t| t.id.clone()).filter(|id| is_unmade(id)) else { return false };
        let client = self.client.clone();
        let Some(draft) = self.new_thread_mut().filter(|d| !d.creating) else { return true };
        let ready = request(&draft.name.read(cx).value(), &draft.parent, draft.message.as_ref(), draft.private, has_message);
        let (path, body) = match ready {
            Ok(request) => request,
            Err(problem) => {
                draft.error = Some(problem);
                self.redraw(Column::Panel, cx);
                return true;
            }
        };
        let Some(client) = client else { return true };
        (draft.creating, draft.error) = (true, None);
        let guild_id = draft.guild_id.clone();
        self.redraw(Column::Panel, cx);
        cx.spawn(async move |this, cx| {
            let answer = client.thread_call(Method::POST, path, Some(body)).await;
            this.update(cx, |this, cx| {
                let made = answer.and_then(|t| parse_thread(&t, &guild_id).ok_or_else(|| crate::discord::ApiError { status: 0, code: None, text: "Discord sent back no thread.".into() }));
                match made {
                    Ok(thread) => this.new_thread_made(&placeholder, thread, guild_id, then, cx),
                    Err(error) => {
                        let text = match error.code {
                            Some(160006) => "This server has reached the maximum number of active threads. Free up space by archiving a thread.".to_owned(),
                            Some(160007) => "This server has reached the maximum number of active announcement threads. Free up space by archiving a thread.".to_owned(),
                            _ => error.text,
                        };
                        if this.thread_in_pane().is_some_and(|t| t.id == placeholder)
                            && let Some(draft) = this.new_thread_mut()
                        {
                            (draft.creating, draft.error) = (false, Some(Problem::Refused(text.into())));
                            return this.redraw(Column::Panel, cx);
                        }
                        this.show_failure(text, cx);
                    }
                }
            })
            .ok();
        })
        // lint-allow(detached-task): ends when Discord answers the one request, and holds only a WeakEntity.
        .detach();
        true
    }

    fn new_thread_made(&mut self, placeholder: &str, mut thread: Channel, guild_id: String, then: impl FnOnce(&mut Waffle, &mut Context<Waffle>), cx: &mut Context<Self>) {
        if let Some(meta) = thread.thread.as_mut() {
            (meta.joined, meta.joined_at) = (true, Some(crate::thread_state::now_ms()));
        }
        self.on_event(Event::ChannelUpsert { guild_id, channel: thread.clone() }, cx);
        if let Some(parent) = &thread.parent_id {
            self.slowmode_thread_started(parent, cx);
        }
        // Its composer was left meanwhile: what was written waits in the thread.
        let written = self.drafts.get(placeholder).cloned();
        self.drafts.clear(placeholder);
        self.drafts.name_thread(placeholder, "");
        let shown = match &mut self.right_panel {
            RightPanel::Thread(pane) if pane.thread.id == placeholder => {
                pane.draft = None;
                pane.thread = thread.clone();
                true
            }
            _ => false,
        };
        if !shown {
            if let Some(written) = written {
                self.drafts.set(&thread.id, written);
            }
            return self.save_drafts_soon(cx);
        }
        self.remember_side_thread();
        self.move_thread_compose(&thread);
        self.use_compose(true, cx);
        self.fetch_latest(&thread.id, cx);
        self.save_drafts_soon(cx);
        then(self, cx);
        self.redraw(Column::Panel, cx);
    }

    /// Whether the composer in use writes to a thread that isn't made yet, which takes words, files and stickers only.
    pub(crate) fn composing_unmade(&self) -> bool {
        self.compose_channel().is_some_and(|c| is_unmade(&c.id))
    }

    /// Files dropped with Shift held on the pane of a thread that isn't made yet: they start it, and what's written
    /// stays. With no name to make it by, they wait in the tray.
    pub(crate) fn start_thread_with(&mut self, paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        if self.new_thread_mut().is_some_and(|draft| draft.creating) {
            return self.add_files(paths, window, cx);
        }
        let (handle, dropped) = (window.window_handle(), paths.clone());
        self.make_thread_first(true, move |_, cx| {
            let app = cx.weak_entity();
            cx.defer(move |cx| _ = handle.update(cx, |_, window, cx| app.update(cx, |this, cx| this.send_at_once(dropped, window, cx)).ok()));
        }, cx);
        if self.new_thread_mut().is_some_and(|draft| !draft.creating) {
            self.add_files(paths, window, cx);
        }
    }

    /// Enter in the pane of a thread that isn't made yet: makes it, then sends.
    pub(crate) fn submit_new_thread(&mut self, confirmed: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // `submit` says what is wrong with these itself, and sends nothing.
        if self.pending_files.iter().any(|f| f.fit.compressing() || f.fit == Fit::TooLong) || self.composer_guard().is_some() {
            return false;
        }
        if self.compose_channel().map(|c| c.id.clone()).is_some_and(|id| is_unmade(&id) && self.hold_for_slowmode(&id, cx)) {
            return true;
        }
        let has_message = !self.composer.read(cx).value().trim().is_empty() || !self.pending_files.is_empty();
        let handle = window.window_handle();
        self.make_thread_first(has_message, move |this, cx| {
            let hint = this.compose_channel().map(|t| format!("Message {}", t.name)).unwrap_or_default();
            let app = cx.weak_entity();
            cx.defer(move |cx| {
                handle
                    .update(cx, |_, window, cx| {
                        app.update(cx, |this, cx| {
                            this.composer.update(cx, |state, cx| {
                                state.set_placeholder(hint, window, cx);
                                state.focus(window, cx);
                            });
                            this.submit(confirmed, window, cx);
                        })
                        .ok()
                    })
                    .ok();
            });
        }, cx)
    }

    pub(super) fn new_thread_body(&self, pane: &ThreadPane, draft: &NewThread, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let focus = draft.name.read(cx).focus_handle(cx);
        let label = if draft.message.is_some() { "Thread Name (Optional)" } else { "Thread Name" };
        let nameless = draft.error == Some(Problem::Name);
        let name = ui::Field::new(label, cx)
            .child(ui::Input::new("new-thread-name", Input::new(&draft.name).appearance(false), &focus).error(nameless))
            .children(nameless.then(|| ui::FieldError::new("Thread Name is required", cx)));
        let private = draft.choice.then(|| {
            ui::toggle_row("new-thread-private", "Private Thread", Some("Only people you invite and moderators can see".into()), draft.private, window, cx).on_click(cx.listener(|this, _, _, cx| {
                if let Some(draft) = this.new_thread_mut() {
                    draft.private = !draft.private;
                }
                this.redraw(Column::Panel, cx);
            }))
        });
        let invite = draft.private.then(|| ui::FieldDescription::new("You can invite new people by @mentioning them.", None, cx));
        let starter = draft.message.as_ref().and_then(|m| {
            let author = ui::row()
                .gap_2()
                .child(ui::Avatar::new(m.author.avatar.clone(), ui::AVATAR_XS).flex_none())
                .child(ui::line(self.user_name(&m.author.id, cx)).text_size(ui::TEXT_SM).font_weight(gpui_kit::FontWeight::MEDIUM).text_color(palette::strong(cx)));
            Some(ui::col().gap_2().child(author).child(self.forward_preview(m, cx)?))
        });
        let error = match &draft.error {
            Some(Problem::Message) => Some(SharedString::from("Starter Message is required")),
            Some(Problem::Refused(text)) => Some(text.clone()),
            Some(Problem::Name) | None => None,
        };
        let form = ui::col().px_2().py_4().gap_4().child(name).children(private).children(invite).children(starter).children(error.map(|e| ui::FieldError::new(e, cx)));
        // lint-allow(raw-px): the composer's measured height, which the form scrolls clear of
        let body = ui::col().id("new-thread").size_full().pb(px(pane.composer_height.get())).child(form);
        div().size_full().child(ui::ScrollArea::new(body, &self.panel_scroll).size_full()).into_any_element()
    }

    pub(super) fn new_thread_head(&self, cx: &mut Context<Self>) -> gpui_kit::Div {
        let close = ui::Button::new("thread-pane-close").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconSm).child(super::thread::pane_glyph(Glyph::X)).tooltip_text("Close").occlude()
            .on_click(cx.listener(|this, _, _, cx| this.close_thread_pane(cx)));
        self.panel_frame(cx)
            .child(ui::Icon::new(Glyph::ThreadNew).size(ui::ICON_LG).flex_none().text_color(palette::muted(cx)))
            .child(ui::line("New Thread").flex_1().text_size(ui::TEXT_MD).font_weight(gpui_kit::FontWeight::SEMIBOLD))
            .child(close)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parent() -> Channel {
        crate::discord::parse_channel(&json!({ "id": "7", "type": 0, "name": "general", "default_auto_archive_duration": 1440 }), "g").expect("a channel")
    }

    #[test]
    fn a_thread_of_its_own_needs_a_name_and_a_first_message() {
        assert_eq!(request("  ", &parent(), None, false, true), Err(Problem::Name));
        assert_eq!(request("movie", &parent(), None, false, false), Err(Problem::Message));
        let (path, body) = request(" movie ", &parent(), None, true, true).expect("a request");
        assert_eq!((path.as_str(), body), ("/channels/7/threads", json!({ "name": "movie", "type": 12, "auto_archive_duration": 1440 })));
    }

    #[test]
    fn a_thread_from_a_message_takes_its_name_and_needs_no_other() {
        let message = Message { id: "9".into(), content: "**dinner** plans".into(), ..Default::default() };
        let (path, body) = request("", &parent(), Some(&message), false, false).expect("a request");
        assert_eq!((path.as_str(), body), ("/channels/7/messages/9/threads", json!({ "name": "dinner plans", "auto_archive_duration": 1440 })));
    }
}
