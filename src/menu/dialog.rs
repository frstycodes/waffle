// The prompt, confirmation and notice dialogs that menu actions open.
use crate::ui::Icon;
use super::*;

// A dialog's 420px less its padding, the well's and the hit's avatar column.
pub(super) const PREVIEW_COLUMN: f32 = 420. - 48. - 24. - 48.;

// A one-field dialog (nickname, note) or a confirmation (kick, ban, remove friend).
pub struct Dialog {
    title: SharedString,
    body: SharedString,
    confirm: SharedString,
    pub(crate) danger: bool,
    // Leads the title with the warning mark: for what can't be undone.
    warn: bool,
    pub(crate) input: bool,
    // A key that confirms it from anywhere, drawn on the confirm button (D for a message's delete).
    key: Option<&'static str>,
    // The message it acts on, drawn as search draws a hit (Discord's unpin confirm).
    preview: Option<Box<crate::discord::Message>>,
    // A live part of the dialog (the camera preview), drawn under the body.
    view: Option<gpui_kit::AnyView>,
    // Discord's "Protip:" under the preview.
    tip: Option<SharedString>,
    // A muted line under the body.
    note: Option<SharedString>,
    // People the question is about, each on a row under the body: avatar and name.
    people: Vec<(String, SharedString)>,
    // Discord's "Don't ask again": what its box says, whether it's ticked, and what a ticked box does on confirm.
    check: Option<(SharedString, bool, DialogAction)>,
    other: Other,
    on_confirm: OnConfirm,
}

type DialogAction = Rc<dyn Fn(&mut Waffle, &mut Context<Waffle>)>;

// How tall the people a question names may stand before they scroll.
const PEOPLE_MAX: f32 = 200.;

// The button beside the confirm: Cancel, none (a notice the confirm only closes), or a second way through
// (Discord's "No, just disconnect quietly").
pub(super) enum Other {
    Cancel,
    CancelAs(SharedString),
    None,
    Instead(SharedString, OnConfirm),
    // Cancel stays, with one more way through beside it (the leave-site confirm's "Trust This Site").
    CancelOr(SharedString, OnConfirm),
}

// A confirm's title; `warn` leads it with the warning mark.
pub(crate) fn confirm_title(title: impl Into<SharedString>, warn: bool, cx: &App) -> Div {
    ui::row()
        .items_start()
        .gap_2p5()
        .text_size(ui::TEXT_LG)
        .line_height(ui::LINE_LG)
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(palette::strong(cx))
        .when(warn, |d| d.child(div().flex_none().text_color(palette::danger_ink(cx)).child(Icon::new(Glyph::Warning).size(px(WARN_MARK)))))
        // A long question wraps onto a second line instead of running under the dialog's edge.
        .child(div().flex_1().min_w_0().child(title.into()))
}

// The field with its focus ring, which it holds while its dialog is open: the dialog focuses it on open.
pub(super) fn field(cx: &App) -> Div {
    let ring = ui::shadow(palette::accent_soft(cx), 0., 0., 0., 3., false);
    ui::Input::frame(cx).border_color(palette::accent_mark()).shadow(vec![ring])
}

impl Waffle {
    // gpui's window and context ride along with the dialog's five fields.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn prompt(
        &mut self,
        title: impl Into<SharedString>,
        body: impl Into<SharedString>,
        value: &str,
        confirm: impl Into<SharedString>,
        on_confirm: impl Fn(&mut Waffle, String, &mut Window, &mut Context<Waffle>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu = None;
        self.dialog_input.update(cx, |state, cx| {
            state.set_value(value.to_owned(), window, cx);
            state.focus(window, cx);
        });
        self.dialog = Some(Dialog { title: title.into(), body: body.into(), confirm: confirm.into(), danger: false, warn: false, input: true, key: None, preview: None, view: None, tip: None, note: None, people: Vec::new(), check: None, other: Other::Cancel, on_confirm: Rc::new(on_confirm) });
        cx.notify(); // lint-allow(global-notify): the menu and its dialogs are drawn by the root, over the columns
    }

    pub(crate) fn confirm(
        &mut self,
        title: impl Into<SharedString>,
        body: impl Into<SharedString>,
        confirm: impl Into<SharedString>,
        on_confirm: impl Fn(&mut Waffle, &mut Window, &mut Context<Waffle>) + 'static,
        cx: &mut Context<Self>,
    ) {
        self.menu = None;
        let on_confirm = Rc::new(on_confirm);
        self.dialog = Some(Dialog {
            title: title.into(),
            body: body.into(),
            confirm: confirm.into(),
            danger: true,
            warn: false,
            input: false,
            key: None,
            preview: None,
            view: None,
            tip: None,
            note: None,
            people: Vec::new(),
            check: None,
            other: Other::Cancel,
            on_confirm: Rc::new(move |this, _, window, cx| on_confirm(this, window, cx)),
        });
        cx.notify(); // lint-allow(global-notify): the menu and its dialogs are drawn by the root, over the columns
    }

    pub(crate) fn alert(&mut self, title: impl Into<SharedString>, body: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.confirm(title, body, "Okay", |_, _, _| {}, cx);
        if let Some(dialog) = &mut self.dialog {
            dialog.danger = false;
            dialog.other = Other::None;
        }
    }

    // A confirm for a deletion that can't be undone: the title leads with the warning mark.
    pub(crate) fn confirm_delete(
        &mut self,
        title: impl Into<SharedString>,
        body: impl Into<SharedString>,
        confirm: impl Into<SharedString>,
        on_confirm: impl Fn(&mut Waffle, &mut Window, &mut Context<Waffle>) + 'static,
        cx: &mut Context<Self>,
    ) {
        self.confirm(title, body, confirm, on_confirm, cx);
        if let Some(dialog) = &mut self.dialog {
            dialog.warn = true;
        }
    }

    // A confirm whose other button acts too, in place of Cancel.
    pub(crate) fn set_dialog_instead(&mut self, label: impl Into<SharedString>, action: impl Fn(&mut Waffle, &mut Window, &mut Context<Waffle>) + 'static) {
        if let Some(dialog) = &mut self.dialog {
            dialog.other = Other::Instead(label.into(), Rc::new(move |this, _, window, cx| action(this, window, cx)));
        }
    }

    // A notice: one button, which only closes it.
    pub(crate) fn notice(&mut self, title: impl Into<SharedString>, body: impl Into<SharedString>, button: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.confirm(title, body, button, |_, _, _| {}, cx);
        if let Some(dialog) = &mut self.dialog {
            dialog.danger = false;
            dialog.other = Other::None;
        }
    }

    pub(crate) fn confirm_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = self.dialog.take() else { return };
        if let Some((_, true, run)) = &dialog.check {
            run(self, cx);
        }
        let value = self.dialog_input.read(cx).value().to_string();
        (dialog.on_confirm)(self, value, window, cx);
        cx.notify(); // lint-allow(global-notify): a confirmed dialog can run any action, which changes what any column draws
    }

    pub(crate) fn set_dialog_key(&mut self, key: &'static str) {
        if let Some(dialog) = &mut self.dialog {
            dialog.key = Some(key);
        }
    }

    pub(crate) fn set_dialog_view(&mut self, view: gpui_kit::AnyView) {
        if let Some(dialog) = &mut self.dialog {
            dialog.view = Some(view);
        }
    }

    #[cfg(debug_assertions)]
    pub(crate) fn dialog_view(&self) -> Option<gpui_kit::AnyView> {
        self.dialog.as_ref().and_then(|d| d.view.clone())
    }

    pub(crate) fn set_dialog_preview(&mut self, message: crate::discord::Message, tip: impl Into<SharedString>) {
        if let Some(dialog) = &mut self.dialog {
            dialog.preview = Some(Box::new(message));
            dialog.tip = Some(tip.into());
        }
    }

    pub(crate) fn set_dialog_also(&mut self, label: impl Into<SharedString>, action: impl Fn(&mut Waffle, &mut Window, &mut Context<Waffle>) + 'static) {
        if let Some(dialog) = &mut self.dialog {
            dialog.other = Other::CancelOr(label.into(), Rc::new(move |this, _, window, cx| action(this, window, cx)));
        }
    }

    // The dismiss button's label when it isn't "Cancel" (Discord's "Never Mind").
    pub(crate) fn set_dialog_cancel(&mut self, label: impl Into<SharedString>) {
        if let Some(dialog) = &mut self.dialog {
            dialog.other = Other::CancelAs(label.into());
        }
    }

    pub(crate) fn set_dialog_note(&mut self, note: impl Into<SharedString>) {
        if let Some(dialog) = &mut self.dialog {
            dialog.note = Some(note.into());
        }
    }

    // Confirms in the accent rather than the danger ink: for a question that harms nothing.
    pub(crate) fn set_dialog_plain(&mut self) {
        if let Some(dialog) = &mut self.dialog {
            dialog.danger = false;
        }
    }

    // A box under the body ("Don't ask again"); ticked, `run` happens when the dialog is confirmed.
    pub(crate) fn set_dialog_check(&mut self, label: impl Into<SharedString>, run: impl Fn(&mut Waffle, &mut Context<Waffle>) + 'static) {
        if let Some(dialog) = &mut self.dialog {
            dialog.check = Some((label.into(), false, Rc::new(run)));
        }
    }

    pub(crate) fn set_dialog_people(&mut self, people: Vec<(String, SharedString)>) {
        if let Some(dialog) = &mut self.dialog {
            dialog.people = people;
        }
    }

    // The open dialog's title: what a caller that opened one checks before closing it.
    pub(crate) fn dialog_title(&self) -> Option<&SharedString> {
        self.dialog.as_ref().map(|d| &d.title)
    }

    pub(crate) fn dialog_key(&self) -> Option<&'static str> {
        self.dialog.as_ref().and_then(|d| d.key)
    }

    pub(super) fn dialog_other(&self, cx: &mut Context<Self>) -> Vec<ui::Button> {
        // Enter must not confirm what can't be undone, so there it lands on the way out.
        let danger = self.dialog.as_ref().is_some_and(|d| d.danger && !d.input);
        let button = |label: SharedString| ui::Button::new("dialog-cancel").variant(ui::ButtonVariant::Secondary).autofocus(danger).child(label);
        let second = |label: SharedString| {
            ui::Button::new("dialog-other").variant(ui::ButtonVariant::Secondary).child(label).on_click(cx.listener(|this, _, window, cx| {
                let Some(Dialog { other: Other::Instead(_, action) | Other::CancelOr(_, action), .. }) = this.dialog.take() else { return };
                action(this, String::new(), window, cx);
                cx.notify(); // lint-allow(global-notify): the dialog's second action can change what any column draws
            }))
        };
        let dismiss = |label: SharedString| {
            button(label).on_click(cx.listener(|this, _, _, cx| {
                this.dialog = None;
                cx.notify(); // lint-allow(global-notify): the menu and its dialogs are drawn by the root, over the columns
            }))
        };
        let Some(dialog) = self.dialog.as_ref() else { return Vec::new() };
        match &dialog.other {
            Other::None => Vec::new(),
            Other::Cancel => vec![dismiss("Cancel".into())],
            Other::CancelAs(label) => vec![dismiss(label.clone())],
            Other::Instead(label, _) => vec![second(label.clone())],
            Other::CancelOr(label, _) => vec![dismiss("Cancel".into()), second(label.clone())],
        }
    }

    pub(crate) fn render_dialog(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let dialog = self.dialog.as_ref()?;
        let submit = cx.listener(|this, _, window, cx| this.confirm_dialog(window, cx));
        let variant = if dialog.danger { ui::ButtonVariant::Destructive } else { ui::ButtonVariant::Default };
        let preview = dialog.preview.as_deref().map(|m| {
            let ctx = self.row_context(std::slice::from_ref(m), None, false, PREVIEW_COLUMN, cx);
            div().p_3().squircle(ui::RADIUS_LG).bg(palette::surface(palette::Level::Page, cx)).child(crate::chat::search_hit(m, &ctx, cx)).into_any_element()
        });
        // A tall message scrolls, so the buttons under it stay in the window.
        let preview = preview.map(|message| ui::DialogContent::scroll("dialog-preview", [message], window, cx));
        let body = ui::DialogContent::new()
            .child(confirm_title(dialog.title.clone(), dialog.warn, cx))
            .when(!dialog.body.is_empty(), |d| d.child(div().text_size(ui::TEXT_SM).line_height(ui::LINE_SM).text_color(palette::muted(cx)).child(dialog.body.clone())))
            .children(dialog.view.clone())
            .when(!dialog.people.is_empty(), |d| {
                let rows = dialog.people.iter().map(|(avatar, name)| ui::row().gap_2().child(ui::Avatar::new(avatar.clone(), ui::AVATAR_SM)).child(ui::line(name.clone()).text_size(ui::TEXT_SM).text_color(palette::text(cx))));
                // lint-allow(unvirtualized-list): the blocked or ignored people in one voice channel, a few at most
                d.child(ui::ScrollArea::fading("dialog-people", ui::col().gap_2().max_h(px(PEOPLE_MAX)).children(rows), palette::surface(palette::Level::Raised, cx)))
            })
            .children(dialog.check.as_ref().map(|(label, on, _)| {
                let mark = ui::Checkbox::mark(if *on { ui::Check::On } else { ui::Check::Off });
                ui::pressable(ui::row().id("dialog-check"), 1.).gap_2().cursor_pointer().child(mark).child(div().text_size(ui::TEXT_SM).text_color(palette::muted(cx)).child(label.clone())).on_click(cx.listener(|this, _, _, cx| {
                    if let Some((_, on, _)) = this.dialog.as_mut().and_then(|d| d.check.as_mut()) {
                        *on = !*on;
                    }
                    cx.notify(); // lint-allow(global-notify): the menu and its dialogs are drawn by the root, over the columns
                }))
            }))
            .children(dialog.note.clone().map(|note| div().text_size(ui::TEXT_XS).line_height(ui::LINE_XS).text_color(palette::faint(cx)).child(note)))
            .children(preview)
            .children(dialog.tip.clone().map(|tip| {
                div().text_size(ui::TEXT_SM).line_height(ui::LINE_SM).text_color(palette::text(cx)).child(div().font_weight(FontWeight::SEMIBOLD).text_color(palette::positive_ink(cx)).child("Protip:")).child(tip)
            }))
            .when(dialog.input, |d| d.child(field(cx).child(div().flex_1().min_w_0().child(Input::new(&self.dialog_input).appearance(false)))))
            .child(
                ui::row().items_stretch()
                    .justify_end()
                    .gap_2()
                    .children(self.dialog_other(cx))
                    .child(ui::Button::new("dialog-confirm").variant(variant).child(dialog.confirm.clone()).when_some(dialog.key, |b, key| b.children(key.split('+').map(|k| ui::Kbd::new(crate::settings::key_name(k)).translucent(gpui_kit::white())))).on_click(submit)),
            );
        // A question asked by the last one's answer is a new dialog: the keyboard starts over in it.
        let id = SharedString::from(format!("dialog-{}", dialog.title));
        let backdrop = div().id("dialog-backdrop").absolute().inset_0().occlude().on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
            this.dialog = None;
            cx.notify(); // lint-allow(global-notify): the menu and its dialogs are drawn by the root, over the columns
        }));
        Some(ui::Dialog::modal(backdrop, ui::Dialog::new(id, 420., body, window, cx), cx))
    }
}
