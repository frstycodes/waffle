// The audit log page: its filters, the entries as rows that open to show what changed, and Load more.
use gpui_kit::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled,
    div, px,
};

use crate::ui::Icon;
use crate::{
    Waffle,
    icons::Glyph,
    palette,
    ui::{self, Notice},
};

use super::super::{
    audit::{self, Directory},
    finder::Find,
    view::{loading_rows, sentence_spans, snowflake_time},
};

// An audit entry's detail lines hang under its title: indented past the icon.
const DETAIL_INDENT: f32 = 30.;
// The width of a numbered change's number.
const NUMBER_WIDTH: f32 = 24.;

impl Waffle {
    pub(super) fn ss_audit_page(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(view) = self.server_settings.as_ref() else { return Vec::new() };
        let a = &view.lists.audit;
        let filters = ui::row()
            .items_stretch()
            .gap_3()
            .child(div().flex_1().child(ui::Field::new("Filter by User", cx).child(self.audit_finder(Find::AuditUser, cx))))
            .child(div().flex_1().child(ui::Field::new("Filter by Action", cx).child(self.audit_finder(Find::AuditAction, cx))));
        let mut out = vec![filters.into_any_element()];
        if let Some(error) = &a.error {
            let retry = ui::Button::retry("ss-audit-retry").on_click(cx.listener(|this, _, _, cx| this.load_more_audit(cx)));
            out.push(ui::Alert::with_actions(Notice::Danger, Glyph::WarningCircle, "This is Awkward", format!("We broke something. Come back later. {error}"), ui::row().justify_end().child(retry), cx).into_any_element());
        }
        if a.entries.is_empty() && a.loading {
            out.push(loading_rows());
            return out;
        }
        if a.entries.is_empty() && a.error.is_none() {
            out.push(ui::Empty::new("ss-audit-none", crate::mascot::Mood::Idle, "No Logs Yet", "Once moderators begin moderating, you can moderate the moderation here.", cx).into_any_element());
            return out;
        }
        let rows: Vec<AnyElement> = a.entries.iter().enumerate().map(|(i, e)| self.ss_audit_row(e, &a.names, a.open.contains(&e.id), i > 0, cx)).collect();
        out.push(ui::Card::new(cx).id("ss-audit").children(rows).into_any_element());
        if a.next.is_some() {
            out.push(ui::row().items_stretch().justify_center().child(ui::Button::new("ss-audit-more").variant(ui::ButtonVariant::Secondary).loading(a.loading.then_some("Loading")).child("Load more").on_click(cx.listener(|this, _, _, cx| this.load_more_audit(cx)))).into_any_element());
        }
        out
    }

    fn ss_audit_row(&self, e: &audit::Entry, names: &Directory, open: bool, line: bool, cx: &mut Context<Self>) -> AnyElement {
        let (glyph, ink) = match audit::tone(e.action) {
            audit::Tone::Create => (Glyph::PlusCircle, palette::status_in(crate::discord::Status::Online, cx)),
            audit::Tone::Update => (Glyph::Pen, palette::muted(cx)),
            audit::Tone::Delete => (Glyph::MinusBold, palette::danger_ink(cx)),
        };
        let details = audit::lines(e, names);
        let id = e.id.clone();
        let chevron = (!details.is_empty()).then(|| div().text_color(palette::muted(cx)).child(Icon::new(if open { Glyph::ChevronDown } else { Glyph::ChevronRight }).size(ui::ICON_MD)));
        let head = ui::row()
            .items_start()
            .gap_3()
            .w_full()
            .child(div().pt_0p5().text_color(ink).flex_none().child(Icon::new(glyph).size(ui::ICON_LG)))
            .children(e.user_id.as_ref().and_then(|id| names.faces.get(id)).map(|face| ui::Avatar::new(face.clone(), ui::AVATAR_XS).flex_none()))
            .child(ui::col().min_h_0().flex_1().gap_0p5().child(sentence_spans(&audit::sentence(e, names), cx)).child(div().text_size(ui::TEXT_XS).text_color(palette::muted(cx)).child(snowflake_time(&e.id))))
            .children(chevron);
        let body = open.then(|| {
            let numbered = details.len() > 1;
            ui::col().pl(px(DETAIL_INDENT)).pt_2().gap_1().children(details.into_iter().enumerate().map(|(i, line)| {
                let number = numbered.then(|| div().w(px(NUMBER_WIDTH)).flex_none().text_color(palette::muted(cx)).child(format!("{}.", i + 1)));
                let under = line.under.into_iter().map(|name| div().text_color(palette::muted(cx)).child(name));
                ui::row().items_start().text_size(ui::TEXT_SM).children(number).child(ui::col().flex_1().child(sentence_spans(&line.words, cx)).children(under))
            }))
        });
        let entry_id = e.id.clone();
        let row = ui::Item::setting(SharedString::from(format!("ss-audit-{}", e.id)), line, cx).flex_nowrap().flex_col().flex_nowrap().items_stretch().child(head).children(body).on_mouse_down(gpui_kit::MouseButton::Right, cx.listener(move |this, event: &gpui_kit::MouseDownEvent, _, cx| {
            let id = entry_id.clone();
            this.open_menu(event.position, vec![crate::menu::item("Copy ID", move |this, _, cx| this.copy_text(id.clone(), cx)).icon(Glyph::Id).entry()], cx);
        }));
        ui::settings_choice(row, cx)
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(l) = this.lists()
                    && !l.audit.open.remove(&id) {
                        l.audit.open.insert(id.clone());
                    }
                cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
            }))
            .into_any_element()
    }
}
