// Clips: the last stretch of your own stream, saved as a file with a key or from the stream's menu. The recording is
// `voice::clips`; here is what you've chosen about it, the saving, and the folder the clips are kept in.
use std::{
    path::{Path, PathBuf},
    rc::Rc,
    sync::{Mutex, PoisonError},
    time::{Duration, SystemTime},
};

use gpui_kit::{App, AppContext as _, Context, Global, Window};
use serde::{Deserialize, Serialize};

use crate::{
    Waffle,
    games::screenshot::named,
    icons::Glyph,
    settings::{Page, proto::picks::Pick},
    toast::ToastAction,
    voice::clips::{self as recorder, SUPPORTED},
};

/// Discord's lengths, in seconds; the first is its default.
pub(crate) const LENGTHS: [u16; 3] = [30, 60, 120];
const FAILED: &str = "Unable to save clip";
// How a clip's file is named to the video player, which otherwise plays only what's on a server.
const SCHEME: &str = "clip:";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClipPrefs {
    pub enabled: bool,
    pub seconds: u16,
    // Say so after a clip, with the way to it.
    pub reminders: bool,
    // None is `default_folder`.
    pub folder: Option<PathBuf>,
}

impl Default for ClipPrefs {
    fn default() -> Self {
        Self { enabled: false, seconds: LENGTHS[0], reminders: true, folder: None }
    }
}

impl ClipPrefs {
    pub(crate) fn folder(&self) -> Option<PathBuf> {
        self.folder.clone().or_else(default_folder)
    }

    fn length(&self) -> Duration {
        Duration::from_secs(self.seconds.clamp(LENGTHS[0], LENGTHS[2]).into())
    }
}

fn default_folder() -> Option<PathBuf> {
    let (home, videos) = if cfg!(windows) { ("USERPROFILE", "Videos") } else { ("HOME", "Movies") };
    Some(PathBuf::from(std::env::var_os(home)?).join(videos).join("Waffle Clips"))
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Clip {
    pub path: PathBuf,
    pub title: String,
    pub taken: SystemTime,
    pub length: Duration,
}

impl Clip {
    pub(crate) fn url(&self) -> String {
        format!("{SCHEME}{}", self.path.display())
    }
}

/// The clips in the folder, newest first; None until it's been read.
#[derive(Default)]
pub(crate) struct Library(pub Option<Vec<Clip>>);

impl Global for Library {}

// The folder the library shows: the only place the player reads a file on this computer from.
static FOLDER: Mutex<Option<PathBuf>> = Mutex::new(None);

/// The file behind a clip's address, when it is one of the library's.
pub(crate) fn file_of(url: &str) -> Option<PathBuf> {
    let path = PathBuf::from(url.strip_prefix(SCHEME)?);
    let folder = FOLDER.lock().unwrap_or_else(PoisonError::into_inner);
    (is_clip(&path) && folder.is_some() && path.parent() == folder.as_deref()).then_some(path)
}

fn is_clip(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("mp4"))
}

fn read(folder: &Path) -> Vec<Clip> {
    let mut clips: Vec<Clip> = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| is_clip(p)).filter_map(|p| about(&p)).collect();
    clips.sort_by_key(|clip| std::cmp::Reverse(clip.taken));
    clips
}

// None for a file that isn't a video, or is still being written.
fn about(path: &Path) -> Option<Clip> {
    let file = std::fs::File::open(path).ok()?;
    let meta = file.metadata().ok()?;
    let mp4 = mp4::Mp4Reader::read_header(std::io::BufReader::new(file), meta.len()).ok()?;
    let length = mp4.tracks().values().map(|t| t.duration()).max()?;
    Some(Clip { path: path.to_owned(), title: path.file_stem()?.to_string_lossy().into_owned(), taken: meta.modified().ok()?, length })
}

// `title` as the name of a file beside `path`, or why it can't be.
fn renamed(path: &Path, title: &str) -> Result<PathBuf, String> {
    let title: String = title.chars().filter(|c| !c.is_control() && !r#"/\:*?"<>|"#.contains(*c)).take(80).collect();
    let title = title.trim().trim_start_matches('.').trim_end_matches('.');
    if title.is_empty() {
        return Err("Give the clip a title.".into());
    }
    let to = path.with_file_name(format!("{title}.mp4"));
    if to != path && to.exists() {
        return Err(format!("There's already a clip called {title}."));
    }
    Ok(to)
}

impl Waffle {
    /// Tells the recorder and the call what's chosen now.
    pub(crate) fn sync_clips(&self) {
        let prefs = &self.prefs.extras.clips;
        let on = prefs.enabled && SUPPORTED;
        recorder::set(on.then(|| prefs.length()));
        if recorder::set_own_flags(on, self.account_settings.pick(Pick::ClipVoice) != 0)
            && let Some(call) = &self.call
        {
            call.session.tell_flags();
        }
    }

    /// The key: quiet while Clips is off, since the keys may mean something elsewhere.
    pub(crate) fn capture_clip(&mut self, cx: &mut Context<Self>) {
        if !self.prefs.extras.clips.enabled || !SUPPORTED || self.call.is_none() {
            return;
        }
        if !recorder::recording() {
            return self.show_toast("Start streaming to capture a clip.", cx);
        }
        let (Some(taken), Some(folder)) = (recorder::take(), self.prefs.extras.clips.folder()) else {
            return self.show_failure(FAILED, cx);
        };
        let game = self.games.mine.as_ref().map_or("Clip", |g| &g.name);
        let path = folder.join(named(game, &chrono::Local::now().format("%Y-%m-%d at %H.%M.%S").to_string(), "mp4"));
        self.show_working("Saving clip", cx);
        let written = cx.background_spawn(async move { recorder::write(&taken, &path) });
        cx.spawn(async move |this, cx| {
            let result = written.await;
            this.update(cx, |this, cx| match result {
                Ok(()) => this.clip_saved(cx),
                Err(error) => this.show_failure(format!("{FAILED}: {error}"), cx),
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): one clip, ended once it's saved, holding a WeakEntity
    }

    fn clip_saved(&mut self, cx: &mut Context<Self>) {
        self.load_clips(cx);
        if !self.prefs.extras.clips.reminders {
            return self.show_toast("Clip saved", cx);
        }
        let run = Rc::new(|this: &mut Waffle, cx: &mut Context<Waffle>| this.view_clips(cx));
        self.show_toast_action("You recently captured a clip!", ToastAction { glyph: Glyph::Scissors, detail: None, label: "View Clips".into(), run }, cx);
    }

    pub(crate) fn view_clips(&mut self, cx: &mut Context<Self>) {
        let (this, main) = (cx.weak_entity(), self.main_window);
        cx.defer(move |cx| {
            main.update(cx, |_, window, cx| this.update(cx, |this, cx| this.open_settings(Page::Clips, window, cx)).ok()).ok();
        });
    }

    /// Reads the folder again.
    pub(crate) fn load_clips(&mut self, cx: &mut Context<Self>) {
        let Some(folder) = self.prefs.extras.clips.folder() else { return };
        *FOLDER.lock().unwrap_or_else(PoisonError::into_inner) = Some(folder.clone());
        let read = cx.background_spawn(async move { read(&folder) });
        cx.spawn(async move |this, cx| {
            let clips = read.await;
            this.update(cx, |this, cx| {
                let library = cx.default_global::<Library>();
                if library.0.as_ref() == Some(&clips) {
                    return;
                }
                library.0 = Some(clips);
                if this.settings.is_some() {
                    cx.notify(); // lint-allow(global-notify): the settings window is built in Waffle's own render_root, so only an app redraw shows the clips
                }
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): one read of the clips folder, holding a WeakEntity
    }

    /// Puts the clip in the box of the chat behind Settings, where it can still be trimmed.
    pub(crate) fn share_clip(&mut self, clip: &Clip, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_attach_here() {
            return self.show_failure("Open a channel or a DM you can send files in, then share the clip.", cx);
        }
        self.close_settings(cx);
        if self.settings.is_none() {
            self.add_files(vec![clip.path.clone()], window, cx);
        }
    }

    pub(crate) fn rename_clip(&mut self, clip: Clip, window: &mut Window, cx: &mut Context<Self>) {
        let title = clip.title.clone();
        self.prompt("Clip Title", "", &title, "Save", move |this, title, _, cx| {
            let from = clip.path.clone();
            this.change_clips(cx, move || {
                let to = renamed(&from, &title)?;
                // lint-allow(main-thread-io): `change_clips` runs this in the background
                std::fs::rename(&from, to).map_err(|e| format!("Couldn't rename the clip: {e}"))
            });
        }, window, cx);
    }

    pub(crate) fn ask_delete_clip(&mut self, clip: Clip, cx: &mut Context<Self>) {
        let body = format!("Deleting a clip cannot be undone. Would you like to delete {} in Waffle & remove the file from your computer?", clip.title);
        self.confirm_delete("Delete this clip?", body, "Delete", move |this, _, cx| {
            let path = clip.path.clone();
            // lint-allow(main-thread-io): `change_clips` runs this in the background
            this.change_clips(cx, move || std::fs::remove_file(path).map_err(|e| format!("Couldn't delete the clip: {e}")));
        }, cx);
    }

    // Does something to the folder's files off the main thread, then shows what's in it.
    fn change_clips(&mut self, cx: &mut Context<Self>, change: impl FnOnce() -> Result<(), String> + Send + 'static) {
        let changed = cx.background_spawn(async move { change() });
        cx.spawn(async move |this, cx| {
            let result = changed.await;
            this.update(cx, |this, cx| {
                if let Err(error) = result {
                    this.show_failure(error, cx);
                }
                this.load_clips(cx);
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): one change to one file, holding a WeakEntity
    }

    pub(crate) fn choose_clips_folder(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(gpui_kit::PathPromptOptions { files: false, directories: true, multiple: false, prompt: None });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else { return };
            let Some(folder) = paths.into_iter().next() else { return };
            this.update(cx, |this, cx| {
                this.update_prefs(cx, |p| p.extras.clips.folder = Some(folder));
                this.load_clips(cx);
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): ends once the folder prompt resolves, holding a WeakEntity
    }
}

pub(crate) fn library(cx: &App) -> Option<&[Clip]> {
    cx.try_global::<Library>()?.0.as_deref()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_lists_its_videos_newest_first_and_nothing_else() {
        let folder = std::env::temp_dir().join(format!("waffle-clips-{:x}", rand::random::<u32>()));
        std::fs::create_dir_all(&folder).unwrap();
        let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/video-aac.mp4");
        for (name, age) in [("old.mp4", 100), ("new.mp4", 1)] {
            std::fs::copy(&sample, folder.join(name)).unwrap();
            let file = std::fs::File::options().write(true).open(folder.join(name)).unwrap();
            file.set_modified(SystemTime::now() - Duration::from_secs(age)).unwrap();
        }
        std::fs::write(folder.join("half.mp4"), b"not a video").unwrap();
        std::fs::write(folder.join("notes.txt"), b"").unwrap();
        let clips = read(&folder);
        assert_eq!(clips.iter().map(|c| c.title.as_str()).collect::<Vec<_>>(), ["new", "old"]);
        assert!(clips[0].length > Duration::ZERO);
        assert_eq!(renamed(&clips[0].path, " ace / clutch. ").unwrap(), folder.join("ace  clutch.mp4"));
        assert_eq!(renamed(&clips[0].path, "new").unwrap(), clips[0].path, "its own name is free");
        assert!(renamed(&clips[0].path, "old").is_err() && renamed(&clips[0].path, " / ").is_err());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn only_the_librarys_files_can_be_played() {
        *FOLDER.lock().unwrap() = Some("/clips".into());
        assert_eq!(file_of("clip:/clips/a.mp4"), Some("/clips/a.mp4".into()));
        for url in ["clip:/etc/a.mp4", "clip:/clips/../etc/a.mp4", "clip:/clips/a.txt", "/clips/a.mp4", "https://x.test/a.mp4"] {
            assert_eq!(file_of(url), None, "{url}");
        }
    }

    #[test]
    fn an_older_settings_file_leaves_clips_off() {
        let prefs: ClipPrefs = serde_json::from_str("{}").unwrap();
        assert!(!prefs.enabled && prefs.reminders && prefs.length() == Duration::from_secs(30));
        assert_eq!(ClipPrefs { seconds: 9999, ..prefs }.length(), Duration::from_secs(120));
    }
}
