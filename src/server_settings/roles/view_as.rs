// View Server As Role: from a role's editor, the server is drawn with only that role's permissions (the
// permission checks in `discord::Guild` answer for it), under a banner that exits the preview.
use gpui_kit::{Context, Div, FontWeight, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled, Window};

use crate::server_settings::{access::Page, perms::ADMINISTRATOR};
use crate::{Waffle, icons::Glyph, palette, ui};

// Discord's own line when the role sheet says what the preview will and won't show.
pub const VIEW_AS_NOTE: &str = "This will let you test what actions this role can take and what channels it can see. Only available to Server Owners and Admins.";

impl Waffle {
    // The role editor's button: only owners and administrators may preview a role.
    pub(super) fn view_as_button(&self, guild_id: &str, role_id: &str, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let allowed = self.with_access(guild_id, |me| me.has(ADMINISTRATOR)).unwrap_or(false);
        let (guild_id, role_id) = (guild_id.to_owned(), role_id.to_owned());
        allowed.then(|| {
            ui::Button::new("ss-role-view-as").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).child(gpui_kit::component::Icon::new(Glyph::Eye).size(ui::ICON_MD)).child("View Server As Role").tooltip_text(VIEW_AS_NOTE).on_click(cx.listener(move |this, _, _, cx| this.start_view_as(&guild_id, &role_id, cx)))
        })
    }

    fn start_view_as(&mut self, guild_id: &str, role_id: &str, cx: &mut Context<Self>) {
        if self.server_dirty(cx) {
            return self.show_toast("Save or reset your changes before viewing the server as a role.".to_owned(), cx);
        }
        let Some(guild) = self.guilds.iter_mut().find(|g| g.id == guild_id) else { return };
        guild.viewing_as = Some(vec![role_id.to_owned()]);
        self.server_settings = None;
        cx.notify(); // lint-allow(global-notify): a role's permissions change what every column lists
    }

    fn stop_view_as(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.guild_id.clone() else { return };
        if let Some(guild) = self.guilds.iter_mut().find(|g| g.id == id) {
            guild.viewing_as = None;
        }
        cx.notify(); // lint-allow(global-notify): a role's permissions change what every column lists
    }

    // Back to the role's editor: leaves the preview and opens Roles on that role.
    fn back_to_role_settings(&mut self, role_id: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.guild_id.clone() else { return };
        self.stop_view_as(cx);
        self.open_server_settings(id, window, cx);
        self.open_server_page(Page::Roles, cx);
        if let Some(view) = &mut self.server_settings {
            view.roles.pending_open = Some(role_id);
        }
    }

    // Discord's banner under the channel header while a server is previewed as a role.
    pub(crate) fn view_as_bar(&self, cx: &mut Context<Self>) -> Option<Div> {
        let guild = self.guild()?;
        let roles = guild.viewing_as.as_ref()?;
        let named: Vec<&str> = guild.roles.iter().filter(|r| roles.contains(&r.id)).map(|r| r.name.as_str()).collect();
        let who = if named.is_empty() { "@everyone".to_owned() } else { named.join(", ") };
        let role_id = roles.first().cloned().unwrap_or_default();
        let (fill, ink) = (palette::accent(), palette::on_accent());
        let button = |id: &'static str, label: &'static str| {
            ui::Button::new(id).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::Sm).h_6().px_2p5().border_1().border_color(ink.opacity(0.6)).text_size(ui::TEXT_SM).text_color(ink).font_weight(FontWeight::SEMIBOLD).hover(move |s| s.bg(ink.opacity(0.12))).child(label)
        };
        let back = button("view-as-back", "Back to Roles Settings").on_click(cx.listener(move |this, _, window, cx| this.back_to_role_settings(role_id.clone(), window, cx)));
        let exit = button("view-as-exit", "Exit").on_click(cx.listener(|this, _, _, cx| this.stop_view_as(cx)));
        Some(
            ui::row()
                .flex_none()
                .h_9()
                .px_4()
                .gap_3()
                .bg(fill)
                .text_color(ink)
                .text_size(ui::TEXT_SM)
                .child(ui::row().flex_1().justify_center().gap_3().child(ui::line(format!("You are viewing this server as {who}."))).child(back).child(exit)),
        )
    }
}
