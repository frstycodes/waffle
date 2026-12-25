// The Advanced page's own rows: with Developer mode on, the crash logs Waffle kept (crash.rs), each one
// saved anywhere through the system save panel, and the folder one click away.
use gpui_kit::{App, AppContext as _, Context, ParentElement, SharedString, StatefulInteractiveElement, Styled, div, prelude::FluentBuilder as _};

use super::{Section, extras::Own, registry};
use crate::{
    Waffle, palette,
    ui::{self},
};

// The newest few; the folder holds the rest.
const SHOWN: usize = 5;

// Where Diagnostic Audio Recording leaves its files.
pub(super) fn recordings_dir() -> Option<std::path::PathBuf> {
    Some(crate::data_dir()?.join("voice-recordings"))
}

impl Waffle {
    // Experiments apply only while Developer mode is on, so turning it off returns every one to the default.
    pub(crate) fn set_developer_mode(&mut self, on: bool) {
        self.developer_mode = on;
    }

    pub(super) fn advanced_page(&self, cx: &mut Context<Self>) -> Vec<Section> {
        if !self.developer_mode {
            return Vec::new();
        }
        let logs = self.settings.as_ref().map(|v| v.crash_logs.as_slice()).unwrap_or_default();
        let mut card = ui::Card::new(cx);
        if logs.is_empty() {
            card = card.child(ui::Item::setting("crash-logs", false, cx).child(ui::settings_text("No crashes recorded", None::<&str>, cx)));
        }
        for (i, log) in logs.iter().take(SHOWN).enumerate() {
            let when = chrono::DateTime::from_timestamp(log.unix, 0).map(|t| t.with_timezone(&chrono::Local).format(&format!("%b %-d, {}", crate::chat::time_format(false))).to_string()).unwrap_or_default();
            let path = log.path.clone();
            let save = ui::Button::new(("crash-save", i)).variant(ui::ButtonVariant::Secondary).child("Save…").on_click(cx.listener(move |this, _, _, cx| this.save_crash_log(path.clone(), cx)));
            let row = ui::Item::setting(if i == 0 { "crash-logs".to_owned() } else { format!("crash-log-{i}") }, i > 0, cx);
            card = card.child(row.child(ui::settings_text(when, Some(log.summary.clone()), cx)).child(save));
        }
        let folder = crate::crash::dir();
        let show = (!logs.is_empty()).then(|| {
            ui::settings_choice(ui::Item::setting("crash-folder", true, cx).child(ui::settings_text("Show in folder", Some(format!("{} saved", logs.len())), cx)), cx)
                .child(div().text_color(palette::faint(cx)).child(crate::ui::Icon::new(crate::icons::Glyph::ChevronRight).size(ui::ICON_MD)))
                .when_some(folder, |row, dir| row.on_click(move |_, _, cx: &mut App| cx.reveal_path(&dir)))
        });
        let caption = "Waffle keeps its last 20 crashes. Attach one when you report a bug; it holds no messages or tokens.";
        vec![self.diagnostics_section(cx), Section::keyed("Crash logs", ui::settings_group("Crash logs", cx).child(card.children(show)).child(ui::settings_caption(caption, cx)))]
    }

    // Discord's voice debugging switches, each with the folder it writes to.
    fn diagnostics_section(&self, cx: &mut Context<Self>) -> Section {
        let rows = [("stream-info", Own::StreamInfo, None), ("debug-logging", Own::DebugLog, crate::crash::debug_log::dir()), ("record-voice", Own::RecordVoice, recordings_dir())];
        let mut card = ui::Card::new(cx);
        for (i, (id, own, folder)) in rows.into_iter().enumerate() {
            let Some(setting) = registry::SETTINGS.iter().find(|s| s.id == id) else { continue };
            let on = *own.of(&mut self.prefs.extras.clone());
            let show = folder.filter(|_| on).map(|dir| {
                ui::Button::new(SharedString::from(format!("{id}-folder"))).variant(ui::ButtonVariant::Secondary).child("Show Folder").on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    cx.reveal_path(&dir);
                })
            });
            let switch = ui::Switch::new(SharedString::from(format!("{id}-switch"))).checked(on).on_click(cx.listener(move |this, _, _, cx| this.update_prefs(cx, |p| *own.of(&mut p.extras) = !on)));
            card = card.child(ui::Item::setting(id, i > 0, cx).child(ui::settings_text(setting.title, setting.caption, cx)).children(show).child(switch));
        }
        Section::keyed("Diagnostics", ui::settings_group("Diagnostics", cx).child(card).child(ui::settings_caption("These stay on this computer until you share them.", cx)))
    }

    pub(super) fn load_crash_logs(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let logs = cx.background_spawn(async { crate::crash::saved() }).await;
            this.update(cx, |this, cx| {
                if let Some(view) = &mut this.settings {
                    view.crash_logs = logs;
                    // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
                    cx.notify();
                }
            })
            .ok();
        })
        // lint-allow(detached-task): one read of the crash folder, dropped if the settings window closed meanwhile
        .detach();
    }

    fn save_crash_log(&mut self, path: std::path::PathBuf, cx: &mut Context<Self>) {
        // Windows sets USERPROFILE, not HOME.
        let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
        let downloads = home.map(|h| std::path::PathBuf::from(h).join("Downloads")).unwrap_or_default();
        let name = path.file_name().and_then(|n| n.to_str()).map(|n| format!("waffle-{n}"));
        let target = cx.prompt_for_new_path(&downloads, name.as_deref());
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(to))) = target.await else { return };
            let (from, dest) = (path.clone(), to.clone());
            let result = cx.background_executor().spawn(async move { std::fs::copy(&from, &dest) }).await;
            this.update(cx, |this, cx| match result {
                Ok(_) => cx.reveal_path(&to),
                Err(e) => this.show_failure(format!("Couldn't save the crash log: {e}"), cx),
            })
            .ok();
        })
        // lint-allow(detached-task): ends after the one save-dialog answer and copy, and only updates the view if it is still alive
        .detach();
    }
}
