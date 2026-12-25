// Appearance: theme, fonts, app icon and wallpapers.
use super::*;

impl Waffle {
    pub(super) fn appearance_page(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<Section> {
        let current = self.prefs.theme;
        let os_dark = matches!(window.appearance(), gpui_kit::WindowAppearance::Dark | gpui_kit::WindowAppearance::VibrantDark);
        let pick = |id: &'static str, pref: ThemePref, preview: AnyElement, label: &'static str, note: Option<&'static str>, cx: &mut Context<Self>| {
            let on = current == pref;
            ui::pressable(div().id(id), 0.97)
                .flex_1()
                .min_w_0()
                .pt_1p5()
                .px_1p5()
                .pb_2p5()
                .squircle(ui::RADIUS_LG)
                .flex()
                .flex_col()
                .gap_2()
                .cursor_pointer()
                .font_weight(FontWeight::NORMAL)
                .text_color(if on { palette::strong(cx) } else { palette::text(cx) })
                .when(on, |d| d.bg(palette::selected(cx)))
                .when(!on, |d| {
                    let hover = palette::hover(cx);
                    d.hover(move |s| s.bg(hover))
                })
                .child(
                    div()
                        .squircle(ui::RADIUS_MD)
                        .shadow(vec![ring(if on { palette::accent() } else { palette::line_strong(cx) }, if on { 2. } else { 1. })])
                        .child(preview),
                )
                .child(
                    ui::col()
                        .px_1()
                        .gap_px()
                        .child(label)
                        .children(note.map(|n| div().text_size(ui::TEXT_XS).font_weight(FontWeight::NORMAL).text_color(palette::muted(cx)).child(n))),
                )
                .on_click(cx.listener(move |this, _, _, cx| this.update_prefs(cx, |prefs| prefs.theme = pref)))
        };
        let picks = ui::row().items_stretch()
            .gap_3()
            .child(pick("theme-light", ThemePref::Light, mini_window(&MINI_LIGHT).into_any_element(), "Light", None, cx))
            .child(pick("theme-dark", ThemePref::Dark, mini_window(&MINI_DARK).into_any_element(), "Midnight", None, cx))
            .child(pick("theme-system", ThemePref::System, mini_sync(), "Sync with OS", Some(if os_dark { "Midnight now" } else { "Light now" }), cx));
        let text = ui::Card::new(cx)
            .child(self.font_row(Select::UiFont, "Interface font", Some("Menus, messages and everything else"), &self.prefs.ui_font, UI_FONT, false, cx))
            .child(self.font_row(Select::MonoFont, "Code font", Some("Code blocks and inline code"), &self.prefs.mono_font, MONO_FONT, true, cx));
        let mut options = ui::Card::new(cx);
        for (i, id) in ["dark-sidebar", "theme-profiles", "theme-sync"].into_iter().enumerate() {
            let setting = registry::SETTINGS.iter().find(|s| s.id == id).expect("the theme's switches are in the registry");
            options = options.child(self.registry_row(setting, i > 0, window, cx));
        }
        let material = self.material_section(window, cx);
        let mut sections = vec![
            Section::keyed("Theme", ui::settings_group("Theme", cx).child(picks).child(ui::settings_caption("Midnight is the darkest theme, the one Waffle is built on.", cx)).child(options).child(self.accessibility_link(cx))),
            Section::keyed("Text", ui::settings_group("Text", cx).child(text).child(ui::settings_caption("Any font installed on this computer. Figtree and Roboto Mono come with Waffle.", cx))),
            Section::keyed("App icon", ui::settings_group("App icon", cx).child(self.app_icon_grid(cx)).child(ui::settings_caption("How Waffle looks in your Dock: the same waffle in different media. Changes right away; no restart.", cx))),
        ];
        sections.splice(1..1, material);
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
