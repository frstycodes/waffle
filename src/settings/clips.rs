// The Clips page: whether to keep the last stretch of your stream, how much of it and where, whether others may have
// your voice in theirs, and the clips you've saved.
use std::time::SystemTime;

use gpui_kit::{AnyElement, ClickEvent, Context, Div, FontWeight, IntoElement, MouseButton, MouseDownEvent, SharedString, Window, div, prelude::*, px};

use super::{Section, SwitchRow, registry};
use crate::{
    Waffle,
    clips::{Clip, LENGTHS, library},
    hotkeys::{self, Action},
    menu::{Entry, item},
    palette,
    ui::prelude::*,
};

const RECORDER_BASIS: f32 = 240.;
// Clips shown before "Show more", and how many more each press adds.
const SHOWN: usize = 6;
const GROUP: &str = "Clips";
const ALL: &str = "All Clips";

impl Waffle {
    pub(super) fn clips_page(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<Section> {
        if !crate::voice::clips::SUPPORTED {
            return Vec::new();
        }
        let shown = window.use_keyed_state("clips-shown", cx, |_, _| SHOWN);
        let most = *shown.read(cx);
        let clips = library(cx).map(<[Clip]>::to_vec);
        let body = match clips {
            None => ui::Card::new(cx).child(ui::Item::setting("clips-reading", false, cx).child(ui::Skeleton::new("clips-reading-line").w_full().h_4())),
            Some(clips) if clips.is_empty() => ui::Card::new(cx).child(ui::Item::setting("clips-none", false, cx).child(ui::settings_text("You haven't clipped anything yet!", Some(self.how_to_clip()), cx))),
            Some(clips) => {
                let left = clips.len().saturating_sub(most);
                let cards: Vec<AnyElement> = clips.iter().take(most).map(|clip| clip_card(clip, cx)).collect();
                let more = (left > 0).then(|| {
                    ui::Button::new("clips-more").variant(ui::ButtonVariant::Secondary).child(format!("Show {} more", left.min(SHOWN))).on_click(move |_, _, cx| {
                        shown.update(cx, |shown, cx| {
                            *shown += SHOWN;
                            cx.notify(); // lint-allow(global-notify): notifies the count's own entity, not Waffle
                        });
                    })
                });
                ui::col().gap_4().items_start().child(div().w_full().grid().grid_cols(2).gap_4().children(cards)).children(more)
            }
        };
        vec![self.clip_settings(window, cx), Section::keyed(ALL, ui::settings_group(ALL, cx).child(body))]
    }

    fn how_to_clip(&self) -> String {
        let keys = self.prefs.keybinds.iter().find(|k| k.action == Action::SaveClip && k.enabled).and_then(|k| k.keys.as_deref());
        if !self.prefs.extras.clips.enabled {
            return "Turn on Enable Clipping, then capture clips while you're streaming.".into();
        }
        match keys {
            Some(keys) => format!("Use {} to capture a clip while streaming.", hotkeys::display(keys)),
            None => "Use Save Clip in your stream's menu to capture a clip while streaming.".into(),
        }
    }

    fn clip_settings(&self, window: &mut Window, cx: &mut Context<Self>) -> Section {
        let prefs = &self.prefs.extras.clips;
        let text = |id: &str| registry::SETTINGS.iter().find(|s| s.id == id).map_or(("", None), |s| (s.title, s.caption));
        let row = |id: &'static str, cx: &mut Context<Self>| ui::Item::setting(id, true, cx).child(ui::settings_text(text(id).0, text(id).1, cx));
        let enable = self.switch_row(SwitchRow { id: "clips-enabled", title: text("clips-enabled").0, detail: text("clips-enabled").1, on: prefs.enabled, enabled: true, field: |p| &mut p.extras.clips.enabled }, false, window, cx);
        let mut card = ui::Card::new(cx).child(enable);
        if prefs.enabled {
            let this = cx.weak_entity();
            let chosen = LENGTHS.iter().position(|s| *s == prefs.seconds).unwrap_or(0);
            let length = ui::ToggleGroup::new("clips-length-choice").flex_none().items(&["30 s", "1 min", "2 min"].map(ui::Tab::new)).value(chosen).on_value_change(move |i, _, cx| {
                this.update(cx, |this, cx| this.update_prefs(cx, |p| p.extras.clips.seconds = LENGTHS[i.min(LENGTHS.len() - 1)])).ok();
            });
            let bound = self.prefs.keybinds.iter().position(|k| k.action == Action::SaveClip);
            let recorder = bound.map(|i| self.keybind_recorder(i, cx).flex_basis(px(RECORDER_BASIS)).flex_shrink(1.));
            let reminders = self.switch_row(SwitchRow { id: "clips-reminders", title: text("clips-reminders").0, detail: text("clips-reminders").1, on: prefs.reminders, enabled: true, field: |p| &mut p.extras.clips.reminders }, true, window, cx);
            card = card.child(row("clips-length", cx).child(length)).when_some(recorder, |card, recorder| card.child(row("clips-key", cx).child(recorder))).child(reminders);
        }
        let folder = prefs.folder();
        let place = folder.as_ref().and_then(|f| f.file_name()).map(|n| n.to_string_lossy().into_owned());
        let open = folder.map(|folder| {
            ui::Button::new("clips-folder-open").variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::Sm).child("Show Folder").on_click(cx.listener(move |this, _, _, cx| {
                let folder = folder.clone();
                match folder.exists() {
                    true => cx.reveal_path(&folder),
                    false => this.show_toast("The folder is made with your first clip.", cx),
                }
            }))
        });
        let change = ui::Button::new("clips-folder-change").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).child("Change").on_click(cx.listener(|this, _, _, cx| this.choose_clips_folder(cx)));
        let where_to = ui::Item::setting("clips-folder", true, cx).child(ui::settings_text(text("clips-folder").0, place, cx)).children(open).child(change);
        Section::keyed(GROUP, ui::settings_group(GROUP, cx).child(card.child(where_to)).child(ui::settings_caption("A clip is what your viewers saw and heard: your stream, your voice, and the voices of people who allow it.", cx)))
    }
}

// The clip to play in place, over its title and when it was taken.
fn clip_card(clip: &Clip, cx: &mut Context<Waffle>) -> AnyElement {
    let key = clip.path.display().to_string();
    let id = |part: &str| SharedString::from(format!("clip-{part}-{key}"));
    let player = crate::video::tile(format!("clip-{key}"), &clip.url(), "", cx);
    let picture = div().w_full().aspect_ratio(16. / 9.).overflow_hidden().squircle(ui::RADIUS_MD).bg(palette::surface(palette::Level::Rail, cx)).child(player);
    let ago = SystemTime::now().duration_since(clip.taken).map_or(0, |d| d.as_millis() as i64);
    let detail = format!("{} \u{b7} {}", crate::playback::time_label(clip.length), ui::ago(ago));
    let text = ui::col().flex_1().child(ui::truncating(id("title"), clip.title.clone()).font_weight(FontWeight::MEDIUM).text_color(palette::strong(cx))).child(ui::line(detail).text_size(ui::TEXT_DETAIL).line_height(ui::LINE_DETAIL).text_color(palette::muted(cx)));
    let (shared, from_dots, from_right) = (clip.clone(), clip.clone(), clip.clone());
    let share = ui::Button::new(id("share")).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).child("Share Clip").on_click(cx.listener(move |this, _, window, cx| this.share_clip(&shared, window, cx)));
    let dots = ui::Button::new(id("more")).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconSm).icon(Glyph::MoreVertical).tooltip_text("More").on_click(cx.listener(move |this, e: &ClickEvent, _, cx| this.open_menu(e.position(), clip_menu(&from_dots), cx)));
    let foot: Div = ui::row().gap_2().child(text).child(share).child(dots);
    ui::col().id(id("card")).gap_2().child(picture).child(foot).on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &MouseDownEvent, _, cx| this.open_menu(e.position, clip_menu(&from_right), cx))).into_any_element()
}

fn clip_menu(clip: &Clip) -> Vec<Entry> {
    let (shared, named, path, gone) = (clip.clone(), clip.clone(), clip.path.clone(), clip.clone());
    vec![
        item("Share Clip", move |this, window, cx| this.share_clip(&shared, window, cx)).icon(Glyph::ArrowRight).entry(),
        item("Rename", move |this, window, cx| this.rename_clip(named.clone(), window, cx)).icon(Glyph::Pen).entry(),
        item("Show in Folder", move |_, _, cx| cx.reveal_path(&path)).icon(Glyph::Folder).entry(),
        Entry::Separator,
        item("Delete Clip", move |this, _, cx| this.ask_delete_clip(gone.clone(), cx)).icon(Glyph::Trash).danger().entry(),
    ]
}
