// Edit Thread (name, slowmode, hide after inactivity) and Create Thread (name, private, hide after inactivity):
// one form in a dialog, as the Waffle dialogs hold their own views.
use gpui_kit::{
    App, Context, Div, Entity, Focusable, SharedString, Window,
    component::input::{Input, InputState},
    div,
    prelude::*,
};

use super::*;
use crate::{channel_settings::SLOWMODE, ui::prelude::*};

// Discord's `maxLength` for a thread name.
const NAME_MAX: usize = 100;
// The trigger's height, which the open list sits under.
const SELECT_H: f32 = 40.;
// auto_archive_duration, minutes: the four Discord offers.
const ARCHIVE: [(u32, &str); 4] = [(60, "1 Hour"), (1440, "24 Hours"), (4320, "3 Days"), (10080, "1 Week")];
const DEFAULT_ARCHIVE: u32 = 4320;
// Discord's raw channel types.
const PUBLIC_THREAD: u64 = 11;
const PRIVATE_THREAD: u64 = 12;

#[derive(Clone, Copy, PartialEq)]
enum Open {
    Slowmode,
    Archive,
}

// Whether the Private Thread switch shows, and whether it can be turned off.
#[derive(Clone, Copy, PartialEq)]
enum Privacy {
    Hidden,
    Choice,
    Only,
}

pub(crate) struct ThreadChoice {
    name: String,
    slowmode: Option<u32>,
    archive: u32,
    private: bool,
}

pub(crate) struct ThreadForm {
    name: Entity<InputState>,
    // An index into SLOWMODE; None where the form has no slowmode (Create).
    slowmode: Option<usize>,
    archive: usize,
    privacy: Privacy,
    private: bool,
    open: Option<Open>,
    missing_name: bool,
}

impl ThreadForm {
    fn new(name: &str, slowmode: Option<u32>, archive: u32, privacy: Privacy, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder("New Thread").validate(|text, _| text.chars().count() <= NAME_MAX);
            state.set_value(name.to_owned(), window, cx);
            state.focus(window, cx);
            state
        });
        cx.observe(&name, |this, _, cx| {
            this.missing_name = false;
            cx.notify(); // lint-allow(global-notify): notifies the form entity, which draws only the open dialog's fields
        })
        .detach(); // lint-allow(detached-task): the observation ends with the form that owns the field
        Self {
            name,
            slowmode: slowmode.map(|s| SLOWMODE.iter().position(|(secs, _)| *secs == s).unwrap_or(0)),
            archive: ARCHIVE.iter().position(|(minutes, _)| *minutes == archive).unwrap_or(2),
            privacy,
            private: privacy == Privacy::Only,
            open: None,
            missing_name: false,
        }
    }

    fn choice(&self, cx: &App) -> ThreadChoice {
        ThreadChoice {
            name: self.name.read(cx).value().trim().to_owned(),
            slowmode: self.slowmode.map(|i| SLOWMODE[i].0),
            archive: ARCHIVE[self.archive].0,
            private: self.private,
        }
    }

    fn pick(&mut self, open: Open, value: String, cx: &mut Context<Self>) {
        let Ok(i) = value.parse::<usize>() else { return };
        match open {
            Open::Slowmode => self.slowmode = Some(i),
            Open::Archive => self.archive = i,
        }
        self.open = None;
        cx.notify(); // lint-allow(global-notify): notifies the form entity, which draws only the open dialog's fields
    }

    fn select(&self, open: Open, labels: &[&str], chosen: usize, cx: &mut Context<Self>) -> Div {
        let is_open = self.open == Some(open);
        let trigger = ui::Select::new(SharedString::from(format!("thread-select-{}", open as u8)), None, labels[chosen].to_owned(), is_open, cx).on_click(cx.listener(move |this, _, _, cx| {
            this.open = if this.open == Some(open) { None } else { Some(open) };
            cx.notify(); // lint-allow(global-notify): notifies the form entity, which draws only the open dialog's fields
        }));
        let list = is_open.then(|| {
            let options: Vec<(String, String)> = labels.iter().enumerate().map(|(i, l)| (i.to_string(), (*l).to_owned())).collect();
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
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("ThreadForm");
        let focus = self.name.read(cx).focus_handle(cx);
        let name = ui::Field::new("Thread Name", cx)
            .child(ui::Input::new("thread-name", Input::new(&self.name).appearance(false), &focus).error(self.missing_name))
            .children(self.missing_name.then(|| ui::FieldError::new("Thread Name is required", cx)));
        let private = (self.privacy != Privacy::Hidden).then(|| {
            let locked = self.privacy == Privacy::Only;
            let row = ui::toggle_row("thread-private", "Private Thread", Some("Only people you invite and moderators can see".into()), self.private, window, cx);
            let row = match locked {
                true => row.disabled(true),
                false => row.on_click(cx.listener(|this, _, _, cx| {
                    this.private = !this.private;
                    cx.notify(); // lint-allow(global-notify): notifies the form entity, which draws only the open dialog's fields
                })),
            };
            ui::col().gap_2().child(row).children(self.private.then(|| ui::FieldDescription::new("You can invite new people by @mentioning them.", None, cx)))
        });
        let slowmode = self.slowmode.map(|chosen| {
            let labels = SLOWMODE.map(|(_, label)| label);
            ui::Field::new("Slowmode", cx)
                .child(self.select(Open::Slowmode, &labels, chosen, cx))
                .child(ui::FieldDescription::new("Members will be restricted to sending one message per this interval, unless they have the Bypass Slowmode permission.", None, cx))
        });
        let archive = ui::Field::new("Hide After Inactivity", cx)
            .child(self.select(Open::Archive, &ARCHIVE.map(|(_, label)| label), self.archive, cx))
            .child(ui::FieldDescription::new("Threads will not show in the channel list after being inactive for the specified duration.", None, cx));
        ui::col().gap_4().child(name).children(private).children(slowmode).child(archive)
    }
}

type OnConfirm = Box<dyn Fn(&mut Waffle, ThreadChoice, &mut Window, &mut Context<Waffle>)>;

// What a form's dialog says and does; kept so a refused confirm can open it again.
struct Ask {
    title: &'static str,
    confirm: &'static str,
    on_confirm: OnConfirm,
}

impl Waffle {
    // Discord's Edit Thread, from the thread menu: what the thread has now, sent only where it changed.
    pub(crate) fn open_edit_thread(&mut self, thread: Channel, window: &mut Window, cx: &mut Context<Self>) {
        let meta = thread.thread.clone().unwrap_or_default();
        let archive = if meta.archive_after == 0 { DEFAULT_ARCHIVE } else { meta.archive_after };
        let form = cx.new(|cx| ThreadForm::new(&thread.name, Some(thread.props.slowmode), archive, Privacy::Hidden, window, cx));
        let ask = std::rc::Rc::new(Ask {
            title: "Edit Thread",
            confirm: "Save",
            on_confirm: Box::new(move |this, choice, _, cx| this.save_thread(&thread, &meta, choice, cx)),
        });
        self.present_thread_form(ask, form, cx);
    }

    // Discord's Create Thread from a channel, with the Private Thread switch where we may make either kind.
    pub(crate) fn open_create_thread(&mut self, channel: Channel, window: &mut Window, cx: &mut Context<Self>) {
        let (public, private) = (self.can_in(&channel.id, perm::CREATE_PUBLIC_THREADS), self.can_in(&channel.id, perm::CREATE_PRIVATE_THREADS));
        let privacy = match (public, private) {
            (true, true) => Privacy::Choice,
            (false, true) => Privacy::Only,
            _ => Privacy::Hidden,
        };
        if !public && !private {
            return;
        }
        let archive = if channel.props.archive_after == 0 { DEFAULT_ARCHIVE } else { channel.props.archive_after };
        let form = cx.new(|cx| ThreadForm::new("", None, archive, privacy, window, cx));
        let ask = std::rc::Rc::new(Ask {
            title: "Create Thread",
            confirm: "Create Thread",
            on_confirm: Box::new(move |this, choice, window, cx| this.start_thread(&channel, choice, window, cx)),
        });
        self.present_thread_form(ask, form, cx);
    }

    fn present_thread_form(&mut self, ask: std::rc::Rc<Ask>, form: Entity<ThreadForm>, cx: &mut Context<Self>) {
        let (again, view) = (ask.clone(), form.clone());
        self.confirm(ask.title, "", ask.confirm, move |this, window, cx| {
            let choice = view.read(cx).choice(cx);
            if choice.name.is_empty() {
                view.update(cx, |form, cx| {
                    form.missing_name = true;
                    cx.notify(); // lint-allow(global-notify): notifies the form entity, which draws only the open dialog's fields
                });
                return this.present_thread_form(again.clone(), view.clone(), cx);
            }
            (again.on_confirm)(this, choice, window, cx)
        }, cx);
        if let Some(dialog) = &mut self.dialog {
            dialog.danger = false;
        }
        self.set_dialog_view(form.into());
    }

    fn save_thread(&mut self, thread: &Channel, meta: &crate::discord::ThreadMeta, choice: ThreadChoice, cx: &mut Context<Self>) {
        let body = edit_body(thread, meta, &choice);
        if body.as_object().is_some_and(|b| b.is_empty()) {
            return;
        }
        let ThreadChoice { name, slowmode, archive, .. } = choice;
        self.channel_optimistic(&thread.id, Method::PATCH, body, move |c| {
            c.name = name.clone();
            if let Some(slowmode) = slowmode {
                c.props.slowmode = slowmode;
            }
            if let Some(meta) = c.thread.as_mut() {
                meta.archive_after = archive;
            }
        }, cx);
    }

    fn start_thread(&mut self, channel: &Channel, choice: ThreadChoice, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        let guild_id = self.guild_id.clone().unwrap_or_default();
        let (path, body) = (format!("/channels/{}/threads", channel.id), create_body(&choice));
        cx.spawn_in(window, async move |this, cx| {
            let created = client.call(Method::POST, path, Some(body)).await;
            this.update_in(cx, |this, window, cx| match created.ok().and_then(|t| crate::discord::parse_thread(&t, &guild_id)) {
                Some(mut thread) => {
                    if let Some(meta) = thread.thread.as_mut() {
                        meta.joined = true;
                    }
                    this.on_event(crate::discord::Event::ChannelUpsert { guild_id: guild_id.clone(), channel: thread.clone() }, cx);
                    this.open_channel(thread, window, cx);
                }
                None => this.show_toast("Couldn't create the thread", cx),
            })
            .ok();
        })
        // lint-allow(detached-task): ends when Discord answers the request, and holds only a WeakEntity.
        .detach();
    }
}

// The PATCH for an edit: only what changed, so an untouched thread sends nothing.
fn edit_body(thread: &Channel, meta: &crate::discord::ThreadMeta, choice: &ThreadChoice) -> Value {
    let mut body = serde_json::Map::new();
    if choice.name != thread.name {
        body.insert("name".into(), json!(choice.name));
    }
    if choice.slowmode.is_some_and(|s| s != thread.props.slowmode) {
        body.insert("rate_limit_per_user".into(), json!(choice.slowmode));
    }
    let current = if meta.archive_after == 0 { DEFAULT_ARCHIVE } else { meta.archive_after };
    if choice.archive != current {
        body.insert("auto_archive_duration".into(), json!(choice.archive));
    }
    Value::Object(body)
}

fn create_body(choice: &ThreadChoice) -> Value {
    json!({ "name": choice.name, "type": if choice.private { PRIVATE_THREAD } else { PUBLIC_THREAD }, "auto_archive_duration": choice.archive })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discord::ThreadMeta;

    fn thread(name: &str, slowmode: u32) -> Channel {
        crate::discord::parse_thread(&json!({ "id": "1", "type": 11, "name": name, "rate_limit_per_user": slowmode }), "g").expect("a thread")
    }

    fn choice(name: &str, slowmode: Option<u32>, archive: u32, private: bool) -> ThreadChoice {
        ThreadChoice { name: name.into(), slowmode, archive, private }
    }

    #[test]
    fn an_untouched_edit_sends_nothing() {
        let meta = ThreadMeta { archive_after: 1440, ..Default::default() };
        assert_eq!(edit_body(&thread("movie", 5), &meta, &choice("movie", Some(5), 1440, false)), json!({}));
    }

    #[test]
    fn an_edit_sends_only_what_changed() {
        let meta = ThreadMeta { archive_after: 1440, ..Default::default() };
        let body = edit_body(&thread("movie", 0), &meta, &choice("movie night", Some(0), 10080, false));
        assert_eq!(body, json!({ "name": "movie night", "auto_archive_duration": 10080 }));
        assert_eq!(edit_body(&thread("movie", 0), &meta, &choice("movie", Some(21600), 1440, false)), json!({ "rate_limit_per_user": 21600 }));
    }

    #[test]
    fn a_private_thread_is_type_twelve() {
        assert_eq!(create_body(&choice("review", None, 1440, true)), json!({ "name": "review", "type": 12, "auto_archive_duration": 1440 }));
        assert_eq!(create_body(&choice("review", None, 60, false))["type"], 11);
    }
}
