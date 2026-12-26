// The Profiles page's pictures: your avatar, the recent ones, a description for it, and the preview's face.
use std::{cell::Cell, rc::Rc};

use gpui_kit::{
    AnyElement, Context, Div, ExternalPaths, Focusable, InteractiveElement, IntoElement, ParentElement, SharedString, Stateful, StatefulInteractiveElement, Styled, Window,
    component::input::Input,
    div,
    prelude::FluentBuilder,
    px,
};

use super::{AvatarChoice, ProfileEditor, ProfileTab, Removal, SLOT, SLOT_DASH, UNDO_FOR, UNDO_WIDTH, Waffle, count_hint, draft};
use crate::{
    discord::GuildTag,
    icons::Glyph,
    palette::{self, Level},
    settings::{
        profile_draft::RecentAvatar,
        profile_preview::{PreviewAvatar, profile_preview},
    },
    ui::{self, CropMask, Icon},
};

impl Waffle {
    pub(super) fn reload_recent_avatars(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(client), Some(me)) = (self.client.clone(), self.me.clone()) else { return };
        cx.spawn_in(window, async move |this, cx| {
            let Ok(body) = client.recent_avatars().await else { return };
            let _ = this.update(cx, |this, cx| {
                if let Some(editor) = this.profile_editor() {
                    editor.recent = draft::recent_from(&body, &me.id);
                }
                // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
                cx.notify();
            });
        })
        // lint-allow(detached-task): a one-shot task that ends when its request answers, and it updates through a WeakEntity so a closed view drops the result
        .detach();
    }

    // Off the list at once; deleted on Discord only once its Undo has run out, even if Settings closes first.
    pub(super) fn remove_recent_avatar(&mut self, index: usize, cx: &mut Context<Self>) {
        let client = self.client.clone();
        let Some(editor) = self.profile_editor() else { return };
        if index >= editor.recent.len() {
            return;
        }
        let avatar = editor.recent.remove(index);
        if editor.avatar == AvatarChoice::Recent(avatar.id.clone()) {
            editor.avatar = AvatarChoice::Current;
        }
        let undone = Rc::new(Cell::new(false));
        editor.removing = Some(Removal { avatar: avatar.clone(), index, undone: undone.clone() });
        // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(UNDO_FOR).await;
            if undone.get() {
                return;
            }
            let result = match client {
                Some(client) => client.delete_recent_avatar(&avatar.id).await,
                None => Ok(()),
            };
            let _ = this.update(cx, |this, cx| {
                if let Some(editor) = this.profile_editor() {
                    editor.removing.take_if(|r| r.avatar.id == avatar.id);
                    if result.is_err() {
                        let at = index.min(editor.recent.len());
                        editor.recent.insert(at, avatar);
                    }
                }
                if result.is_err() {
                    this.alert("Oh no! Something went wrong.", "Removing the avatar failed. Please try again later.", cx);
                }
                // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
                cx.notify();
            });
        })
        // lint-allow(detached-task): a one-shot task that ends when its request answers, and it updates through a WeakEntity so a closed view drops the result
        .detach();
    }

    pub(super) fn undo_avatar_removal(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = self.profile_editor() else { return };
        let Some(removal) = editor.removing.take() else { return };
        removal.undone.set(true);
        let at = removal.index.min(editor.recent.len());
        editor.recent.insert(at, removal.avatar);
        // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
        cx.notify();
    }

    pub(super) fn avatar_row(&self, editor: &ProfileEditor, cx: &mut Context<Self>) -> Stateful<Div> {
        let face = match self.preview_avatar(editor) {
            PreviewAvatar::Url(url) => ui::Avatar::new(url, 64.).into_any_element(),
            PreviewAvatar::File(picture) => gpui_kit::img(picture).size_16().flex_none().rounded_full().into_any_element(),
        };
        let has_avatar = self.me.as_ref().is_some_and(|m| !m.avatar.contains("/embed/avatars/"));
        let removable = editor.avatar != AvatarChoice::Removed && (has_avatar || editor.avatar != AvatarChoice::Current);
        let change = ui::Button::new("pf-avatar-change").variant(ui::ButtonVariant::Secondary).child(Icon::new(Glyph::Upload).size(ui::ICON_MD)).child("Change avatar").on_click(cx.listener(|this, _, _, cx| this.select_an_image(cx)));
        let remove = ui::Button::new("pf-avatar-remove").variant(ui::ButtonVariant::Link).disabled(!removable).child("Remove avatar").on_click(cx.listener(|this, _, _, cx| this.edit_profile(cx, |e| e.avatar = AvatarChoice::Removed)));
        let row = ui::Item::setting("pf-avatar", false, cx).drag_over::<ExternalPaths>(|style, _, _, cx| style.bg(palette::hover(cx))).on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
            let Some(path) = paths.paths().first().cloned() else { return };
            this.take_profile_image(path, CropMask::Circle, |this, picture, data, cx| this.edit_profile(cx, |e| e.avatar = AvatarChoice::Upload { picture, data }), cx);
        }));
        row.child(face).child(div().flex_1()).child(change).child(remove)
    }

    pub(super) fn recent_avatars_row(&self, editor: &ProfileEditor, cx: &mut Context<Self>) -> Stateful<Div> {
        let slots = (0..draft::RECENT_AVATARS).map(|i| match editor.recent.get(i) {
            Some(avatar) => self.recent_slot(i, avatar, editor.avatar == AvatarChoice::Recent(avatar.id.clone()), cx).into_any_element(),
            None => div().size(px(SLOT)).flex_none().rounded_full().border(px(SLOT_DASH)).border_dashed().border_color(palette::line_strong(cx)).into_any_element(),
        }).collect::<Vec<_>>();
        let field = ui::Field::new("Recent avatars", cx).flex_1().child(ui::row().items_stretch().flex_wrap().gap_3().py_1().children(slots)).child(ui::FieldDescription::new(recent_hint(editor.recent.len()), None, cx));
        ui::Item::setting("pf-recent", true, cx).child(field)
    }

    pub(super) fn avatar_about_row(&self, editor: &ProfileEditor, cx: &mut Context<Self>) -> Stateful<Div> {
        let count = editor.avatar_about.read(cx).value().chars().count();
        let focus = editor.avatar_about.read(cx).focus_handle(cx);
        let field = ui::Input::new("pf-avatar-about-input", Input::new(&editor.avatar_about).appearance(false), &focus);
        super::field_row("pf-avatar-about", true, "Description (Alt Text)", field, count_hint("Read out to people who can't see your avatar.", count, draft::AVATAR_ABOUT_MAX, cx), cx)
    }

    pub(super) fn recent_slot(&self, i: usize, avatar: &RecentAvatar, chosen: bool, cx: &mut Context<Self>) -> ui::Pressable {
        let group = SharedString::from(format!("pf-recent-{i}"));
        let id = avatar.id.clone();
        let surface = palette::surface(Level::Overlay, cx);
        // lint-allow(custom-mark, custom-surface): ui::badged places marks on a face's corner but can't reveal one on hover, and ui::Button has no corner placement
        let remove = ui::pressable(ui::row().id(SharedString::from(format!("pf-recent-{i}-remove"))), 0.97)
            .absolute()
            .top_0()
            .right_0()
            .size_5()
            .rounded_full()
            .bg(surface)
            .shadow(ui::shadow_pop(cx))
            .justify_center()
            .cursor_pointer()
            .text_color(palette::strong(cx))
            .invisible()
            .group_hover(group.clone(), |s| s.visible())
            .child(Icon::new(Glyph::X).size(ui::ICON_XS))
            .tooltip(ui::Tooltip::text("Remove from recent avatars"))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.remove_recent_avatar(i, cx);
            }));
        ui::pressable(div().id(group.clone()), 0.97)
            .group(group)
            .relative()
            .size(px(SLOT))
            .flex_none()
            .rounded_full()
            .cursor_pointer()
            .when(chosen, |d| d.shadow(vec![ui::shadow(palette::accent_mark(), 0., 0., 0., 2., false)]))
            .child(ui::Avatar::new(avatar.url.clone(), SLOT))
            .child(remove)
            .on_click(cx.listener(move |this, _, _, cx| this.edit_profile(cx, |e| e.avatar = AvatarChoice::Recent(id.clone()))))
    }

    pub(super) fn preview_avatar(&self, editor: &ProfileEditor) -> PreviewAvatar {
        let me_id = self.me.as_ref().map(|m| m.id.clone()).unwrap_or_default();
        match &editor.avatar {
            AvatarChoice::Current => PreviewAvatar::Url(self.me.as_ref().map(|m| m.avatar.clone()).unwrap_or_default()),
            AvatarChoice::Recent(id) => PreviewAvatar::Url(editor.recent.iter().find(|r| &r.id == id).map(|r| r.url.clone()).unwrap_or_default()),
            AvatarChoice::Upload { picture, .. } => PreviewAvatar::File(picture.clone()),
            AvatarChoice::Removed => PreviewAvatar::Url(crate::discord::avatar_url(&me_id, None)),
        }
    }

    // "Preview" or "Preview for {server}", over the popout drawn from the draft.
    pub(super) fn profile_preview_column(&self, editor: &ProfileEditor, cx: &mut Context<Self>) -> Div {
        let mut user = self.me.clone().unwrap_or_default();
        let mut profile = editor.shown.clone();
        let main = editor.main_draft(cx).unwrap_or_default();
        let display = Some(main.display_name.trim().to_owned()).filter(|n| !n.is_empty()).unwrap_or_else(|| self.my_account.username.clone());
        user.name = display.clone();
        user.tag = main.tag_guild.as_ref().and_then(|g| editor.tags.iter().find(|t| &t.guild_id == g)).map(|t| GuildTag { text: t.tag.clone(), badge: t.badge.clone(), guild_id: Some(t.guild_id.clone()) }).or(if main.tag_guild.is_some() { user.tag } else { None });
        profile.username = self.my_account.username.clone();
        profile.bio = Some(main.bio.trim_end().to_owned()).filter(|b| !b.is_empty());
        profile.pronouns = Some(main.pronouns.trim().to_owned()).filter(|p| !p.is_empty());
        profile.accent = main.accent;
        user.name_style = main.looks.name_style.clone();
        user.decoration = self.preview_decoration(editor, &main.looks);
        // lint-allow(render-scan): one lookup by id, while the profile editor is open
        let server = editor.guild_id.as_ref().and_then(|id| self.guilds.iter().find(|g| &g.id == id)).filter(|_| editor.tab == ProfileTab::Server);
        let title = match (server, editor.server_draft(cx)) {
            (Some(guild), Some(server)) => {
                user.name = Some(server.nick.trim().to_owned()).filter(|n| !n.is_empty()).unwrap_or(display);
                if !server.bio.trim().is_empty() {
                    profile.bio = Some(server.bio.trim_end().to_owned());
                }
                if !server.pronouns.trim().is_empty() {
                    profile.pronouns = Some(server.pronouns.trim().to_owned());
                }
                format!("Preview for {}", guild.name)
            }
            (Some(guild), None) => format!("Preview for {}", guild.name),
            (None, _) => "Preview".to_owned(),
        };
        let face = server.and_then(|_| server_face(editor)).unwrap_or_else(|| self.preview_avatar(editor));
        let card = profile_preview(&user, &profile, face, self.my_mark().map(Into::into), cx);
        ui::settings_group(title, cx).flex_none().w(px(crate::profile::WIDTH)).child(card)
    }

    // "Avatar removed" with Undo, over the bar when it shows.
    pub(in crate::settings) fn profiles_undo(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let editor = self.profile_editor_ref()?;
        let removal = editor.removing.as_ref()?;
        let undo = ui::Button::new("pf-undo").variant(ui::ButtonVariant::Secondary).child("Undo").on_click(cx.listener(|this, _, _, cx| this.undo_avatar_removal(cx)));
        let toast = ui::Sonner::toast_with(SharedString::from(format!("pf-undo-{}", removal.avatar.id)), Glyph::Trash, palette::muted(cx), "Avatar removed", None, Some(undo.into_any_element()), cx);
        let bar_shows = !editor.changes(cx).is_empty() || editor.saving;
        let surface = div().id("pf-undo-toast").occlude().w(px(UNDO_WIDTH)).child(toast);
        Some(ui::row().items_stretch().absolute().bottom(px(if bar_shows { 84. } else { 16. })).left_0().right_0().justify_center().child(surface).into_any_element())
    }
}

// Your avatar on this server as it will be; None when you wear your main one there.
fn server_face(editor: &ProfileEditor) -> Option<PreviewAvatar> {
    match &editor.server_avatar {
        AvatarChoice::Upload { picture, .. } => Some(PreviewAvatar::File(picture.clone())),
        AvatarChoice::Removed => None,
        AvatarChoice::Current | AvatarChoice::Recent(_) => editor.server_saved.as_ref()?.avatar_url.clone().map(PreviewAvatar::Url),
    }
}

fn recent_hint(kept: usize) -> String {
    match draft::RECENT_AVATARS.saturating_sub(kept) {
        0 => "Pick one to use it again.".into(),
        draft::RECENT_AVATARS => "You have no recent avatars.".into(),
        1 => "You have room for 1 more avatar.".into(),
        room => format!("You have room for {room} more avatars."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hint_counts_the_empty_slots() {
        assert_eq!(recent_hint(0), "You have no recent avatars.");
        assert_eq!(recent_hint(4), "You have room for 2 more avatars.");
        assert_eq!(recent_hint(5), "You have room for 1 more avatar.");
        assert_eq!(recent_hint(6), "Pick one to use it again.");
    }
}
