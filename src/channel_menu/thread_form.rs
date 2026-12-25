// Edit Thread and Edit Post (name, slowmode, hide after inactivity): a form in a dialog, as the Waffle dialogs hold
// their own views.
use gpui_kit::{
    App, Context, Div, Entity, Focusable, SharedString, Window,
    component::input::{Input, InputState},
    div,
    prelude::*,
};

use super::*;
use crate::{channel_settings::{SLOWMODE, SPOILER}, thread_state::{DEFAULT_ARCHIVE, NAME_MAX}, ui::prelude::*};

// The trigger's height, which the open list sits under.
const SELECT_H: f32 = 40.;
// auto_archive_duration, minutes: the four Discord offers.
const ARCHIVE: [(u32, &str); 4] = [(60, "1 Hour"), (1440, "24 Hours"), (4320, "3 Days"), (10080, "1 Week")];

#[derive(Clone, Copy, PartialEq)]
enum Open {
    Slowmode,
    Archive,
}

pub(crate) struct ThreadChoice {
    name: String,
    // Seconds.
    slowmode: u32,
    // Minutes.
    archive: u32,
    spoiler: bool,
}

pub(crate) struct ThreadForm {
    name: Entity<InputState>,
    slowmode: u32,
    archive: u32,
    spoiler: bool,
    post: bool,
    open: Option<Open>,
    missing_name: bool,
}

// A bot can set a slowmode none of Discord's choices has: it's named, and kept until another is picked.
fn slowmode_label(seconds: u32) -> String {
    let many = |n: u32, unit: &str| format!("{n} {unit}{}", if n == 1 { "" } else { "s" });
    match SLOWMODE.iter().find(|(s, _)| *s == seconds) {
        Some((_, label)) => (*label).to_owned(),
        None if seconds.is_multiple_of(3600) => many(seconds / 3600, "hour"),
        None if seconds.is_multiple_of(60) => many(seconds / 60, "minute"),
        None => many(seconds, "second"),
    }
}

impl ThreadForm {
    fn new(thread: &Channel, archive: u32, post: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder(if post { "New Post" } else { "New Thread" }).validate(|text, _| text.chars().count() <= NAME_MAX);
            state.set_value(thread.name.clone(), window, cx);
            state.focus(window, cx);
            state
        });
        cx.observe(&name, |this, _, cx| {
            this.missing_name = false;
            cx.notify(); // lint-allow(global-notify): notifies the form entity, which draws only the open dialog's fields
        })
        .detach(); // lint-allow(detached-task): the observation ends with the form that owns the field
        Self { name, slowmode: thread.props.slowmode, archive, spoiler: thread.props.flags & SPOILER != 0, post, open: None, missing_name: false }
    }

    fn choice(&self, cx: &App) -> ThreadChoice {
        ThreadChoice { name: self.name.read(cx).value().trim().to_owned(), slowmode: self.slowmode, archive: self.archive, spoiler: self.spoiler }
    }

    fn pick(&mut self, open: Open, value: String, cx: &mut Context<Self>) {
        let Ok(value) = value.parse::<u32>() else { return };
        match open {
            Open::Slowmode => self.slowmode = value,
            Open::Archive => self.archive = value,
        }
        self.open = None;
        cx.notify(); // lint-allow(global-notify): notifies the form entity, which draws only the open dialog's fields
    }

    fn select(&self, open: Open, options: &[(u32, &str)], chosen: u32, label: String, cx: &mut Context<Self>) -> Div {
        let is_open = self.open == Some(open);
        let trigger = ui::Select::new(SharedString::from(format!("thread-select-{}", open as u8)), None, label, is_open, cx).on_click(cx.listener(move |this, _, _, cx| {
            this.open = if this.open == Some(open) { None } else { Some(open) };
            cx.notify(); // lint-allow(global-notify): notifies the form entity, which draws only the open dialog's fields
        }));
        let list = is_open.then(|| {
            let options: Vec<(String, String)> = options.iter().map(|(value, label)| (value.to_string(), (*label).to_owned())).collect();
            let (pick, close) = (cx.weak_entity(), cx.weak_entity());
            let on_choose = move |value: String, _: &mut Window, cx: &mut App| drop(pick.update(cx, |this, cx| this.pick(open, value, cx)));
            let dismiss = move |_: &mut Window, cx: &mut App| {
                close
                    .update(cx, |this, cx| {
                        this.open = None;
                        cx.notify(); // lint-allow(global-notify): notifies the form entity, which draws only the open dialog's fields
                    })
                    .ok();
            };
            ui::Select::options(SharedString::from(format!("thread-options-{}", open as u8)), &options, &chosen.to_string(), SELECT_H, on_choose, dismiss, cx)
        });
        div().relative().w_full().child(trigger).children(list)
    }
}

impl Render for ThreadForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("ThreadForm");
        let focus = self.name.read(cx).focus_handle(cx);
        let (label, missing, hidden) = match self.post {
            true => ("Post Title", "Post Title is required", "Posts will not show in the channel list after being inactive for the specified duration."),
            false => ("Thread Name", "Thread Name is required", "Threads will not show in the channel list after being inactive for the specified duration."),
        };
        let name = ui::Field::new(label, cx)
            .child(ui::Input::new("thread-name", Input::new(&self.name).appearance(false), &focus).error(self.missing_name))
            .children(self.missing_name.then(|| ui::FieldError::new(missing, cx)));
        let slowmode = ui::Field::new("Slowmode", cx)
            .child(self.select(Open::Slowmode, &SLOWMODE, self.slowmode, slowmode_label(self.slowmode), cx))
            .child(ui::FieldDescription::new("Members will be restricted to sending one message per this interval, unless they have the Bypass Slowmode permission.", None, cx));
        let archive_label = ARCHIVE.iter().find(|(m, _)| *m == self.archive).map_or_else(|| format!("{} minutes", self.archive), |(_, label)| (*label).to_owned());
        let archive = ui::Field::new("Hide After Inactivity", cx).child(self.select(Open::Archive, &ARCHIVE, self.archive, archive_label, cx)).child(ui::FieldDescription::new(hidden, None, cx));
        let detail = if self.post { "Mark this post as containing spoilers, hidden until people choose to view it." } else { "Mark this thread as containing spoilers, hidden until people choose to view it." };
        let spoiler = crate::admin_dialog::switch_row("thread-spoiler", "Spoiler Channel", detail, self.spoiler, None, |form: &mut Self| form.spoiler = !form.spoiler, cx);
        ui::col().gap_4().child(name).child(slowmode).child(archive).child(spoiler)
    }
}

impl Waffle {
    /// Discord's Edit Thread, from the thread menu: what the thread has now, sent only where it changed.
    pub(crate) fn open_edit_thread(&mut self, thread: Channel, window: &mut Window, cx: &mut Context<Self>) {
        let thread = self.thread_now(&thread.id).unwrap_or(thread);
        let post = self.is_post(&thread);
        let form = cx.new(|cx| ThreadForm::new(&thread, archive_of(&thread), post, window, cx));
        self.present_thread_form(thread, form, cx);
    }

    fn present_thread_form(&mut self, thread: Channel, form: Entity<ThreadForm>, cx: &mut Context<Self>) {
        let title = if form.read(cx).post { "Edit Post" } else { "Edit Thread" };
        let view = form.clone();
        self.confirm(title, "", "Save", move |this, _, cx| {
            let choice = view.read(cx).choice(cx);
            if choice.name.is_empty() {
                view.update(cx, |form, cx| {
                    form.missing_name = true;
                    cx.notify(); // lint-allow(global-notify): notifies the form entity, which draws only the open dialog's fields
                });
                return this.present_thread_form(thread.clone(), view.clone(), cx);
            }
            this.save_thread(&thread, choice, cx)
        }, cx);
        if let Some(dialog) = &mut self.dialog {
            dialog.danger = false;
        }
        self.set_dialog_view(form.into());
    }

    fn save_thread(&mut self, thread: &Channel, choice: ThreadChoice, cx: &mut Context<Self>) {
        let body = edit_body(thread, &choice);
        if body.as_object().is_some_and(|b| b.is_empty()) {
            return;
        }
        let (renamed, slowed, hidden) = (body["name"].is_string(), body["rate_limit_per_user"].is_u64(), body["auto_archive_duration"].is_u64());
        let flags = body["flags"].as_u64();
        self.patch_thread(&thread.id, body, move |t| {
            if renamed {
                t.name.clone_from(&choice.name);
            }
            if slowed {
                t.props.slowmode = choice.slowmode;
            }
            if let Some(meta) = t.thread.as_mut().filter(|_| hidden) {
                meta.archive_after = choice.archive;
            }
            if let Some(flags) = flags {
                t.props.flags = flags;
                if let Some(meta) = &mut t.thread {
                    meta.channel_flags = flags;
                }
            }
        }, cx);
    }
}

fn archive_of(thread: &Channel) -> u32 {
    thread.thread.as_ref().map(|m| m.archive_after).filter(|a| *a != 0).unwrap_or(DEFAULT_ARCHIVE)
}

// The PATCH for an edit: only what changed, so an untouched thread sends nothing.
fn edit_body(thread: &Channel, choice: &ThreadChoice) -> Value {
    let mut body = serde_json::Map::new();
    if choice.name != thread.name {
        body.insert("name".into(), json!(choice.name));
    }
    if choice.slowmode != thread.props.slowmode {
        body.insert("rate_limit_per_user".into(), json!(choice.slowmode));
    }
    if choice.archive != archive_of(thread) {
        body.insert("auto_archive_duration".into(), json!(choice.archive));
    }
    // The whole number goes, so a post keeps its other marks (pinned).
    if choice.spoiler != (thread.props.flags & SPOILER != 0) {
        body.insert("flags".into(), json!(thread.props.flags ^ SPOILER));
    }
    Value::Object(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thread(name: &str, slowmode: u32) -> Channel {
        let raw = json!({ "id": "1", "type": 11, "name": name, "rate_limit_per_user": slowmode, "thread_metadata": { "auto_archive_duration": 1440 } });
        crate::discord::parse_thread(&raw, "g").expect("a thread")
    }

    fn choice(name: &str, slowmode: u32, archive: u32) -> ThreadChoice {
        ThreadChoice { name: name.into(), slowmode, archive, spoiler: false }
    }

    #[test]
    fn an_untouched_edit_sends_nothing() {
        assert_eq!(edit_body(&thread("movie", 5), &choice("movie", 5, 1440)), json!({}));
        // One no choice has is left as it was.
        assert_eq!(edit_body(&thread("movie", 45), &choice("movie", 45, 1440)), json!({}));
    }

    #[test]
    fn an_edit_sends_only_what_changed() {
        assert_eq!(edit_body(&thread("movie", 0), &choice("movie night", 0, 10080)), json!({ "name": "movie night", "auto_archive_duration": 10080 }));
        assert_eq!(edit_body(&thread("movie", 0), &choice("movie", 21600, 1440)), json!({ "rate_limit_per_user": 21600 }));
    }

    #[test]
    fn the_spoiler_mark_leaves_a_pin_alone() {
        let mut post = thread("movie", 0);
        post.props.flags = 2;
        assert_eq!(edit_body(&post, &ThreadChoice { spoiler: true, ..choice("movie", 0, 1440) }), json!({ "flags": SPOILER | 2 }));
        post.props.flags = SPOILER | 2;
        assert_eq!(edit_body(&post, &choice("movie", 0, 1440)), json!({ "flags": 2 }));
    }

    #[test]
    fn a_slowmode_off_the_list_is_named() {
        assert_eq!([slowmode_label(5), slowmode_label(45), slowmode_label(180), slowmode_label(14400)], ["5 seconds", "45 seconds", "3 minutes", "4 hours"]);
    }
}
