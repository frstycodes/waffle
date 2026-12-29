// Save Screenshot: a still of what you're streaming, or of the game you're playing, as a PNG in Pictures/Waffle.
use std::path::{Path, PathBuf};

use gpui_kit::{AppContext as _, Context};

use crate::{
    Waffle,
    voice::{self, ShareSource, VideoFrame},
};

// Wider than any screen: the picture keeps its own size.
const FULL: u32 = 16_384;

fn folder() -> Option<PathBuf> {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })?;
    Some(PathBuf::from(home).join("Pictures").join("Waffle"))
}

// "Celeste 2026-12-25 at 08.22.33.png", with nothing a file name can't hold.
pub(crate) fn named(game: &str, at: &str, kind: &str) -> String {
    let game: String = game.chars().filter(|c| !c.is_control() && !r#"/\:*?"<>|"#.contains(*c)).take(80).collect();
    let game = game.trim().trim_start_matches('.');
    format!("{} {at}.{kind}", if game.is_empty() { "Screenshot" } else { game })
}

fn save(frame: &VideoFrame, path: &Path) -> Result<(), String> {
    let rgb: Vec<u8> = frame.bgra.as_chunks::<4>().0.iter().flat_map(|[b, g, r, _]| [*r, *g, *b]).collect();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    image::save_buffer(path, &rgb, frame.width, frame.height, image::ExtendedColorType::Rgb8).map_err(|e| e.to_string())
}

// The first window its process has.
fn window_of(pid: u32) -> Result<ShareSource, String> {
    let window = voice::shareable_windows()?.into_iter().find(|w| u32::try_from(w.pid) == Ok(pid));
    window.map(|w| ShareSource::Window(w.id)).ok_or_else(|| "its window isn't on screen".into())
}

impl Waffle {
    pub(crate) fn save_screenshot(&mut self, cx: &mut Context<Self>) {
        let streamed = self.call.as_ref().filter(|c| c.sharing.is_some()).and_then(|c| c.share_source);
        let game = self.games.mine.as_ref().map(|g| (g.pid, g.name.clone()));
        if streamed.is_none() && game.is_none() {
            return self.show_failure("Start a game or a stream to take a screenshot of it.", cx);
        }
        let Some(folder) = folder() else { return };
        let name = named(game.as_ref().map_or("Stream", |(_, name)| name), &chrono::Local::now().format("%Y-%m-%d at %H.%M.%S").to_string(), "png");
        let path = folder.join(name);
        let taken = cx.background_spawn(async move {
            let source = match (streamed, game) {
                (Some(source), _) => source,
                (None, Some((pid, _))) => window_of(pid)?,
                (None, None) => return Err("nothing to take one of".into()),
            };
            save(&voice::thumbnail(source, FULL)?, &path)
        });
        cx.spawn(async move |this, cx| {
            let result = taken.await;
            this.update(cx, |this, cx| match result {
                Ok(()) => this.show_toast("Screenshot saved to Pictures.", cx),
                Err(error) => this.show_failure(format!("Couldn't save the screenshot: {error}"), cx),
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): one picture, ended once it's saved, holding a WeakEntity
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_games_name_makes_a_file_name() {
        assert_eq!(named("NieR:Automata", "1", "png"), "NieRAutomata 1.png");
        assert_eq!(named("..", "1", "png"), "Screenshot 1.png");
        assert_eq!(named("///", "1", "png"), "Screenshot 1.png");
    }
}
