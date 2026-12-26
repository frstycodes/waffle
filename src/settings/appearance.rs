// Appearance: theme, colour, fonts, app icon and wallpapers.
use super::*;

impl Waffle {
    pub(super) fn appearance_page(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<Section> {
        let text = ui::Card::new(cx)
            .child(self.font_row(Select::UiFont, "Interface font", Some("Menus, messages and everything else"), &self.prefs.ui_font, UI_FONT, false, cx))
            .child(self.font_row(Select::MonoFont, "Code font", Some("Code blocks and inline code"), &self.prefs.mono_font, MONO_FONT, true, cx));
        let mut options = ui::Card::new(cx);
        for (i, id) in ["dark-sidebar", "theme-profiles", "theme-sync"].into_iter().enumerate() {
            let setting = registry::SETTINGS.iter().find(|s| s.id == id).expect("the theme's switches are in the registry");
            options = options.child(self.registry_row(setting, i > 0, window, cx));
        }
        let backdrop = self.backdrop_section(cx);
        let mut sections = vec![
            Section::keyed("Theme", ui::settings_group("Theme", cx).child(self.theme_picks(window, cx)).child(options).child(self.accessibility_link(cx))),
            Section::keyed("Colour", ui::settings_group("Colour", cx).child(self.coat_picks(cx)).child(ui::settings_caption("Each one is drawn twice, for light and for dark. The app icon changes with it unless you've picked another below.", cx))),
            Section::keyed("Text", ui::settings_group("Text", cx).child(text).child(ui::settings_caption("Any font installed on this computer. Figtree and Roboto Mono come with Waffle.", cx))),
            Section::keyed("App icon", ui::settings_group("App icon", cx).child(self.app_icon_grid(cx)).child(ui::settings_caption(app_icon::APP_ICON_NOTE, cx))),
        ];
        sections.splice(2..2, backdrop);
        sections.extend([self.wallpaper_section(cx), self.christmas_section(window, cx)]);
        sections
    }

    // A font setting: its name and detail, the chosen face's name set in that face, and the list of every
    // installed font with Waffle's bundled default first.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn font_row(&self, select: Select, title: &'static str, detail: Option<&'static str>, chosen: &str, default: &'static str, line: bool, cx: &mut Context<Self>) -> AnyElement {
        let options: Vec<(String, String)> = std::iter::once((default.to_owned(), format!("{default} (default)")))
            .chain(installed_fonts(cx).iter().filter(|f| f.as_str() != default).map(|f| (f.clone(), f.clone())))
            .collect();
        let value: SharedString = if chosen == default { format!("{default} (default)").into() } else { chosen.to_owned().into() };
        let field = div().w(px(FONT_SELECT_WIDTH)).flex_none().font_family(chosen.to_owned()).child(self.select_field(select, None, &options, chosen, value, 36., cx));
        ui::Item::setting(SharedString::from(format!("row-{select:?}")), line, cx).child(ui::settings_text(title, detail, cx)).child(field).into_any_element()
    }
}
