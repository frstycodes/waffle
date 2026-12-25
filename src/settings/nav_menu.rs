// The settings nav's extras: the right-click menus that set a page's main choices without opening it, and the
// version line that copies what a bug report needs.
use gpui_kit::{Pixels, Point};

use super::*;
use crate::menu::{Entry, item, slider_scaled, submenu};

// The sliders' far end, as the device menus have it: 1 is as recorded.
const VOLUME_SCALE: f32 = 2.;

fn volume(label: &'static str, key: &'static str, value: f32, field: fn(&mut Prefs) -> &mut f32) -> Entry {
    slider_scaled(label, key, value / VOLUME_SCALE, VOLUME_SCALE, move |this, f, cx| this.update_prefs(cx, |p| *field(p) = f.clamp(0., 1.) * VOLUME_SCALE))
}

// Input Device and Output Device, each with the default first.
fn device_entries(Devices { inputs, outputs, .. }: &Devices, prefs: &Prefs) -> Vec<Entry> {
    let of = |label: &'static str, devices: &[(String, String)], chosen: &Option<String>, field: fn(&mut Prefs) -> &mut Option<String>| {
        let all = std::iter::once((None, "Default".to_owned())).chain(devices.iter().map(|(id, name)| (Some(id.clone()), name.clone())));
        let rows = all.map(|(id, name)| {
            let on = id == *chosen;
            item(name, move |this, _, cx| this.update_prefs(cx, |p| *field(p) = id.clone())).radio(on).entry()
        });
        submenu(label, rows.collect()).entry()
    };
    match (inputs.is_empty(), outputs.is_empty()) {
        (true, true) => Vec::new(),
        _ => vec![of("Input Device", inputs, &prefs.input_device, |p| &mut p.input_device), of("Output Device", outputs, &prefs.output_device, |p| &mut p.output_device), Entry::Separator],
    }
}

fn has_menu(page: Page) -> bool {
    matches!(page, Page::Appearance | Page::VoiceVideo)
}

fn entries(page: Page, prefs: &Prefs, markdown: bool) -> Vec<Entry> {
    match page {
        Page::Appearance => {
            let themes = [("Sync with computer", ThemePref::System), ("Dark", ThemePref::Dark), ("Light", ThemePref::Light)];
            let themes = themes.map(|(label, theme)| item(label, move |this, _, cx| this.update_prefs(cx, |p| p.theme = theme)).radio(prefs.theme == theme).entry());
            vec![
                submenu("Theme", themes.into()).entry(),
                Entry::Separator,
                crate::menu::label("Chat Box"),
                item("Preview Markdown", move |this, _, cx| this.save_pick(proto::picks::Pick::LivePreview, u32::from(!markdown), cx)).checked(markdown).entry(),
                Entry::Separator,
                item("Enable Streamer Mode", |this, _, cx| this.update_prefs(cx, |p| p.streamer_mode.enabled = !p.streamer_mode.enabled)).checked(prefs.streamer_mode.enabled).entry(),
            ]
        }
        Page::VoiceVideo => {
            let modes = [("Voice Activity", false), ("Push to Talk", true)];
            let modes = modes.map(|(label, talk)| item(label, move |this, _, cx| this.update_prefs(cx, |p| p.push_to_talk = talk)).radio(prefs.push_to_talk == talk).entry());
            vec![
                submenu("Input Mode", modes.into()).entry(),
                Entry::Separator,
                volume("Input Volume", "nav-input-volume", prefs.input_volume, |p| &mut p.input_volume),
                volume("Output Volume", "nav-output-volume", prefs.output_volume, |p| &mut p.output_volume),
            ]
        }
        _ => Vec::new(),
    }
}

fn page_entries(developer: bool) -> Vec<Entry> {
    let open = |page: Page| item(page.label(), move |this, window, cx| this.open_settings(page, window, cx)).icon(page.glyph()).entry();
    let mut out = vec![open(Page::Account)];
    for (heading, pages) in page::NAV.iter().filter(|(heading, _)| developer || *heading != page::DEVELOPER_ONLY) {
        let mut pages = pages.iter().copied().filter(|page| page.listed()).map(open).peekable();
        if pages.peek().is_some() {
            out.extend([Entry::Separator, crate::menu::label(*heading)]);
            out.extend(pages);
        }
    }
    out
}

impl Waffle {
    pub(super) fn open_nav_menu(&mut self, page: Page, at: Point<Pixels>, cx: &mut Context<Self>) {
        if has_menu(page) {
            self.open_live_menu(at, move |this, _| {
                let markdown = this.account_settings.pick(proto::picks::Pick::LivePreview) != 0;
                let devices = this.settings.as_ref().filter(|_| page == Page::VoiceVideo).map(|view| device_entries(&view.devices, &this.prefs));
                devices.into_iter().flatten().chain(entries(page, &this.prefs, markdown)).collect()
            }, cx);
        }
    }

    /// The settings button's right-click: every page, under the nav's own groups.
    pub(crate) fn open_settings_menu(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.open_live_menu(at, |this, _| page_entries(this.developer_mode), cx);
    }

    #[cfg(debug_assertions)]
    pub(crate) fn demo_nav_menu(&mut self, page: Page, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.open_nav_menu(page, at, cx);
    }

    pub(super) fn version_line(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let version = format!("Waffle {} ({})", env!("CARGO_PKG_VERSION"), os_name());
        let line = ui::Button::new("version")
            .variant(ui::ButtonVariant::Ghost)
            .size(ui::ButtonSize::Sm)
            .text_size(ui::TEXT_XS)
            .font_weight(FontWeight::NORMAL)
            .text_color(palette::muted(cx))
            .child(version)
            .tooltip_text("Click to copy version")
            .on_click(cx.listener(|this, _, _, cx| {
                this.copy_text(client_info(), cx);
                this.show_toast("Copied", cx);
            }));
        ui::row().flex_none().pt_2().child(line)
    }
}

fn client_info() -> String {
    let build = if cfg!(debug_assertions) { "development" } else { "stable" };
    let release = os_release().map(|r| format!(" {r}")).unwrap_or_default();
    format!("Waffle {} {build}, {}{release} ({})", env!("CARGO_PKG_VERSION"), os_name(), std::env::consts::ARCH)
}

#[cfg(target_os = "macos")]
fn os_release() -> Option<String> {
    let version = objc2_foundation::NSProcessInfo::processInfo().operatingSystemVersion();
    Some(format!("{}.{}.{}", version.majorVersion, version.minorVersion, version.patchVersion))
}

#[cfg(not(target_os = "macos"))]
fn os_release() -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_copied_version_says_what_a_bug_report_asks() {
        let info = client_info();
        for part in [env!("CARGO_PKG_VERSION"), os_name(), std::env::consts::ARCH] {
            assert!(info.contains(part), "{info}");
        }
    }

    #[test]
    fn the_settings_buttons_menu_lists_every_page() {
        let rows = |developer| page_entries(developer).iter().filter(|e| matches!(e, Entry::Item(_))).count();
        assert_eq!(rows(true), page::pages().count());
        assert!(rows(false) <= rows(true));
    }

    #[test]
    fn devices_come_before_the_rest_and_only_when_there_are_some() {
        let one = Devices { inputs: vec![("mic".into(), "Mic".into())], ..Default::default() };
        assert_eq!(device_entries(&one, &Prefs::default()).len(), 3);
        assert!(device_entries(&Devices::default(), &Prefs::default()).is_empty());
    }

    #[test]
    fn only_pages_with_a_menu_open_one() {
        let prefs = Prefs::default();
        for page in [Page::Appearance, Page::VoiceVideo, Page::Account, Page::Keybinds] {
            assert_eq!(has_menu(page), !entries(page, &prefs, true).is_empty());
        }
    }
}
