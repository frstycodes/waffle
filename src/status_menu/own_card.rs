//! You, at the top of the status menu: your face, name and username, which open your profile.
use gpui_kit::{AnyElement, ClickEvent, Context, div, prelude::*};

use crate::{
    Waffle,
    layout::decorated_avatar,
    palette,
    ui::{self, Squircle},
};

impl Waffle {
    pub(super) fn status_card(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let me = self.me.clone()?;
        let face = decorated_avatar(&me.avatar, me.decoration.as_deref(), ui::AVATAR_LG, self.my_mark().map(Into::into), palette::surface(palette::Level::Overlay, cx));
        let shown = crate::streamer_mode::display_name(&me.name, &me.username).into_owned();
        let username = if me.username.is_empty() { me.name.clone() } else { me.username.clone() };
        let row = ui::Item::new("status-me", shown.clone(), cx)
            .squircle(ui::RADIUS_MD)
            .p_2()
            .gap_2p5()
            .lead(face)
            .title_element(ui::truncating("status-me-name", shown))
            .subtitle(div().w_full().text_color(palette::muted(cx)).child(ui::line(crate::streamer_mode::username(&username).into_owned())))
            .on_hover(self.row_hover(None, cx))
            .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                this.status_menu = false;
                this.open_profile(me.clone(), e.position(), cx);
                cx.notify(); // lint-allow(global-notify): closing the menu also unlights the user panel under it
            }));
        Some(row.into_any_element())
    }
}
