// Dragging a picture or a link out of a chat to the desktop or another app. A picture goes as a real file, so the
// original is fetched as the drag starts and is a file by the time the pointer leaves the window.
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex},
    time::Duration,
};

use gpui_kit::{App, Context, Div, ExternalDragPayload, FileDragPaths, ObjectFit, Render, Stateful, Window, base::TextSelection, div, img, prelude::*, px};

use crate::{
    palette,
    ui::{self, Squircle},
};

// How long leaving the window waits for a fetch still under way: nothing can be dragged out without it.
const FETCH_WAIT: Duration = Duration::from_millis(800);
const GHOST: f32 = 96.;
const LINK_GHOST: f32 = 280.;
const FOLDER: &str = "waffle-drag";
const KEEP: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Default)]
struct Slot {
    // None until the fetch ends, then the file it made, if any.
    file: Mutex<Option<Option<PathBuf>>>,
    ended: Condvar,
}

impl Slot {
    fn end(&self, file: Option<PathBuf>) {
        if let Ok(mut slot) = self.file.lock() {
            *slot = Some(file);
        }
        self.ended.notify_all();
    }

    fn wait(&self, limit: Duration) -> Option<PathBuf> {
        let slot = self.file.lock().ok()?;
        let (slot, _) = self.ended.wait_timeout_while(slot, limit, |file| file.is_none()).ok()?;
        slot.clone().flatten()
    }
}

#[derive(Clone)]
struct DragOut {
    url: String,
    slot: Arc<Slot>,
}

struct Ghost(String);

impl Render for Ghost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("DragOutGhost");
        // lint-allow(custom-surface): ui::media has no size of its own; this is the picture under the pointer
        div().size(px(GHOST)).squircle(ui::RADIUS_MD).overflow_hidden().opacity(0.8).child(img(self.0.clone()).size_full().object_fit(ObjectFit::Cover))
    }
}

/// Lets `tile` be dragged out of the window as the file at `url`; `still` is what follows the pointer.
pub(crate) fn draggable(tile: Stateful<Div>, url: &str, still: String) -> Stateful<Div> {
    let carried = DragOut { url: url.to_owned(), slot: Arc::default() };
    tile.on_drag(carried, move |drag, _, _, cx: &mut App| {
        let (url, slot) = (drag.url.clone(), drag.slot.clone());
        // lint-allow(detached-task): one download, which ends by filling the slot
        drop(crate::discord::runtime().spawn(async move { slot.end(fetch(&url).await) }));
        cx.new(|_| Ghost(still.clone()))
    })
    .external_drag_payload(|drag: &DragOut, _, _| Some(ExternalDragPayload::Files(FileDragPaths::new([(drag.slot.wait(FETCH_WAIT)?, false)]))))
}

struct LinkOut(String);

impl Render for LinkOut {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("LinkOut");
        ui::panel(cx).max_w(px(LINK_GHOST)).px_2().py_1().text_size(ui::TEXT_SM).text_color(palette::link(cx)).child(ui::line(self.0.clone()))
    }
}

/// Lets `part` be dragged out of the window as the web link `url`; anything else stays put.
pub(crate) fn draggable_link(part: Stateful<Div>, url: &str) -> Stateful<Div> {
    if !crate::link_preview::is_web(url) {
        return part;
    }
    part.on_drag(LinkOut(url.to_owned()), |link, _, window, cx: &mut App| {
        // The press began selecting the words under it, as any press on text does.
        TextSelection::clear(window, cx);
        cx.new(|_| LinkOut(link.0.clone()))
    })
    .external_drag_payload(|link: &LinkOut, _, _| Some(ExternalDragPayload::Url(link.0.clone())))
}

async fn fetch(url: &str) -> Option<PathBuf> {
    let bytes = reqwest::get(url).await.ok()?.error_for_status().ok()?.bytes().await.ok()?;
    let root = std::env::temp_dir().join(FOLDER);
    sweep(&root);
    // A folder of its own, so the file keeps its name beside another of the same name.
    let folder = root.join(format!("{:016x}", rand::random::<u64>()));
    std::fs::create_dir_all(&folder).ok()?;
    let file = folder.join(safe_name(url));
    std::fs::write(&file, bytes).ok()?;
    Some(file)
}

// Yesterday's drags.
fn sweep(root: &Path) {
    for entry in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let old = entry.metadata().and_then(|m| m.modified()).is_ok_and(|at| at.elapsed().is_ok_and(|age| age > KEEP));
        if old {
            _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

// The link's file name, without what a file name can't hold on every system.
pub(crate) fn safe_name(url: &str) -> String {
    let name: String = crate::message_menu::file_name(url).chars().filter(|c| !c.is_control() && !r#"\/:*?"<>|"#.contains(*c)).collect();
    match name.trim_matches(['.', ' ']) {
        "" => "download".into(),
        name => name.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dragged_file_keeps_its_name_and_stays_in_its_folder() {
        assert_eq!(safe_name("https://cdn.discordapp.com/attachments/1/2/cat.png?ex=1"), "cat.png");
        assert_eq!(safe_name("https://x.example/a/.."), "download");
        assert_eq!(safe_name(r"https://x.example/a/..\..\cat.png"), "cat.png");
    }

    #[test]
    fn leaving_the_window_waits_for_the_file_but_not_forever() {
        let slot = Arc::new(Slot::default());
        assert_eq!(slot.wait(Duration::from_millis(10)), None, "still fetching");
        let ends = slot.clone();
        std::thread::spawn(move || ends.end(Some("cat.png".into())));
        assert_eq!(slot.wait(Duration::from_secs(5)), Some("cat.png".into()));
        slot.end(None);
        assert_eq!(slot.wait(Duration::from_secs(5)), None, "a failed fetch drags nothing");
    }
}
