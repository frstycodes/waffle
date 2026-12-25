// The ban confirm (design/menus.html#confirms): Discord's layout, a reason then how much history to delete,
// in Waffle's words. The user menu, Mod View, a member row in Server settings and a bulk selection all open it.
use std::rc::Rc;

use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::{App, Context, Div, Entity, Focusable, SharedString, Window, div, prelude::*};

use crate::Waffle;
use crate::server_settings::api;
use crate::ui::prelude::*;

const REASONS: [&str; 4] = [
    "Spam or suspicious account",
    "Compromised or hacked account",
    "Breaking server rules",
    "Other",
];
const OTHER: usize = 3;
// Discord's limit on the Other box.
const REASON_MAX: usize = 512;
// Discord's seven spans in seconds; Last hour is its default.
const SPANS: [(&str, u32); 7] = [
    ("Don't delete", 0),
    ("Last hour", 3_600),
    ("Last 6 hours", 21_600),
    ("Last 12 hours", 43_200),
    ("Last 24 hours", 86_400),
    ("Last 3 days", 259_200),
    ("Last 7 days", 604_800),
];
const DEFAULT_SPAN: usize = 1;
// The trigger's height, which the open list sits under.
const SELECT_H: f32 = 40.;

// Where a preview of the form starts.
pub(crate) enum BanStart {
    Single,
    Other(&'static str),
    // A bulk ban confirmed with no reason picked.
    Missing,
}

#[derive(Clone, Copy, PartialEq)]
enum Open {
    Reason,
    History,
}

// What the confirm sends: seconds of history to delete and the audit-log reason.
pub(crate) struct BanChoice {
    pub seconds: u32,
    pub reason: Option<String>,
}

pub(crate) struct BanDialog {
    whose: SharedString,
    // Discord insists on a reason only for a bulk ban.
    reason_required: bool,
    reason: Option<usize>,
    other: Entity<TextareaState>,
    span: usize,
    open: Option<Open>,
    missing: bool,
}

impl BanDialog {
    fn new(
        whose: String,
        reason_required: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let other =
            cx.new(|cx| TextareaState::new(window, cx).placeholder("Shows in the audit log"));
        cx.observe(&other, |_, _, cx| cx.notify()).detach(); // lint-allow(detached-task): the observation ends with the dialog that owns the field
        Self {
            whose: whose.into(),
            reason_required,
            reason: None,
            other,
            span: DEFAULT_SPAN,
            open: None,
            missing: false,
        }
    }

    // The form part-filled, as the design page shows it.
    pub(crate) fn preview(start: BanStart, window: &mut Window, cx: &mut Context<Self>) -> Self {
        match start {
            BanStart::Single => Self::new("Wren's".into(), false, window, cx),
            BanStart::Other(text) => {
                let mut dialog = Self::new("Wren's".into(), false, window, cx);
                dialog.reason = Some(OTHER);
                dialog
                    .other
                    .update(cx, |state, cx| state.set_value(text, window, cx));
                dialog
            }
            BanStart::Missing => Self {
                missing: true,
                ..Self::new("their".into(), true, window, cx)
            },
        }
    }

    // None while a required reason is still missing.
    fn choice(&self, cx: &App) -> Option<BanChoice> {
        let reason = match self.reason {
            Some(OTHER) => Some(
                self.other
                    .read(cx)
                    .value()
                    .chars()
                    .take(REASON_MAX)
                    .collect::<String>(),
            ),
            Some(i) => Some(REASONS[i].to_owned()),
            None => None,
        };
        let reason = reason.filter(|r| !r.trim().is_empty());
        if self.reason_required && reason.is_none() {
            return None;
        }
        Some(BanChoice {
            seconds: SPANS[self.span].1,
            reason,
        })
    }

    fn pick(&mut self, open: Open, value: String, cx: &mut Context<Self>) {
        let Ok(i) = value.parse::<usize>() else {
            return;
        };
        match open {
            Open::Reason => (self.reason, self.missing) = (Some(i), false),
            Open::History => self.span = i,
        }
        self.open = None;
        cx.notify();
    }

    fn select(
        &self,
        open: Open,
        labels: &[&str],
        chosen: Option<usize>,
        placeholder: &str,
        cx: &mut Context<Self>,
    ) -> Div {
        let is_open = self.open == Some(open);
        let value = chosen.map_or(placeholder, |i| labels[i]);
        let trigger = ui::Select::new(
            SharedString::from(format!("ban-select-{}", open as u8)),
            None,
            value.to_owned(),
            is_open,
            cx,
        )
        .when(chosen.is_none(), |c| c.text_color(palette::faint(cx)))
        .invalid(open == Open::Reason && self.missing, cx)
        .on_click(cx.listener(move |this, _, _, cx| {
            this.open = if this.open == Some(open) {
                None
            } else {
                Some(open)
            };
            cx.notify();
        }));
        let list = is_open.then(|| {
            let options: Vec<(String, String)> = labels
                .iter()
                .enumerate()
                .map(|(i, l)| (i.to_string(), (*l).to_owned()))
                .collect();
            let (pick, close) = (cx.weak_entity(), cx.weak_entity());
            let on_choose = move |value: String, _: &mut Window, cx: &mut App| {
                drop(pick.update(cx, |this, cx| this.pick(open, value, cx)))
            };
            let dismiss = move |_: &mut Window, cx: &mut App| {
                close
                    .update(cx, |this, cx| {
                        this.open = None;
                        cx.notify();
                    })
                    .ok();
            };
            ui::Select::options(
                SharedString::from(format!("ban-options-{}", open as u8)),
                &options,
                &chosen.map(|i| i.to_string()).unwrap_or_default(),
                SELECT_H,
                on_choose,
                dismiss,
                cx,
            )
        });
        div().relative().w_full().child(trigger).children(list)
    }
}

impl Render for BanDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("BanDialog");
        let reason = self.select(Open::Reason, &REASONS, self.reason, "Pick a reason", cx);
        let other = (self.reason == Some(OTHER)).then(|| {
            let len = self.other.read(cx).value().chars().count();
            let focus = self.other.read(cx).focus_handle(cx);
            ui::Textarea::new(
                "ban-other",
                Textarea::new(&self.other)
                    .appearance(false)
                    .px_0()
                    .text_size(ui::TEXT_SM),
                &focus,
            )
            .error(len > REASON_MAX)
        });
        let missing = self
            .missing
            .then(|| ui::FieldError::new("Pick a reason first: it goes in the audit log.", cx));
        let history = self.select(
            Open::History,
            &SPANS.map(|(label, _)| label),
            Some(self.span),
            "",
            cx,
        );
        ui::col()
            .gap_4()
            .child(
                ui::Field::marked("Reason", self.reason_required, cx)
                    .child(reason)
                    .children(other)
                    .children(missing),
            )
            .child(
                ui::Field::new(format!("Delete {} messages from", self.whose), cx).child(history),
            )
    }
}

// What a ban dialog says and does; kept so a refused confirm can open it again.
struct BanAsk {
    title: String,
    body: String,
    confirm: String,
    on_ban: Box<OnBan>,
}

type OnBan = dyn Fn(&mut Waffle, BanChoice, &mut Context<Waffle>);

impl Waffle {
    // `whose` names whose messages go ("Mira's", "their"); `on_ban` gets the choice once the confirm is pressed.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn ask_ban_with(
        &mut self,
        title: String,
        body: String,
        whose: String,
        confirm: String,
        reason_required: bool,
        on_ban: impl Fn(&mut Waffle, BanChoice, &mut Context<Waffle>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = cx.new(|cx| BanDialog::new(whose, reason_required, window, cx));
        self.open_ban(
            Rc::new(BanAsk {
                title,
                body,
                confirm,
                on_ban: Box::new(on_ban),
            }),
            view,
            cx,
        );
    }

    fn open_ban(&mut self, ask: Rc<BanAsk>, view: Entity<BanDialog>, cx: &mut Context<Self>) {
        let (again, form) = (ask.clone(), view.clone());
        self.confirm_delete(
            ask.title.clone(),
            ask.body.clone(),
            ask.confirm.clone(),
            move |this, _, cx| {
                let Some(choice) = form.read(cx).choice(cx) else {
                    form.update(cx, |d, cx| {
                        d.missing = true;
                        cx.notify(); // lint-allow(global-notify): notifies the BanDialog entity, which draws only the open dialog's fields
                    });
                    return this.open_ban(again.clone(), form.clone(), cx);
                };
                (again.on_ban)(this, choice, cx)
            },
            cx,
        );
        self.set_dialog_view(view.into());
    }

    pub(crate) fn ask_ban(
        &mut self,
        guild_id: String,
        user_id: String,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let server = self
            .guilds
            .iter()
            .find(|g| g.id == guild_id)
            .map(|g| g.name.clone())
            .unwrap_or_else(|| "the server".into());
        let title = format!("Ban {name} from {server}?");
        let body = format!(
            "{name} is removed now and can't rejoin, even with an invite, until someone unbans them."
        );
        self.ask_ban_with(
            title,
            body,
            format!("{name}'s"),
            format!("Ban {name}"),
            false,
            move |this, choice, cx| {
                let name = name.clone();
                let call = api::ban(&guild_id, &user_id, choice.seconds).reason(choice.reason);
                this.server_call(
                    call,
                    move |this, result, cx| match result {
                        Ok(_) => this.show_toast(format!("'{name}' has been banned from the server."), cx),
                        Err(_) => this.show_failure(format!("Whoops... {name} could not be banned. Please try again!"), cx),
                    },
                    cx,
                );
            },
            window,
            cx,
        );
    }
}

// The bulk confirm pressed with no reason picked: the error it shows.
pub(crate) fn demo_bulk(waffle: &mut Waffle, window: &mut Window, cx: &mut Context<Waffle>) {
    let body =
        "They leave now and can't rejoin with any invite until someone unbans them.".to_owned();
    waffle.ask_ban_with(
        "Ban 3 members?".into(),
        body,
        "their".into(),
        "Ban 3 members".into(),
        true,
        |_, _, _| {},
        window,
        cx,
    );
    waffle.confirm_dialog(window, cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spans_default_to_the_last_hour_and_stay_within_discords_cap() {
        assert_eq!(SPANS[DEFAULT_SPAN], ("Last hour", 3_600));
        assert!(SPANS.iter().all(|(_, s)| *s <= 604_800));
        assert_eq!(REASONS[OTHER], "Other");
    }
}
