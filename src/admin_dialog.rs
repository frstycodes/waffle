// The one slot for a server-administration dialog (Security Actions, Report a Raid, duplicating a channel, …).
// Each is an entity with its own state, so an answer that lands after its dialog closed finds nobody to tell.
use gpui_kit::{
    AnyElement, AnyView, App, Context, Div, Entity, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, ParentElement, SharedString, StatefulInteractiveElement, Styled, WeakEntity, Window, div, prelude::FluentBuilder as _,
};

use crate::{Waffle, palette, ui};

// How far under its trigger a dialog's dropdown opens.
const DROP: f32 = 40.;
// How far a control that can't be used fades.
pub(crate) const RESTING: f32 = 0.5;

pub(crate) struct AdminDialog {
    view: AnyView,
    width: f32,
}

impl Waffle {
    pub(crate) fn open_admin_dialog(&mut self, view: impl Into<AnyView>, width: f32, cx: &mut Context<Self>) {
        self.menu = None;
        self.admin_dialog = Some(AdminDialog { view: view.into(), width });
        self.redraw_overlays(cx);
    }

    pub(crate) fn close_admin_dialog(&mut self, cx: &mut Context<Self>) {
        if self.admin_dialog.take().is_some() {
            self.redraw_overlays(cx);
        }
    }

    // The open dialog's own state, when it is a `V`.
    pub(crate) fn admin_form<V: 'static>(&self) -> Option<Entity<V>> {
        self.admin_dialog.as_ref()?.view.clone().downcast().ok()
    }

    pub(crate) fn render_admin_dialog(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let dialog = self.admin_dialog.as_ref()?;
        let body = ui::DialogContent::new()
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
                if e.keystroke.key == "escape" {
                    this.leave_admin_dialog(cx);
                    cx.stop_propagation();
                }
            }))
            .child(dialog.view.clone());
        let backdrop = div().id("admin-dialog-backdrop").absolute().inset_0().occlude().on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.leave_admin_dialog(cx)));
        Some(ui::Dialog::modal(backdrop, ui::Dialog::new("admin-dialog", dialog.width, body, window, cx), cx))
    }
}

// Closes the dialog from inside its own view.
pub(crate) fn close(waffle: &WeakEntity<Waffle>, cx: &mut App) {
    waffle.update(cx, |this, cx| this.close_admin_dialog(cx)).ok();
}

// A dialog's title over its one muted line.
pub(crate) fn head(title: impl Into<SharedString>, body: impl Into<SharedString>, cx: &App) -> Div {
    let body: SharedString = body.into();
    ui::col()
        .gap_1()
        .child(crate::menu::dialog::confirm_title(title, false, cx))
        .when(!body.is_empty(), |d| d.child(div().text_size(ui::TEXT_SM).line_height(ui::LINE_SM).text_color(palette::muted(cx)).child(body)))
}

// Cancel and the action. `ready` is off until there is something to do; `busy` names what is under way.
pub(crate) fn actions<V: 'static>(waffle: &WeakEntity<Waffle>, label: impl Into<SharedString>, variant: ui::ButtonVariant, ready: bool, busy: Option<&'static str>, run: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static, cx: &mut Context<V>) -> Div {
    let waffle = waffle.clone();
    ui::DialogFooter::new()
        .child(ui::Button::new("admin-dialog-cancel").variant(ui::ButtonVariant::Secondary).autofocus(variant == ui::ButtonVariant::Destructive).child("Cancel").on_click(move |_, _, cx| close(&waffle, cx)))
        .child(ui::Button::new("admin-dialog-confirm").variant(variant).disabled(!ready || busy.is_some()).loading(busy).child(label.into()).on_click(cx.listener(move |this, _, window, cx| run(this, window, cx))))
}

// A select inside a dialog's own view: its trigger, and the options while it is open.
#[allow(clippy::too_many_arguments)]
pub(crate) fn select<V: 'static>(id: &'static str, options: &[(String, String)], chosen: &str, placeholder: &str, open: bool, toggle: impl Fn(&mut V, bool) + Clone + 'static, pick: impl Fn(&mut V, String, &mut Context<V>) + Clone + 'static, cx: &mut Context<V>) -> Div {
    let label = options.iter().find(|(id, _)| id == chosen).map(|(_, name)| name.clone());
    let unset = label.is_none();
    let press = toggle.clone();
    let trigger = ui::Select::new(id, None, label.unwrap_or_else(|| placeholder.to_owned()), open, cx).when(unset, |c| c.text_color(palette::faint(cx))).on_click(cx.listener(move |this, _, _, cx| {
        press(this, !open);
        cx.notify();
    }));
    let list = open.then(|| {
        let (chooser, closer) = (cx.weak_entity(), cx.weak_entity());
        let (choose, dismiss) = (toggle.clone(), toggle);
        let on_pick = move |value: String, _: &mut Window, cx: &mut App| {
            chooser
                .update(cx, |this, cx| {
                    choose(this, false);
                    pick(this, value, cx);
                    cx.notify();
                })
                .ok();
        };
        let on_dismiss = move |_: &mut Window, cx: &mut App| {
            closer
                .update(cx, |this, cx| {
                    dismiss(this, false);
                    cx.notify();
                })
                .ok();
        };
        ui::Select::options(SharedString::from(format!("{id}-options")), options, chosen, DROP, on_pick, on_dismiss, cx)
    });
    div().relative().w_full().child(trigger).children(list)
}

// A switch row in a dialog: its title and line, the switch at the end; `locked` dims it and explains itself.
pub(crate) fn switch_row<V: 'static>(id: &'static str, title: &'static str, detail: &'static str, on: bool, locked: Option<&'static str>, flip: impl Fn(&mut V) + 'static, cx: &mut Context<V>) -> AnyElement {
    let text = ui::col().flex_1().gap_0p5().child(div().text_color(palette::strong(cx)).child(title)).child(div().text_size(ui::TEXT_XS).line_height(ui::LINE_XS).text_color(palette::muted(cx)).child(detail));
    let switch = ui::Switch::new(SharedString::from(format!("{id}-switch"))).checked(on);
    let row = ui::row().id(id).items_start().gap_4().child(text).child(div().flex_none().child(switch));
    match locked {
        Some(why) => row.opacity(RESTING).tooltip(move |window, cx| ui::Tooltip::new(why).build(window, cx)).into_any_element(),
        None => row
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                flip(this);
                cx.notify();
            }))
            .into_any_element(),
    }
}

// A refusal said in the dialog that asked, or in a toast when it has closed since.
pub(crate) fn refused<V: 'static>(view: &WeakEntity<V>, error: String, tell: impl FnOnce(&mut V, SharedString), waffle: &mut Waffle, cx: &mut Context<Waffle>) {
    waffle.tell_dialog(view, error, tell, cx);
}

impl Waffle {
    fn tell_dialog<V: 'static>(&mut self, view: &WeakEntity<V>, error: String, tell: impl FnOnce(&mut V, SharedString), cx: &mut Context<Self>) {
        let said = view.update(cx, |form, cx| {
            tell(form, error.clone().into());
            cx.notify(); // lint-allow(global-notify): notifies the dialog's own entity, not Waffle
        });
        if said.is_err() {
            self.show_toast(error, cx);
        }
    }
}
