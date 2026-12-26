// Dialogs page: the card, its header and footer, and the ban confirm built on it. The flow that opens one is in flows.rs.
use super::*;
use crate::ban::{BanDialog, BanStart};

const WIDTHS: [f32; 3] = [360., 440., 560.];
// The confirm dialog's width in the app (menu/dialog.rs).
const CONFIRM_WIDTH: f32 = 420.;

// The ban form's three states, made once with the window.
pub(super) fn ban_previews(window: &mut Window, cx: &mut App) -> [Entity<BanDialog>; 3] {
    [BanStart::Single, BanStart::Other("Posted the same invite link in every channel"), BanStart::Missing].map(|start| cx.new(|cx| BanDialog::preview(start, window, cx)))
}

// Each state's title, body and confirm, as the app words them.
const BAN_COPY: [(&str, &str, &str); 3] = [
    ("Ban Wren from Night Owls?", "Wren is removed now and can't rejoin, even with an invite, until someone unbans them.", "Ban Wren"),
    ("Ban Wren from Night Owls?", "Wren is removed now and can't rejoin, even with an invite, until someone unbans them.", "Ban Wren"),
    ("Ban 3 members?", "They leave now and can't rejoin with any invite until someone unbans them.", "Ban 3 members"),
];
const BAN_STATES: [&str; 3] = ["Single ban", "Other, with a reason typed", "Bulk ban, confirmed with no reason"];

impl DesignSystem {
    pub(super) fn dialogs(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let card = |i: usize, width: f32, window: &mut Window, cx: &mut Context<Self>| {
            let body = ui::DialogContent::new()
                .child(ui::dialog_header(("ds-dialog-head", i), "Invite friends to Night Shift").lead(ui::server_tile(None, "Night Shift", ui::AVATAR_LG, cx)).subtitle("# general").on_close(|_, _, _| {}))
                .child(div().text_color(palette::muted(cx)).child("Friends who accept will join with the Members role."))
                .child(row().justify_end().child(ui::Button::new(("ds-dialog-cancel", i)).variant(ui::ButtonVariant::Secondary).child("Cancel")).child(ui::Button::new(("ds-dialog-send", i)).child("Send invite")));
            ui::col().gap_1().child(div().text_size(ui::TEXT_XS).text_color(palette::faint(cx)).child(format!("{width}px"))).child(ui::Dialog::sample(("ds-dialog", i), width, body, window, cx))
        };
        ui::col()
            .child(
                section("Dialog", "A card on the raised surface: a header with the thing's name and a close button, a body, a footer with one primary action at its end. Widths come in three sizes.", cx)
                    .child(board(cx).child(row().gap_6().items_start().children(WIDTHS.into_iter().enumerate().map(|(i, w)| card(i, w, window, cx)).collect::<Vec<_>>()))),
            )
            .child(self.ban_confirms(window, cx))
    }

    fn ban_confirms(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let cards: Vec<AnyElement> = self
            .bans
            .iter()
            .zip(BAN_COPY)
            .zip(BAN_STATES)
            .enumerate()
            .map(|(i, ((form, (title, body, confirm)), state))| {
                let content = ui::DialogContent::new()
                    .child(crate::menu::dialog::confirm_title(title, true, cx))
                    .child(div().text_size(ui::TEXT_SM).line_height(ui::LINE_SM).text_color(palette::muted(cx)).child(body))
                    .child(form.clone())
                    .child(ui::row().justify_end().gap_2().child(ui::Button::new(("ds-ban-cancel", i)).variant(ui::ButtonVariant::Secondary).child("Cancel")).child(ui::Button::new(("ds-ban-confirm", i)).variant(ui::ButtonVariant::Destructive).child(confirm)));
                ui::col().gap_1().child(div().text_size(ui::TEXT_XS).text_color(palette::faint(cx)).child(state)).child(ui::Dialog::sample(("ds-ban", i), CONFIRM_WIDTH, content, window, cx)).into_any_element()
            })
            .collect();
        section("Ban confirm", "The confirm dialog with a live form in it: a required reason, Other's box, then how much history to delete. A bulk ban won't go without a reason.", cx)
            .child(board(cx).child(row().gap_6().items_start().flex_wrap().children(cards)))
    }
}
