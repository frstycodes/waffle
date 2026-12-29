// What's New: the notes of the version you're running, shown once on its first launch, as Discord shows its change
// log after an update. The nightly release writes them into assets/whats-new.md (tools/release_plan.py) in the same
// commit that bumps the version, so a build whose file names another version has nothing to show.
use gpui_kit::{App, AnyElement, Context, FontWeight, Hsla, Window, div, img, prelude::*, px};

use crate::{Waffle, overlays::backdrop, palette, ui, updater::CURRENT};

const NOTES: &str = include_str!("../assets/whats-new.md");
const WIDTH: f32 = ui::DIALOG_MD;
const HERO_HEIGHT: f32 = 200.;
const ART_WIDTH: f32 = 280.;
const RELEASES: &str = "https://github.com/frstycodes/waffle/releases";

// What the main window opens with, one after the other.
#[derive(Default)]
pub(crate) struct Greeting {
    pub notes: Option<Vec<Section>>,
    // Waits for the notes to close.
    pub try_out: Option<crate::settings::first_run::TryOut>,
}

// One heading of the notes and its lines.
#[derive(Debug, PartialEq)]
pub(crate) struct Section {
    title: &'static str,
    lines: Vec<&'static str>, // lint-allow(unbounded-growth): filled once from the bundled notes, a dozen lines at most
}

impl Waffle {
    // Opens the notes the first time this version runs; a version without notes is marked seen all the same.
    pub(crate) fn open_whats_new(&mut self, cx: &mut Context<Self>) {
        // A demo scene shows itself; `whats-new` is the one for the notes.
        if self.prefs.whats_new_seen.as_deref() == Some(CURRENT) || (cfg!(debug_assertions) && std::env::var_os("WAFFLE_DEMO").is_some()) {
            return;
        }
        self.update_prefs(cx, |p| p.whats_new_seen = Some(CURRENT.into()));
        self.show_whats_new(cx);
    }

    // Shows this version's notes, if it has any, whether or not they were seen.
    pub(crate) fn show_whats_new(&mut self, cx: &mut Context<Self>) {
        self.greeting.notes = sections(NOTES, CURRENT);
        self.redraw_overlays(cx);
    }

    fn close_whats_new(&mut self, cx: &mut Context<Self>) {
        self.greeting.notes = None;
        self.redraw_overlays(cx);
    }

    pub(crate) fn whats_new_overlay(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let notes = self.greeting.notes.as_ref()?;
        let hero = ui::row()
            .relative()
            .h(px(HERO_HEIGHT))
            .flex_none()
            .justify_center()
            .bg(gpui_kit::linear_gradient(180., gpui_kit::linear_color_stop(palette::accent_soft(cx), 0.), gpui_kit::linear_color_stop(palette::accent_soft(cx).opacity(0.), 1.)))
            .child(img(crate::illustration::Illustration::WhatsNew.path(cx)).w(px(ART_WIDTH)).h(px(ART_WIDTH * crate::illustration::SHAPE)))
            .child(div().absolute().top_3().right_3().child(ui::Button::close("whats-new-close").on_click(cx.listener(|this, _, _, cx| this.close_whats_new(cx)))));
        let heading = ui::col()
            .items_center()
            .gap_1()
            .child(div().text_size(ui::TEXT_LG).font_weight(FontWeight::BOLD).text_color(palette::strong(cx)).child("What's New"))
            .child(div().text_color(palette::muted(cx)).child(format!("Waffle {CURRENT}")));
        let sections: Vec<AnyElement> = notes.iter().map(|s| section(s, cx)).collect();
        let body = ui::DialogContent::scroll("whats-new-notes", std::iter::once(heading.into_any_element()).chain(sections), window, cx);
        let previous = ui::Button::new("whats-new-previous")
            .variant(ui::ButtonVariant::Link)
            .child("Missed an update? Check out our previous change logs")
            .on_click(|_, _, cx: &mut App| cx.open_url(RELEASES));
        let done = ui::Button::new("whats-new-done").child("Got it").on_click(cx.listener(|this, _, _, cx| this.close_whats_new(cx)));
        let footer = ui::row().justify_between().gap_3().px_6().pb_6().child(previous).child(done);
        let body = ui::col().min_h_0().flex_1().px_6().pb_4().child(body);
        let card = ui::col().min_h_0().flex_1().child(hero).child(body).child(footer);
        let card = div().id("whats-new").occlude().child(ui::Dialog::new("whats-new-dialog", WIDTH, card, window, cx));
        Some(ui::Dialog::modal(backdrop("whats-new-backdrop", cx), card, cx))
    }
}

// A heading in its type's colour, as Discord's change log tints New Features, Fixes and Improvements, then its lines.
fn section(section: &Section, cx: &App) -> AnyElement {
    let ink = section_ink(section.title, cx);
    let lines = section.lines.iter().map(|line| {
        ui::row()
            .items_start()
            .gap_2()
            .child(div().flex_none().pt_2().child(ui::Badge::dot().colors(ink, ink)))
            .child(div().flex_1().min_w_0().line_height(px(20.)).text_color(palette::text(cx)).child(*line)) // lint-allow(raw-px): the 14px body's 20px line, so the dot centres on its first line
    });
    ui::col()
        .gap_2()
        .child(div().text_size(ui::TEXT_XS).font_weight(FontWeight::BOLD).text_color(ink).child(section.title.to_uppercase()))
        .children(lines)
        .into_any_element()
}

fn section_ink(title: &str, cx: &App) -> Hsla {
    match title {
        "New Features" => palette::positive_ink(cx),
        "Fixes" => palette::danger_ink(cx),
        "Improvements" => palette::info_ink(cx),
        _ => palette::muted(cx),
    }
}

// `notes`' sections when its `# version` heading is `version`; None for another version or notes with no lines.
fn sections(notes: &'static str, version: &str) -> Option<Vec<Section>> {
    let mut lines = notes.lines();
    if lines.next()?.strip_prefix("# ")?.trim() != version {
        return None;
    }
    let mut out: Vec<Section> = Vec::new();
    for line in lines {
        if let Some(title) = line.strip_prefix("## ") {
            out.push(Section { title: title.trim(), lines: Vec::new() });
        } else if let (Some(item), Some(section)) = (line.strip_prefix("- "), out.last_mut()) {
            section.lines.push(item.trim());
        }
    }
    out.retain(|s| !s.lines.is_empty());
    (!out.is_empty()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_show_only_for_their_own_version() {
        let notes = "# 0.43.0\n\n## New Features\n- Snow\n- Hats\n\n## Fixes\n\n## Improvements\n- Faster\n";
        let got = sections(notes, "0.43.0").expect("notes for 0.43.0");
        assert_eq!(got, vec![Section { title: "New Features", lines: vec!["Snow", "Hats"] }, Section { title: "Improvements", lines: vec!["Faster"] }]);
        assert_eq!(sections(notes, "0.42.0"), None);
        assert_eq!(sections("# 0.43.0\n", "0.43.0"), None);
    }

}
