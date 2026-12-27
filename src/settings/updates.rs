// The Updates page: the version you're on, what the background updater is doing, the one action that
// moves it on (check, download, restart), the release notes, and whether downloads start by themselves.
use std::time::SystemTime;

use gpui_kit::{AnyElement, App, Context, FontWeight, IntoElement, Window, ParentElement, StatefulInteractiveElement, Styled, div, img};

use super::Section;
use crate::ui::Icon;
use crate::{
    Waffle,
    icons::Glyph,
    palette,
    ui::{self},
    updater::{CURRENT, Command, Status},
};

impl Waffle {
    pub(super) fn updates_page(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<Section> {
        let status = &self.updates.status;
        let notes_version = status.version().unwrap_or(CURRENT).to_owned();
        let notes = ui::settings_choice(ui::Item::setting("whats-new", true, cx).child(ui::settings_text(format!("What's new in {notes_version}"), Some("Release notes on GitHub"), cx)), cx)
            .child(div().text_color(palette::faint(cx)).child(Icon::new(Glyph::ChevronRight).size(ui::ICON_MD)))
            .on_click(move |_, _, cx: &mut App| cx.open_url(&crate::updater::release_notes(&notes_version)));
        let checked = self.updates.checked_at.map_or_else(|| "Not yet".to_owned(), |at| ui::ago_within_month(elapsed_ms(at)));
        let last_checked = ui::Item::setting("last-checked", true, cx).child(ui::settings_text("Last checked", None::<&str>, cx)).child(div().text_color(palette::muted(cx)).child(checked));
        let card = ui::Card::new(cx).child(self.update_status_row(window, cx)).child(notes).child(last_checked);
        vec![Section::keyed("Waffle", ui::settings_group("Waffle", cx).child(card).child(ui::settings_caption("Waffle checks for a new version about every hour.", cx)))]
    }

    // The app icon, the version, where the updater is, and the action that moves it on.
    fn update_status_row(&self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let status = &self.updates.status;
        let progress = match status {
            Status::Downloading { done, total: Some(total), .. } => Some(ui::Progress::new(*done as f32 / (*total).max(1) as f32).animated("update-progress").into_any_element()),
            Status::Downloading { total: None, .. } => Some(ui::Progress::indeterminate("update-progress").into_any_element()),
            _ => None,
        };
        let text = ui::col().min_h_0()
            .flex_1()
            .gap_0p5()
            .child(ui::line(format!("Waffle {CURRENT}")).font_weight(FontWeight::MEDIUM).text_color(palette::strong(cx)))
            .child(div().text_size(ui::TEXT_XS).line_height(ui::LINE_DETAIL).text_color(palette::muted(cx)).child(status_line(status, self.updates.updater.is_some())))
            .children(progress.map(|bar| div().pt_1p5().child(bar)));
        ui::Item::setting("update-status", false, cx).child(img(self.prefs.app_icon.asset()).size_12().flex_none()).child(text).child(self.update_action(cx)).into_any_element()
    }

    fn update_action(&self, cx: &mut Context<Self>) -> AnyElement {
        match &self.updates.status {
            Status::Ready(staged) => {
                let staged = staged.clone();
                ui::Button::new("restart-to-update-page").child("Restart to update").on_click(cx.listener(move |this, _, _, cx| this.request_restart(Some(staged.clone()), cx))).into_any_element()
            }
            Status::Available(_) | Status::DownloadFailed(_) => ui::Button::new("download-update").child("Download update").on_click(cx.listener(|this, _, _, cx| this.ask_updater(Command::Download, cx))).into_any_element(),
            status => {
                let busy = matches!(status, Status::Checking | Status::Downloading { .. } | Status::Installing(_));
                ui::Button::new("check-for-updates").variant(ui::ButtonVariant::Secondary)
                    .child("Check for updates")
                    .disabled(busy)
                    .loading(matches!(status, Status::Checking).then_some("Checking"))
                    .on_click(cx.listener(|this, _, _, cx| this.ask_updater(Command::Check, cx)))
                    .into_any_element()
            }
        }
    }

    // The menu bar's Check for Updates: the page says what comes of it.
    pub(crate) fn check_for_updates(&mut self, cx: &mut Context<Self>) {
        let (this, main) = (cx.weak_entity(), self.main_window);
        cx.defer(move |cx| {
            main.update(cx, |_, window, cx| {
                window.activate_window();
                this.update(cx, |this, cx| {
                    if this.me.is_some() {
                        this.open_settings(super::Page::Updates, window, cx);
                    }
                    this.ask_updater(Command::Check, cx);
                })
            })
            .ok();
        });
    }

    fn ask_updater(&mut self, command: Command, cx: &mut Context<Self>) {
        match &self.updates.updater {
            Some(updater) => updater.send(command),
            None => self.show_toast("Updates are off in development builds.", cx),
        }
    }

    // Turning it back on fetches what a check already found, rather than waiting for the next one.
    pub(super) fn set_auto_download(&mut self, on: bool, cx: &mut Context<Self>) {
        self.update_prefs(cx, |p| p.auto_download_updates = on);
        let Some(updater) = &self.updates.updater else { return };
        updater.set_auto(on);
        if on && matches!(self.updates.status, Status::Available(_)) {
            updater.send(Command::Download);
        }
    }
}

fn elapsed_ms(at: SystemTime) -> i64 {
    SystemTime::now().duration_since(at).map_or(0, |d| d.as_millis() as i64)
}

// The line under the version: where the updater is, in the user's words.
fn status_line(status: &Status, enabled: bool) -> String {
    match status {
        Status::Idle if !enabled => "Updates are off in this build".into(),
        Status::Idle => "Not checked yet".into(),
        Status::Checking => "Checking for updates…".into(),
        Status::UpToDate => "Up to date".into(),
        Status::Available(version) => format!("Waffle {version} is available"),
        Status::Downloading { version, done, total: Some(total) } => format!("Downloading {version}… {}%", done * 100 / (*total).max(1)),
        Status::Downloading { version, done, total: None } => format!("Downloading {version}… {} MB", done >> 20),
        Status::Installing(version) => format!("Installing Waffle {version}\u{2026}"),
        Status::Ready(staged) => format!("Waffle {} is ready to install", staged.version),
        Status::CheckFailed => "Couldn't reach GitHub. Waffle will try again within the hour.".into(),
        Status::DownloadFailed(version) => format!("Couldn't download {version}. Waffle will try again within the hour."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_line_names_each_state() {
        assert_eq!(status_line(&Status::Idle, false), "Updates are off in this build");
        assert_eq!(status_line(&Status::UpToDate, true), "Up to date");
        assert_eq!(status_line(&Status::Downloading { version: "0.8.0".into(), done: 42, total: Some(100) }, true), "Downloading 0.8.0… 42%");
        assert_eq!(status_line(&Status::Downloading { version: "0.8.0".into(), done: 3 << 20, total: None }, true), "Downloading 0.8.0… 3 MB");
        assert_eq!(status_line(&Status::Downloading { version: "0.8.0".into(), done: 0, total: Some(0) }, true), "Downloading 0.8.0… 0%");
        assert_eq!(status_line(&Status::Available("0.8.0".into()), true), "Waffle 0.8.0 is available");
    }
}
