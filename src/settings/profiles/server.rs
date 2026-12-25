// Settings › Profiles › Per-server Profiles: how you show on one server. The nickname and pronouns are free;
// the server avatar and bio are Nitro's, so without it they send you to Discord.
use gpui_kit::{
    AnyElement, Context, Div, Focusable, IntoElement, ParentElement, Stateful, StatefulInteractiveElement, Styled, Window,
    component::{
        input::{Input, Textarea},
    },
    div,
};

use super::{
    AvatarChoice, Menu, ProfileEditor, Waffle, count_hint, draft, field_row, nitro_row, text_input,
};
use crate::ui::Icon;
use crate::{discord::perm, icons::Glyph, palette, ui};

impl Waffle {
    pub(super) fn server_profile_groups(&self, editor: &ProfileEditor, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let lede = div().px_1().text_color(palette::muted(cx)).child("Show who you are with different profiles for each of your servers.");
        let Some(guild) = editor.guild_id.as_ref().and_then(|id| self.guilds.iter().find(|g| &g.id == id)) else {
            let none = ui::Card::new(cx).child(ui::Item::setting("pf-no-server", false, cx).child(ui::settings_text("Join a server to give it its own profile", None::<&str>, cx)));
            return vec![lede.into_any_element(), none.into_any_element()];
        };
        let options: Vec<(String, String)> = self.guilds.iter().map(|g| (g.id.clone(), g.name.clone())).collect();
        let open = editor.menu == Some(Menu::Server);
        let picker = self.profile_select("pf-server-select", Menu::Server, None, guild.name.clone(), &options, &guild.id, open, |id, this, window, cx| this.choose_profile_server(id, window, cx), cx);
        let Some(saved) = &editor.server_saved else {
            let loading = match editor.error.clone() {
                Some(error) => {
                    let id = guild.id.clone();
                    let retry = ui::Button::retry("pf-server-retry").on_click(cx.listener(move |this, _, window, cx| {
                        this.edit_profile(cx, |editor| editor.error = None);
                        this.load_server_profile(id.clone(), window, cx);
                    }));
                    ui::Alert::load_failed("Couldn't load this server's profile", error, cx).child(retry).into_any_element()
                }
                None => ui::Card::new(cx).child(ui::Skeleton::rows("pf-server-loading", 3, false)).into_any_element(),
            };
            return vec![lede.into_any_element(), picker.into_any_element(), loading];
        };
        let me = self.me.as_ref().map(|m| m.id.as_str()).unwrap_or_default();
        let can_nick = guild.can(me, perm::CHANGE_NICKNAME | perm::MANAGE_NICKNAMES);
        let display = editor.saved.as_ref().map(|s| s.display_name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| self.my_account.username.clone());
        let nick_hint = if can_nick { format!("Empty uses your display name, {display}") } else { "This server doesn't let you change your nickname".to_owned() };
        let nick_count = editor.nick.read(cx).value().chars().count();
        let pronoun_count = editor.server_pronouns.read(cx).value().chars().count();
        let nick_focus = editor.nick.read(cx).focus_handle(cx);
        let nick = ui::Input::new("pf-nick-input", Input::new(&editor.nick).appearance(false).disabled(!can_nick), &nick_focus).disabled(!can_nick);
        let mut card = ui::Card::new(cx)
            .child(field_row("pf-nick", true, "Server nickname", nick, count_hint(nick_hint, nick_count, draft::NICK_MAX, cx), cx))
            .child(field_row("pf-server-pronouns", self.my_account.premium, "Pronouns", text_input("pf-server-pronouns-input", &editor.server_pronouns, cx), count_hint("", pronoun_count, draft::PRONOUNS_MAX, cx), cx));
        if self.my_account.premium {
            let bio_count = editor.server_bio.read(cx).value().chars().count();
            let bio_focus = editor.server_bio.read(cx).focus_handle(cx);
            let bio = ui::Textarea::new("pf-server-bio-input", Textarea::new(&editor.server_bio).appearance(false).px_0().text_size(ui::TEXT_SM), &bio_focus);
            card = card.child(field_row("pf-server-bio", false, "About me", bio, count_hint("Only people in this server see it.", bio_count, draft::BIO_MAX, cx), cx));
        }
        let mut groups = vec![lede.into_any_element(), picker.into_any_element(), ui::settings_group(format!("{} profile", guild.name), cx).child(card).into_any_element()];
        if self.my_account.premium {
            groups.push(ui::settings_group("Server avatar", cx).child(ui::Card::new(cx).child(self.server_avatar_row(editor, saved.avatar_url.is_some(), cx))).into_any_element());
        } else {
            let nitro = nitro_row("pf-server-nitro", "Server avatar, banner and about me", "Discord only lets Nitro set these per server.", cx);
            groups.push(ui::settings_group("Nitro", cx).child(ui::Card::new(cx).child(nitro)).into_any_element());
        }
        let reset = ui::Button::new("pf-server-reset").variant(ui::ButtonVariant::Link).size(ui::ButtonSize::Sm).child("Reset to main profile").on_click(cx.listener(|this, _, window, cx| this.reset_to_main_profile(window, cx)));
        groups.push(ui::row().px_1().gap_2().child(reset).child(div().text_size(ui::TEXT_XS).text_color(palette::faint(cx)).child(format!("Only people in {} see this profile.", guild.name))).into_any_element());
        groups
    }

    fn server_avatar_row(&self, editor: &ProfileEditor, has_avatar: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let main = self.me.as_ref().map(|m| m.avatar.clone()).unwrap_or_default();
        let face = match (&editor.server_avatar, editor.server_saved.as_ref().and_then(|s| s.avatar_url.clone())) {
            (AvatarChoice::Upload { picture, .. }, _) => gpui_kit::img(picture.clone()).size_16().flex_none().rounded_full().into_any_element(),
            (AvatarChoice::Removed, _) | (_, None) => ui::Avatar::new(main, 64.).into_any_element(),
            (_, Some(url)) => ui::Avatar::new(url, 64.).into_any_element(),
        };
        let removable = editor.server_avatar != AvatarChoice::Removed && (has_avatar || editor.server_avatar != AvatarChoice::Current);
        let change = ui::Button::new("pf-server-avatar-change").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).child(Icon::new(Glyph::Upload).size(ui::ICON_MD)).child("Change avatar").on_click(cx.listener(|this, _, _, cx| this.select_an_image(cx)));
        let remove = ui::Button::new("pf-server-avatar-remove").variant(ui::ButtonVariant::Link).size(ui::ButtonSize::Sm).disabled(!removable).child("Remove avatar").on_click(cx.listener(|this, _, _, cx| this.edit_profile(cx, |e| e.server_avatar = AvatarChoice::Removed)));
        ui::Item::setting("pf-server-avatar", false, cx).child(face).child(div().flex_1()).child(change).child(remove)
    }

    // Empties this server's nickname, pronouns, bio and avatar in the draft, so Save puts you back on your main profile.
    fn reset_to_main_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.profile_editor() else { return };
        let has_avatar = editor.server_saved.as_ref().is_some_and(|s| s.avatar_url.is_some());
        for input in [&editor.nick, &editor.server_pronouns] {
            input.update(cx, |s, cx| s.set_value("", window, cx));
        }
        editor.server_bio.update(cx, |s, cx| s.set_value("", window, cx));
        editor.server_avatar = if has_avatar { AvatarChoice::Removed } else { AvatarChoice::Current };
        // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
        cx.notify();
    }
}
