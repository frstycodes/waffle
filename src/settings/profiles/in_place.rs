// Your own full profile, edited where it stands: the name, pronouns, bio and tag turn into fields on a click, and
// the avatar and banner have a pen. It works on the Profiles page's draft, so Save sends the same changes.
use gpui_kit::{
    AnyElement, Context, Div, Focusable, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled, Window,
    component::input::{Input, Textarea},
    div,
};

use super::{AvatarChoice, Field, Menu, ProfileEditor, ProfileTab, Waffle, count_hint, draft, with_emoji};
use crate::{
    discord::perm,
    icons::Glyph,
    menu::item,
    profile::Ink,
    settings::{Page, profile::ProfileImage, profile_draft::RecentAvatar, profile_preview::PreviewAvatar},
    ui::{self, OnPress as _, Icon, Squircle},
};

// Not verified: Discord's address for the connections page of its settings.
const CONNECTIONS: &str = "https://discord.com/settings/connections";

impl Waffle {
    // The draft on your open full profile, once Discord has answered with what's saved.
    pub(crate) fn in_place(&self) -> Option<&ProfileEditor> {
        self.profile_card.as_ref()?.edit.as_deref().filter(|e| e.saved.is_some() && (e.tab == ProfileTab::Main || e.server_saved.is_some()))
    }

    // The name, pronouns, tag and bio, each its own field while it's the one being written.
    pub(crate) fn in_place_fields(&self, ink: Ink, cx: &mut Context<Self>) -> Option<Div> {
        let editor = self.in_place()?;
        if editor.tab == ProfileTab::Server {
            return self.in_place_server_fields(editor, ink, cx);
        }
        let draft = editor.main_draft(cx)?;
        let shown = if draft.display_name.trim().is_empty() { self.my_account.username.clone() } else { draft.display_name.clone() };
        let name = match editor.writing {
            Some(Field::DisplayName) => self.in_place_input("in-place-name", &editor.name, draft::DISPLAY_NAME_MAX, cx).into_any_element(),
            _ => self.in_place_text("in-place-name-text", ui::line(shown).text_size(ui::TEXT_LG).text_color(ink.strong), Field::DisplayName, ink, cx),
        };
        let pronouns = match editor.writing {
            Some(Field::Pronouns) => self.in_place_input("in-place-pronouns", &editor.pronouns, draft::PRONOUNS_MAX, cx).into_any_element(),
            _ => {
                let unset = draft.pronouns.trim().is_empty();
                let text = if unset { "Add pronouns".to_owned() } else { draft.pronouns.clone() };
                self.in_place_text("in-place-pronouns-text", ui::line(text).text_color(if unset { ink.muted } else { ink.text }), Field::Pronouns, ink, cx)
            }
        };
        let handle = ui::line(self.my_account.username.clone()).px_1p5().text_color(ink.text);
        let tag = (!editor.tags.is_empty() || editor.tag_guild.is_some()).then(|| self.server_tag_select(editor, cx));
        let bio = match editor.writing {
            Some(Field::AboutMe) => {
                let focus = editor.bio.read(cx).focus_handle(cx);
                let field = ui::Textarea::new("in-place-bio", Textarea::new(&editor.bio).appearance(false).px_0().text_size(ui::TEXT_SM), &focus);
                let count = draft.bio.chars().count();
                ui::col().gap_1().child(with_emoji("in-place-bio-emoji", field, &editor.bio, cx)).child(count_hint("", count, draft::BIO_MAX, cx)).into_any_element()
            }
            _ => match draft.bio.trim() {
                "" => self.in_place_text("in-place-bio-text", div().text_color(ink.muted).child("Add a bio"), Field::AboutMe, ink, cx),
                bio => self.in_place_text("in-place-bio-text", crate::profile::bio_view("in-place", bio, ink), Field::AboutMe, ink, cx),
            },
        };
        Some(ui::col().gap_2().child(ui::col().child(name).child(handle).child(pronouns)).children(tag).child(bio))
    }

    // The same for the open server: your nickname there where it lets you have one, and its pronouns and bio, each
    // showing your main one while it has none of its own. The bio is Nitro's.
    fn in_place_server_fields(&self, editor: &ProfileEditor, ink: Ink, cx: &mut Context<Self>) -> Option<Div> {
        let (draft, main) = (editor.server_draft(cx)?, editor.main_draft(cx)?);
        // lint-allow(render-scan): one lookup of the edited server, only while your profile there is being edited
        let guild = editor.guild_id.as_ref().and_then(|id| self.guilds.iter().find(|g| &g.id == id))?;
        let or = |own: &str, main: String| if own.trim().is_empty() { main } else { own.to_owned() };
        let display = if main.display_name.trim().is_empty() { self.my_account.username.clone() } else { main.display_name.clone() };
        let shown = ui::line(or(&draft.nick, display)).text_size(ui::TEXT_LG).text_color(ink.strong);
        let name = match editor.writing {
            Some(Field::ServerNickname) => self.in_place_input("in-place-nick", &editor.nick, draft::NICK_MAX, cx).into_any_element(),
            _ if guild.can(self.my_id(), perm::CHANGE_NICKNAME | perm::MANAGE_NICKNAMES) => self.in_place_text("in-place-nick-text", shown, Field::ServerNickname, ink, cx),
            _ => shown.px_1p5().into_any_element(),
        };
        let pronouns = match editor.writing {
            Some(Field::ServerPronouns) => self.in_place_input("in-place-server-pronouns", &editor.server_pronouns, draft::PRONOUNS_MAX, cx).into_any_element(),
            _ => {
                let text = or(&draft.pronouns, main.pronouns.clone());
                let line = if text.trim().is_empty() { ui::line("Add pronouns").text_color(ink.muted) } else { ui::line(text).text_color(ink.text) };
                self.in_place_text("in-place-server-pronouns-text", line, Field::ServerPronouns, ink, cx)
            }
        };
        let bio = match editor.writing {
            Some(Field::ServerBio) => {
                let focus = editor.server_bio.read(cx).focus_handle(cx);
                let field = ui::Textarea::new("in-place-server-bio", Textarea::new(&editor.server_bio).appearance(false).px_0().text_size(ui::TEXT_SM), &focus);
                let count = draft.bio.chars().count();
                ui::col().gap_1().child(with_emoji("in-place-server-bio-emoji", field, &editor.server_bio, cx)).child(count_hint("", count, draft::BIO_MAX, cx)).into_any_element()
            }
            _ => {
                let bio = or(&draft.bio, main.bio.clone());
                match (self.my_account.premium, bio.trim()) {
                    (true, "") => self.in_place_text("in-place-server-bio-text", div().text_color(ink.muted).child("Add a bio"), Field::ServerBio, ink, cx),
                    (true, bio) => self.in_place_text("in-place-server-bio-text", crate::profile::bio_view("in-place-server", bio, ink), Field::ServerBio, ink, cx),
                    (false, "") => div().into_any_element(),
                    (false, bio) => div().px_1p5().child(crate::profile::bio_view("in-place-server", bio, ink)).into_any_element(),
                }
            }
        };
        let handle = ui::line(self.my_account.username.clone()).px_1p5().text_color(ink.text);
        Some(ui::col().gap_2().child(ui::col().child(name).child(handle).child(pronouns)).child(bio))
    }

    // Text that turns into its field on a click.
    fn in_place_text(&self, id: &'static str, text: impl IntoElement, field: Field, ink: Ink, cx: &mut Context<Self>) -> AnyElement {
        let row = ui::row().id(id).px_1p5().py_0p5().squircle(ui::RADIUS_SM).cursor_text().hover(move |s| s.bg(ink.tile)).child(div().flex_1().min_w_0().child(text));
        ui::pressable(row, 1.).on_click(cx.listener(move |this, _, window, cx| this.write_in_place(field, window, cx))).into_any_element()
    }

    fn in_place_input(&self, id: &'static str, state: &gpui_kit::Entity<super::InputState>, max: usize, cx: &mut Context<Self>) -> Div {
        let count = state.read(cx).value().chars().count();
        let focus = state.read(cx).focus_handle(cx);
        ui::col().gap_1().child(ui::Input::new(id, Input::new(state).appearance(false), &focus)).child(count_hint("", count, max, cx))
    }

    fn write_in_place(&mut self, field: Field, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.profile_editor() else { return };
        editor.writing = Some(field);
        match field {
            Field::DisplayName => editor.name.update(cx, |s, cx| s.focus(window, cx)),
            Field::Pronouns => editor.pronouns.update(cx, |s, cx| s.focus(window, cx)),
            Field::ServerNickname => editor.nick.update(cx, |s, cx| s.focus(window, cx)),
            Field::ServerPronouns => editor.server_pronouns.update(cx, |s, cx| s.focus(window, cx)),
            Field::ServerBio => editor.server_bio.update(cx, |s, cx| s.focus(window, cx)),
            _ => editor.bio.update(cx, |s, cx| s.focus(window, cx)),
        }
        self.redraw_overlays(cx);
    }

    // The avatar as the draft has it, when it isn't the one you wear.
    pub(crate) fn in_place_face(&self, size: f32) -> Option<AnyElement> {
        let editor = self.in_place()?;
        let picture = match (editor.tab, &editor.server_avatar) {
            (ProfileTab::Main, _) => (editor.avatar != AvatarChoice::Current).then(|| self.preview_avatar(editor)),
            (ProfileTab::Server, AvatarChoice::Upload { picture, .. }) => Some(PreviewAvatar::File(picture.clone())),
            (ProfileTab::Server, AvatarChoice::Removed) => self.me.as_ref().map(|m| PreviewAvatar::Url(m.avatar.clone())),
            (ProfileTab::Server, _) => None,
        }?;
        Some(match picture {
            PreviewAvatar::Url(url) => ui::Avatar::new(url, size).into_any_element(),
            // lint-allow(raw-px): the size is the full profile's avatar, handed in
            PreviewAvatar::File(picture) => gpui_kit::img(picture).size(gpui_kit::px(size)).rounded_full().into_any_element(),
        })
    }

    // The pens on the avatar and on the banner. A server's own avatar is Nitro's, and its banner is set on Discord.
    pub(crate) fn in_place_pens(&self, cx: &mut Context<Self>) -> (Option<ui::Button>, Option<ui::Button>) {
        let Some(tab) = self.in_place().map(|e| e.tab) else { return (None, None) };
        let pen = |id: &'static str, tip: &'static str| ui::Button::new(id).scope(ui::ButtonScope::Media).size(ui::ButtonSize::IconSm).icon(Glyph::Pen).tooltip_text(tip);
        let avatar = pen("in-place-avatar", "Change Avatar").on_press(cx.listener(|this, event: &gpui_kit::ClickEvent, _, cx| this.open_live_menu(event.position(), |this, _| this.avatar_entries(), cx)));
        let banner = pen("in-place-banner", "Change Banner").on_press(cx.listener(|this, event: &gpui_kit::ClickEvent, _, cx| this.open_live_menu(event.position(), |this, _| this.banner_entries(), cx)));
        ((tab == ProfileTab::Main || self.my_account.premium).then_some(avatar), (tab == ProfileTab::Main).then_some(banner))
    }

    fn avatar_entries(&self) -> Vec<crate::menu::Entry> {
        if let Some(editor) = self.in_place().filter(|e| e.tab == ProfileTab::Server) {
            let worn = editor.server_saved.as_ref().is_some_and(|s| s.avatar_url.is_some());
            let removable = editor.server_avatar != AvatarChoice::Removed && (worn || editor.server_avatar != AvatarChoice::Current);
            let remove = item("Remove Avatar", move |this, _, cx| this.choose_avatar(if worn { AvatarChoice::Removed } else { AvatarChoice::Current }, cx)).danger().icon(Glyph::Trash).entry();
            return std::iter::once(item("Change Avatar", |this, _, cx| this.select_an_image(cx)).icon(Glyph::Image).entry()).chain(removable.then_some(remove)).collect();
        }
        let worn = self.me.as_ref().is_some_and(|m| !m.avatar.contains("/embed/avatars/"));
        let removable = self.in_place().is_some_and(|e| e.avatar != AvatarChoice::Removed && (worn || e.avatar != AvatarChoice::Current));
        let mut entries = vec![
            item("Change Avatar", |this, _, cx| this.select_an_image(cx)).icon(Glyph::Image).entry(),
            item("Change Avatar Decoration", |this, window, cx| this.leave_for_profiles_page(window, cx)).icon(Glyph::Star).entry(),
        ];
        if removable {
            entries.push(item("Remove Avatar", |this, _, cx| this.edit_profile(cx, |e| e.avatar = AvatarChoice::Removed)).danger().icon(Glyph::Trash).entry());
        }
        entries
    }

    fn banner_entries(&self) -> Vec<crate::menu::Entry> {
        let effect = item("Change Profile Effect", |this, window, cx| this.leave_for_profiles_page(window, cx)).icon(Glyph::Star).entry();
        if !self.my_account.premium {
            return vec![item("Change Banner Color", |this, window, cx| this.leave_for_profiles_page(window, cx)).icon(Glyph::Palette).entry(), effect];
        }
        let mut entries = vec![item("Change Banner", |this, _, cx| this.pick_profile_image(ProfileImage::Banner, cx)).icon(Glyph::Image).entry(), effect];
        if self.profile_card.as_ref().and_then(|c| c.profile.as_ref()).is_some_and(|p| p.banner.is_some()) {
            entries.push(item("Remove Banner", |this, _, cx| this.remove_profile_banner(cx)).danger().icon(Glyph::Trash).entry());
        }
        entries
    }

    // The colours, decorations and effects are on the Profiles page. A draft here is never carried over silently.
    fn leave_for_profiles_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.in_place().is_some() && self.refuse_if_unsaved(cx) {
            return;
        }
        self.profile_card = None;
        self.open_settings(Page::Profiles, window, cx);
        self.ensure_profile_editor(window, cx);
        self.switch_profile_tab(ProfileTab::Main, window, cx);
    }

    pub(crate) fn add_connection_button(&self) -> ui::Button {
        ui::Button::new("in-place-connect").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).child(Icon::new(Glyph::Plus).size(ui::ICON_MD)).child("Add Connection").on_click(|_, _, cx| cx.open_url(CONNECTIONS))
    }

    // True when your full profile holds changes, which it then asks about instead of closing.
    pub(crate) fn hold_unsaved_profile(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.in_place().is_some_and(|e| !e.changes(cx).is_empty()) {
            return false;
        }
        self.confirm("Discard unsaved changes?", "You have unsaved changes, are you sure you want to discard them?", "Discard", |this, _, cx| {
            this.profile_card = None;
            this.redraw_overlays(cx);
        }, cx);
        true
    }

    // Demo scenes: your profile in the open server, its nickname field open.
    #[cfg(debug_assertions)]
    pub(crate) fn demo_in_place_server(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.edit_profile_in_place(window, cx);
        let Some(editor) = self.profile_editor() else { return };
        editor.saved = Some(super::MainProfile { display_name: "kiwi".into(), pronouns: "they/them".into(), bio: "Plays support. Will heal you, will **not** carry you.".into(), ..Default::default() });
        editor.server_saved = Some(super::ServerProfile { nick: "kiwi the unhinged healer".into(), ..Default::default() });
        self.reset_profile(window, cx);
        self.write_in_place(Field::ServerNickname, window, cx);
    }

    // Demo scenes: your full profile with its draft loaded and a field open.
    #[cfg(debug_assertions)]
    pub(crate) fn demo_in_place(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.edit_profile_in_place(window, cx);
        let Some(editor) = self.profile_editor() else { return };
        editor.saved = Some(super::MainProfile { display_name: "kiwi".into(), bio: "Plays support. Will heal you, will **not** carry you.".into(), ..Default::default() });
        editor.recent = ["peek", "riso", "sticker"].iter().enumerate().map(|(i, n)| RecentAvatar { id: format!("a{i}"), url: format!("brand/icons/{n}.png") }).collect();
        self.reset_profile(window, cx);
        self.write_in_place(Field::Pronouns, window, cx);
        if let Some(editor) = self.profile_editor() {
            editor.pronouns.update(cx, |s, cx| s.set_value("they/them", window, cx));
        }
    }

    // The tag picker with no settings row around it.
    // lint-allow(custom-component): ui::Select::new holds the field; this fills it with your servers' tags
    pub(super) fn server_tag_select(&self, editor: &ProfileEditor, cx: &mut Context<Self>) -> Div {
        let open = editor.menu == Some(Menu::Tag);
        let mut options: Vec<(String, String)> = editor.tags.iter().map(|t| (t.guild_id.clone(), format!("{} ({})", t.name, t.tag))).collect();
        options.push((String::new(), "No tag".to_owned()));
        let chosen = editor.tag_guild.clone().unwrap_or_default();
        let value = match &editor.tag_guild {
            None => "No tag".to_owned(),
            // lint-allow(render-scan): one lookup by id, while the profile editor is open
            Some(id) => editor.tag_label(id).or_else(|| self.guilds.iter().find(|g| &g.id == id).map(|g| g.name.clone())).unwrap_or_else(|| "A server's tag".to_owned()),
        };
        let pick = |id: String, this: &mut Waffle, _: &mut Window, cx: &mut Context<Waffle>| {
            this.edit_profile(cx, |e| {
                e.tag_guild = (!id.is_empty()).then_some(id);
                e.menu = None;
            })
        };
        self.profile_select("pf-tag-select", Menu::Tag, Some(Glyph::Tag), value, &options, &chosen, open, pick, cx)
    }
}
