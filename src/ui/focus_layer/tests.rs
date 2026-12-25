// A composer with a dialog over it, and a list open in the dialog: whose key is it, and where the keyboard goes after.
use gpui_kit::{AppContext, Context, Entity, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Render, StatefulInteractiveElement, Styled, TestAppContext, VisualTestContext, Window, div, prelude::FluentBuilder, px};

use crate::ui;

struct Host {
    root: FocusHandle,
    composer: FocusHandle,
    dialog: bool,
    // The dialog's action can't be undone.
    danger: bool,
    list: bool,
    confirmed: usize,
    sent: usize,
    picked: usize,
}

impl Host {
    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" => self.dialog = false,
            "enter" if self.dialog && !self.danger && ui::Dialog::at_rest(window, cx) => {
                self.confirmed += 1;
                self.dialog = false;
            }
            _ => return,
        }
        cx.notify();
    }
}

impl Render for Host {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        ui::note_focus(window, cx);
        let this = cx.entity().downgrade();
        let list = self.list.then(|| {
            let rows = ["One", "Two", "Three"].iter().enumerate().map(|(i, name)| {
                ui::DropdownMenuItem::new(("row", i), cx).child(*name).on_click(cx.listener(move |this, _, _, cx| {
                    (this.picked, this.list) = (i + 1, false);
                    cx.notify();
                })).into_any_element()
            });
            let rows = rows.collect();
            let close = this.clone();
            ui::menu_dropdown("list", 40., ui::Align::Start, rows, move |_, cx| {
                close.update(cx, |this, cx| {
                    this.list = false;
                    cx.notify();
                }).ok();
            }, cx)
        });
        let dialog = self.dialog.then(|| {
            let cancel = ui::Button::new("cancel").autofocus(self.danger).child("Cancel").on_click(cx.listener(|this, _, _, cx| {
                this.dialog = false;
                cx.notify();
            }));
            let confirm = ui::Button::new("confirm").child("Leave").on_click(cx.listener(|this, _, _, cx| {
                (this.dialog, this.confirmed) = (false, this.confirmed + 1);
                cx.notify();
            }));
            let body = ui::DialogContent::new().child(cancel).child(confirm).child(div().relative().h_10().children(list));
            let card = ui::Dialog::new("dialog", 300., body, window, cx);
            ui::Dialog::modal(div().id("backdrop").absolute().inset_0(), card, cx)
        });
        let composer = div().track_focus(&self.composer).tab_index(0).h_10().w(px(200.)).on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
            if e.keystroke.key == "enter" {
                this.sent += 1;
                cx.stop_propagation();
            }
        }));
        div().size_full().track_focus(&self.root).on_key_down(cx.listener(Self::on_key)).child(composer).when_some(dialog, |d, dialog| d.child(dialog))
    }
}

fn host(cx: &mut TestAppContext) -> (Entity<Host>, &mut VisualTestContext) {
    cx.update(gpui_kit::component::init);
    let mut made = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let host = cx.new(|cx| Host { root: cx.focus_handle(), composer: cx.focus_handle(), dialog: false, danger: false, list: false, confirmed: 0, sent: 0, picked: 0 });
        made = Some(host.clone());
        gpui_kit::component::Root::new(host, window, cx)
    });
    let host = made.expect("the window builds its view at once");
    cx.update(|window, cx| host.read(cx).composer.clone().focus(window, cx));
    cx.run_until_parked();
    (host, cx)
}

fn set(host: &Entity<Host>, cx: &mut VisualTestContext, change: impl FnOnce(&mut Host)) {
    host.update(cx, |host, cx| {
        change(host);
        cx.notify();
    });
    cx.run_until_parked();
}

fn composing(host: &Entity<Host>, cx: &mut VisualTestContext) -> bool {
    // The app draws inside an update, whose end releases what the frame dropped (a closed layer). The test platform draws
    // at the end of one instead, so that waits for the next.
    cx.update(|_, _| {});
    cx.update(|window, cx| host.read(cx).composer.is_focused(window))
}

// What has the keyboard clicks as the key comes back up.
fn press_enter(cx: &mut VisualTestContext) {
    cx.simulate_keystrokes("enter");
    cx.simulate_event(gpui_kit::KeyUpEvent { keystroke: gpui_kit::Keystroke::parse("enter").expect("a key") });
    cx.run_until_parked();
}

#[gpui_kit::test]
fn enter_confirms_the_dialog_in_front_and_never_sends_the_draft(cx: &mut TestAppContext) {
    let (host, cx) = host(cx);
    set(&host, cx, |h| h.dialog = true);
    cx.simulate_keystrokes("enter");
    assert_eq!(host.read_with(cx, |h, _| (h.confirmed, h.sent, h.dialog)), (1, 0, false));
    cx.run_until_parked();
    assert!(composing(&host, cx), "the keyboard goes back to the composer");
    cx.simulate_keystrokes("enter");
    assert_eq!(host.read_with(cx, |h, _| (h.confirmed, h.sent)), (1, 1));
}

#[gpui_kit::test]
fn a_destructive_dialog_starts_on_cancel(cx: &mut TestAppContext) {
    let (host, cx) = host(cx);
    set(&host, cx, |h| (h.dialog, h.danger) = (true, true));
    press_enter(cx);
    assert_eq!(host.read_with(cx, |h, _| (h.confirmed, h.sent, h.dialog)), (0, 0, false));
    assert!(composing(&host, cx), "the keyboard goes back to the composer");
}

#[gpui_kit::test]
fn a_destructive_dialog_confirms_only_from_its_button(cx: &mut TestAppContext) {
    let (host, cx) = host(cx);
    set(&host, cx, |h| (h.dialog, h.danger) = (true, true));
    cx.simulate_keystrokes("tab");
    press_enter(cx);
    assert_eq!(host.read_with(cx, |h, _| (h.confirmed, h.sent, h.dialog)), (1, 0, false));
}

#[gpui_kit::test]
fn tab_stays_in_the_dialog(cx: &mut TestAppContext) {
    let (host, cx) = host(cx);
    set(&host, cx, |h| h.dialog = true);
    for _ in 0..5 {
        cx.simulate_keystrokes("tab");
        assert!(cx.update(|window, cx| ui::Dialog::has_keyboard(window, cx)));
        assert!(!composing(&host, cx));
    }
}

#[gpui_kit::test]
fn escape_closes_the_list_then_the_dialog(cx: &mut TestAppContext) {
    let (host, cx) = host(cx);
    set(&host, cx, |h| h.dialog = true);
    set(&host, cx, |h| h.list = true);
    cx.simulate_keystrokes("escape");
    assert_eq!(host.read_with(cx, |h, _| (h.list, h.dialog)), (false, true));
    cx.run_until_parked();
    cx.simulate_keystrokes("escape");
    assert_eq!(host.read_with(cx, |h, _| (h.list, h.dialog)), (false, false));
    cx.run_until_parked();
    assert!(composing(&host, cx));
}

#[gpui_kit::test]
fn arrows_move_through_the_list_and_enter_picks(cx: &mut TestAppContext) {
    let (host, cx) = host(cx);
    set(&host, cx, |h| (h.dialog, h.list) = (true, true));
    cx.simulate_keystrokes("down down");
    press_enter(cx);
    assert_eq!(host.read_with(cx, |h, _| (h.picked, h.list, h.confirmed, h.sent)), (2, false, 0, 0));
}
