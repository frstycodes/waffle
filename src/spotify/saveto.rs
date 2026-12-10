// Save to: the + on a song opens this picker instead of liking at once. Liked Songs starts ticked when the song is
// saved nowhere, so leaving it untouched (a click away, Done) likes it as before; ticking a playlist before
// touching Liked Songs saves there instead. A song already saved opens with where it is, to add or take out.
// Cancel changes nothing. What changed shows in a toast with Undo.
use std::collections::BTreeSet;

use gpui_kit::{Anchor, AnyElement, Context, IntoElement, ParentElement, SharedString, Styled, component::Icon, div, prelude::*, px};

use super::{
    Track,
    catalog::{self, LIKED, LibraryItem},
    player::{Loaded, SpotifyPlayer, loaded},
};
use crate::ui::prelude::*;

const PICKER_WIDTH: f32 = 320.;
const PICKER_HEIGHT: f32 = 360.;
const ROW_ART: f32 = 40.;
const SKELETONS: usize = 4;

pub struct Picker {
    // The song the picker hangs from, and every song it saves (several from a menu on picked rows).
    pub track: Track,
    tracks: Vec<Track>,
    lists: Loaded<Vec<LibraryItem>>,
    // lint-allow(unbounded-growth): one per playlist you can edit, and the picker goes when it closes.
    before: BTreeSet<String>,
    checked: BTreeSet<String>,
    // Liked Songs was ticked for you; the first playlist ticked replaces it, unless you touched it.
    auto: bool,
    touched: bool,
}

// What a commit changed, to undo it from the toast.
pub struct Change {
    uris: Vec<String>,
    add: Vec<String>,
    drop: Vec<String>,
}

impl Picker {
    fn diff(&self) -> (Vec<String>, Vec<String>) {
        (self.checked.difference(&self.before).cloned().collect(), self.before.difference(&self.checked).cloned().collect())
    }

    fn toggle(&mut self, id: &str) {
        match id == LIKED {
            true => self.touched = true,
            false => {
                if self.auto && !self.touched {
                    self.checked.remove(LIKED);
                }
                self.touched = true;
            }
        }
        if !self.checked.remove(id) {
            self.checked.insert(id.to_owned());
        }
    }
}

impl SpotifyPlayer {
    pub(super) fn open_picker(&mut self, track: Track, cx: &mut Context<Self>) {
        if self.picker.as_ref().is_some_and(|p| super::player::same(&p.track, &track)) {
            return self.commit_picker(cx);
        }
        self.open_picker_for(vec![track], cx);
    }

    pub(super) fn open_picker_for(&mut self, tracks: Vec<Track>, cx: &mut Context<Self>) {
        self.commit_picker(cx);
        let Some(track) = tracks.first().cloned() else { return };
        self.menu = None;
        let one = tracks.len() == 1;
        let liked = one && self.is_liked(&track);
        let before: BTreeSet<String> = liked.then(|| LIKED.to_owned()).into_iter().collect();
        // One song saved nowhere starts with Liked Songs ticked; several start with nothing.
        let auto = one && before.is_empty();
        let checked = if auto { BTreeSet::from([LIKED.to_owned()]) } else { before.clone() };
        self.picker = Some(Picker { track: track.clone(), tracks, lists: Loaded::Loading, before, checked, auto, touched: false });
        let (api, uri) = (self.api.clone(), track.uri.clone().unwrap_or_default());
        self.spawn_load(cx, async move |this, cx| {
            let lists = api.browse(async move |link| catalog::editable(&link, &uri).await).await;
            this.update(cx, |this, cx| {
                let Some(p) = this.picker.as_mut() else { return };
                if let Ok(lists) = &lists
                    && p.tracks.len() == 1
                {
                    // Where the song is already counts as ticked from the start.
                    let present: Vec<String> = lists.iter().filter(|(_, has)| *has).map(|(l, _)| l.uri.clone()).collect();
                    p.before.extend(present.iter().cloned());
                    p.checked.extend(present);
                    if p.before.len() > usize::from(p.before.contains(LIKED)) && p.auto {
                        p.auto = false;
                        p.checked.remove(LIKED);
                    }
                }
                p.lists = loaded(lists.map(|l| l.into_iter().map(|(item, _)| item).collect()));
                cx.notify();
            })
            .ok();
        });
        cx.notify();
    }

    fn toggle_pick(&mut self, id: String, cx: &mut Context<Self>) {
        if let Some(p) = self.picker.as_mut() {
            p.toggle(&id);
            cx.notify();
        }
    }

    pub(super) fn cancel_picker(&mut self, cx: &mut Context<Self>) {
        if self.picker.take().is_some() {
            cx.notify();
        }
    }

    // Leaving the picker saves what it says: Liked Songs through your library, playlists through each list.
    pub(super) fn commit_picker(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self.picker.take() else { return };
        let (add, drop) = p.diff();
        cx.notify();
        if add.is_empty() && drop.is_empty() {
            return;
        }
        let uris: Vec<String> = p.tracks.iter().filter_map(|t| t.uri.clone()).collect();
        let names = self.list_names(&add, &drop, &p);
        self.apply(Change { uris, add, drop }, cx);
        self.toast_undo(names, cx);
    }

    // Applies a change (or its undo) and remembers it for the toast's Undo.
    fn apply(&mut self, change: Change, cx: &mut Context<Self>) {
        for (lists, on) in [(&change.add, true), (&change.drop, false)] {
            if lists.iter().any(|l| l == LIKED) {
                for u in &change.uris {
                    self.browse.liked.insert(u.clone(), on);
                }
            }
        }
        let (api, sent) = (self.api.clone(), (change.uris.clone(), change.add.clone(), change.drop.clone()));
        self.spawn_load(cx, async move |this, cx| {
            let (uris, add, drop) = sent;
            let touched: Vec<String> = add.iter().chain(&drop).cloned().collect();
            let done = api.browse(async move |link| save_to(&link, &uris, &add, &drop).await).await;
            this.update(cx, |this, cx| {
                if done.is_err() {
                    this.toast("Spotify didn't take all of that. Try again.".to_owned(), cx);
                }
                for list in touched {
                    this.reload_if_open(&list, cx);
                }
                cx.notify();
            })
            .ok();
        });
        self.undo = Some(change);
    }

    // The toast's Undo: the last change, the other way round.
    pub(super) fn undo(&mut self, cx: &mut Context<Self>) {
        let Some(change) = self.undo.take() else { return };
        self.apply(Change { uris: change.uris, add: change.drop, drop: change.add }, cx);
        self.undo = None;
        cx.notify();
    }

    // "Added to Liked Songs", "Added to Road trip and 2 more, taken out of Liked Songs".
    fn list_names(&self, add: &[String], drop: &[String], p: &Picker) -> String {
        let name = |id: &String| match (id.as_str(), &p.lists) {
            (LIKED, _) => "Liked Songs".to_owned(),
            (_, Loaded::Ready(lists)) => lists.iter().find(|l| l.uri == *id).map(|l| l.name.clone()).unwrap_or_default(),
            _ => String::new(),
        };
        let names = |ids: &[String]| match ids {
            [] => String::new(),
            [one] => name(one),
            [one, two] => format!("{} and {}", name(one), name(two)),
            [one, rest @ ..] => format!("{} and {} more", name(one), rest.len()),
        };
        match (add.is_empty(), drop.is_empty()) {
            (false, true) => format!("Added to {}", names(add)),
            (true, false) => format!("Taken out of {}", names(drop)),
            _ => format!("Added to {}, taken out of {}", names(add), names(drop)),
        }
    }

    // The picker card, hanging from the + it was opened from.
    pub(super) fn picker_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.entity().downgrade();
        ui::Popover::floating_from("spotify-picker", Anchor::TopRight, self.picker_content(cx), move |_, cx| {
            this.update(cx, |this, cx| this.commit_picker(cx)).ok();
        })
        .into_any_element()
    }

    fn picker_content(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(p) = self.picker.as_ref() else { return div().into_any_element() };
        let (add, drop) = p.diff();
        let changed = !add.is_empty() || !drop.is_empty();
        let summary = if changed { self.list_names(&add, &drop, p) } else { "No changes".to_owned() };
        let head = ui::col()
            .px_2()
            .pt_1()
            .pb_2()
            .child(div().text_size(TEXT_MD).font_weight(gpui_kit::FontWeight::BOLD).text_color(palette::strong(cx)).child(if p.tracks.len() > 1 { format!("Save {} songs to", p.tracks.len()) } else { "Save to".to_owned() }))
            .child(ui::line(summary).text_size(TEXT_XS).text_color(if changed { palette::accent_ink(cx) } else { palette::muted(cx) }));
        let liked = self.pick_row(LIKED, "Liked Songs", None, Glyph::Heart, p.checked.contains(LIKED), cx);
        let lists: Vec<AnyElement> = match &p.lists {
            Loaded::Ready(lists) => lists.iter().map(|l| self.pick_row(&l.uri, &l.name, l.image.clone(), Glyph::Folder, p.checked.contains(&l.uri), cx)).collect(),
            Loaded::Loading => vec![ui::Skeleton::cover_rows("spotify-picker-loading", SKELETONS, ROW_ART).into_any_element()],
            Loaded::Failed(_) => vec![div().p_2().text_size(TEXT_XS).text_color(palette::muted(cx)).child("Spotify didn't send your playlists.").into_any_element()],
        };
        // lint-allow(unvirtualized-list): the playlists you can edit, a couple of hundred at most.
        let list = ui::col().id("spotify-picker-list").gap_0p5().overflow_y_scroll().child(liked).children(lists);
        let foot = ui::row()
            .justify_end()
            .gap_2()
            .pt_2()
            .child(ui::Button::new("spotify-picker-cancel").variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::Sm).child("Cancel").on_click(cx.listener(|this, _, _, cx| this.cancel_picker(cx))))
            .child(ui::Button::new("spotify-picker-done").size(ui::ButtonSize::Sm).child("Done").on_click(cx.listener(|this, _, _, cx| this.commit_picker(cx))));
        ui::PopoverContent::new(cx).id("spotify-picker-card").occlude().w(px(PICKER_WIDTH)).max_h(px(PICKER_HEIGHT)).p_2().flex().flex_col().child(head).child(list.flex_1().min_h_0()).child(foot).into_any_element()
    }

    fn pick_row(&self, id: &str, name: &str, image: Option<String>, glyph: Glyph, on: bool, cx: &mut Context<Self>) -> AnyElement {
        let art = match image {
            Some(src) => ui::artwork(Some(SharedString::from(src)), ROW_ART).into_any_element(),
            None => ui::row().size(px(ROW_ART)).flex_none().justify_center().bg(palette::selected(cx)).child(Icon::new(glyph).size(ICON_MD).text_color(palette::accent_ink(cx))).into_any_element(),
        };
        let mark = Icon::new(if on { Glyph::CheckCircle } else { Glyph::PlusCircle }).size(ICON_LG).text_color(if on { palette::accent_ink(cx) } else { palette::faint(cx) });
        let picked = id.to_owned();
        ui::Item::new(SharedString::from(format!("spotify-pick-{id}")), name.to_owned(), cx).lead(art).trailing(mark).on_click(cx.listener(move |this, _, _, cx| this.toggle_pick(picked.clone(), cx))).into_any_element()
    }
}

// Saves `uris` into the lists in `add` and takes them out of those in `drop`.
async fn save_to(link: &super::link::Link, uris: &[String], add: &[String], drop: &[String]) -> Result<(), String> {
    for list in add {
        match list.as_str() {
            LIKED => catalog::save(link, uris, true).await?,
            list => catalog::add_to_playlist(link, list, uris).await?,
        }
    }
    for list in drop {
        if list == LIKED {
            catalog::save(link, uris, false).await?;
            continue;
        }
        let mut uids = Vec::new();
        for uri in uris {
            uids.extend(catalog::place_in(link, list, uri).await?);
        }
        if !uids.is_empty() {
            catalog::remove_from_playlist(link, list, &uids).await?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picker(before: &[&str], auto: bool) -> Picker {
        let before: BTreeSet<String> = before.iter().map(|s| (*s).to_owned()).collect();
        let checked = if auto { BTreeSet::from([LIKED.to_owned()]) } else { before.clone() };
        Picker { track: Track::default(), tracks: vec![Track::default()], lists: Loaded::Loading, before, checked, auto, touched: false }
    }

    #[test]
    fn the_first_playlist_ticked_replaces_the_liked_default() {
        let mut p = picker(&[], true);
        assert_eq!(p.diff().0, vec![LIKED.to_owned()], "untouched, it likes the song");
        p.toggle("spotify:playlist:road");
        assert_eq!(p.diff(), (vec!["spotify:playlist:road".to_owned()], vec![]));
        p.toggle(LIKED);
        assert_eq!(p.diff().0.len(), 2, "once touched, Liked Songs stays as set");
    }

    #[test]
    fn a_saved_song_opens_where_it_is_and_unticking_takes_it_out() {
        let mut p = picker(&[LIKED, "spotify:playlist:a"], false);
        assert_eq!(p.diff(), (vec![], vec![]));
        p.toggle("spotify:playlist:a");
        assert_eq!(p.diff(), (vec![], vec!["spotify:playlist:a".to_owned()]));
    }
}
