// Files over the upload limit wait in the composer as "Compressing…" while a background task makes them fit,
// then take the smaller copy's place. A video no compression can fit waits as "Too long" until it's clipped;
// one that can't be read leaves with the reason.
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
    },
};

use crate::{
    attachments::{FileKind, Fit, Look},
    *,
};

// How often a compressing card's percentage is read back.
const PROGRESS_TICK: Duration = Duration::from_millis(150);

enum Outcome {
    // `from` is the original's size.
    Fitted { path: PathBuf, size: u64, from: u64, look: Option<Look> },
    TooLong,
}

impl Waffle {
    /// Starts compressing the pending files from `from` on that `admit` let in as compressing.
    pub(crate) fn fit_pending(&mut self, from: usize, limit: u64, cx: &mut Context<Self>) {
        let sources: Vec<PathBuf> = self.pending_files.iter().skip(from).filter(|f| f.fit.compressing()).map(|f| f.source.clone()).collect();
        for source in sources {
            self.start_fit(&source, None, limit, cx);
        }
    }

    /// Re-encodes the waiting video made from `source` to just `range` (seconds), from the original.
    pub(crate) fn clip_pending(&mut self, source: &Path, range: (f64, f64), cx: &mut Context<Self>) {
        let limit = self.upload_limit();
        self.start_fit(source, Some(range), limit, cx);
        self.redraw_main(cx);
    }

    #[cfg(feature = "p2p")]
    /// Sends the waiting video `i` as it is, with Waffle P2P, instead of a compressed copy.
    pub(crate) fn send_with_p2p(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(file) = self.pending_files.get_mut(i) else { return };
        // ponytail: a compression still running finishes in the background and is thrown away; cancel it if the
        // wasted encode shows up on battery.
        file.size = match file.fit {
            Fit::Compressed { from, .. } => from,
            _ => file.size,
        };
        file.fit = Fit::P2p;
        file.name = renamed(&file.name, &file.source);
        if file.path != file.source {
            attachments::discard(&file.path);
            file.path = file.source.clone();
        }
        self.redraw_main(cx);
    }

    #[cfg(feature = "p2p")]
    /// Compresses the waiting video `i` to fit the upload limit, instead of sending it with Waffle P2P.
    pub(crate) fn compress_instead(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(source) = self.pending_files.get(i).map(|f| f.source.clone()) else { return };
        let limit = self.upload_limit();
        self.start_fit(&source, None, limit, cx);
        self.redraw_main(cx);
    }

    // The tray offers Clip only once a file has settled, so one job runs per file at a time.
    fn start_fit(&mut self, source: &Path, range: Option<(f64, f64)>, limit: u64, cx: &mut Context<Self>) {
        let Some(channel_id) = self.compose_channel().map(|c| c.id.clone()) else { return };
        let Some(file) = self.pending_files.iter_mut().find(|f| f.source == source) else {
            return;
        };
        if file.path != file.source {
            attachments::discard(&file.path);
            file.path = file.source.clone();
        }
        file.fit = Fit::Compressing { done: 0 };
        let (kind, name) = (file.kind(), file.name.clone());
        let done = Arc::new(AtomicU8::new(0));
        let work = cx.background_spawn({
            let (source, done) = (source.to_owned(), done.clone());
            async move { fit(&source, &name, kind, limit, range, &done) }
        });
        let (ticking, tray) = (source.to_owned(), channel_id.clone());
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(PROGRESS_TICK).await;
                let now = done.load(Ordering::Relaxed);
                let going = this.update(cx, |this, cx| {
                    let Some(file) = this.tray_mut(&tray).and_then(|files| files.iter_mut().find(|f| f.source == ticking && f.fit.compressing())) else {
                        return false;
                    };
                    if file.fit != (Fit::Compressing { done: now }) {
                        file.fit = Fit::Compressing { done: now };
                        this.redraw_main(cx);
                    }
                    true
                });
                if !going.unwrap_or(false) {
                    break;
                }
            }
        })
        // lint-allow(detached-task): the progress loop stops once its file is no longer compressing
        .detach();
        let source = source.to_owned();
        cx.spawn(async move |this, cx| {
            let result = work.await;
            this.update(cx, |this, cx| this.fitted(&channel_id, &source, result, limit, cx)).ok();
        })
        // lint-allow(detached-task): one compression, then it ends; a file removed meanwhile is just not found
        .detach();
    }

    // Into the tray of the channel it was attached in, which may not be the one open any more.
    fn fitted(&mut self, channel_id: &str, source: &Path, result: Result<Outcome, String>, limit: u64, cx: &mut Context<Self>) {
        let index = self.tray_mut(channel_id).and_then(|files| files.iter().position(|f| f.source == source && f.fit.compressing()));
        let Some((index, files)) = index.and_then(|index| Some((index, self.tray_mut(channel_id)?))) else {
            if let Ok(Outcome::Fitted { path, .. }) = &result {
                attachments::discard(path);
            }
            return;
        };
        let file = &mut files[index];
        match result {
            Ok(Outcome::Fitted { path, size, from, look }) => {
                file.fit = Fit::Compressed { from, look };
                file.name = renamed(&file.name, &path);
                file.size = size;
                let was = std::mem::replace(&mut file.path, path.clone());
                if let Some(preview) = self.file_previews.get(&was).cloned() {
                    self.file_previews.insert(path, preview);
                }
            }
            Ok(Outcome::TooLong) => file.fit = Fit::TooLong,
            Err(reason) => {
                let file = files.remove(index);
                attachments::discard(&file.source);
                let note = match file.kind() {
                    FileKind::Video => format!("{} couldn't be compressed: {reason}.", file.name),
                    _ => format!("{} is over your {} upload limit.", file.name, chat::format_size(limit)),
                };
                if self.compose_channel().is_some_and(|c| c.id == channel_id) {
                    self.has_draft = !self.pending_files.is_empty() || !self.composer.read(cx).value().trim().is_empty();
                    self.send_error = Some(note.into());
                } else {
                    self.show_toast(note, cx);
                }
            }
        }
        self.redraw_main(cx);
    }
}

// Blocking: runs on the background executor.
fn fit(source: &Path, name: &str, kind: FileKind, limit: u64, range: Option<(f64, f64)>, done: &AtomicU8) -> Result<Outcome, String> {
    let from = std::fs::metadata(source).map_err(|e| e.to_string())?.len();
    match kind {
        FileKind::Video => fit_video(source, name, limit, range, from, done),
        _ => attachments::fit::fit_image(source, name, limit).map(|f| Outcome::Fitted { path: f.path, size: f.size, from, look: None }),
    }
}

#[cfg(target_os = "macos")]
fn fit_video(source: &Path, name: &str, limit: u64, range: Option<(f64, f64)>, from: u64, done: &AtomicU8) -> Result<Outcome, String> {
    use attachments::{transcode, watch};
    let probe = transcode::probe(source)?;
    let secs = range.map_or(probe.secs, |(a, b)| b - a);
    let Some(plan) = watch::plan(probe.width, probe.height, secs, limit) else {
        return Ok(Outcome::TooLong);
    };
    let stem = Path::new(name).file_stem().and_then(|s| s.to_str()).unwrap_or("video");
    let dir = std::env::temp_dir().join(format!("waffle-fit-{}", crate::nonce()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let out = dir.join(format!("{stem}.mp4"));
    let made = transcode::transcode(source, &out, &plan, range, |f| done.store((f * 100.) as u8, Ordering::Relaxed)).and_then(|_| {
        let size = std::fs::metadata(&out).map_err(|e| e.to_string())?.len();
        if size > limit {
            return Err("it still came out over the limit".into());
        }
        Ok(size)
    });
    let size = match made {
        Ok(size) => size,
        Err(why) => {
            attachments::discard(&out);
            return Err(why);
        }
    };
    Ok(Outcome::Fitted { path: out, size, from, look: Some(Look { tier: plan.tier, short_side: plan.width.min(plan.height) }) })
}

#[cfg(not(target_os = "macos"))]
fn fit_video(_: &Path, _: &str, _: u64, _: Option<(f64, f64)>, _: u64, _: &AtomicU8) -> Result<Outcome, String> {
    Err("videos can't be compressed on this system yet".into())
}

/// A video's first frame for its tray card, where the system's thumbnailer draws only a file icon.
pub(crate) fn video_preview(path: &Path, side: u32) -> Option<Arc<gpui_kit::RenderImage>> {
    if !attachments::clippable(path) {
        return None;
    }
    #[cfg(target_os = "macos")]
    {
        let frame = attachments::transcode::frames(path, 1, side * 2).into_iter().next()?;
        Some(Arc::new(gpui_kit::RenderImage::new([image::Frame::new(frame)])))
    }
    #[cfg(not(target_os = "macos"))]
    None
}

// The name as it stands now (Modify Attachment may have changed it meanwhile), with the copy's extension.
fn renamed(name: &str, copy: &Path) -> String {
    let stem = Path::new(name).file_stem().and_then(|s| s.to_str()).unwrap_or(name);
    match copy.extension().and_then(|e| e.to_str()) {
        Some(ext) => format!("{stem}.{ext}"),
        None => name.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_compressed_copy_keeps_the_name_with_its_new_extension() {
        assert_eq!(renamed("IMG_4821.png", Path::new("/tmp/x/IMG_4821.jpg")), "IMG_4821.jpg");
        assert_eq!(renamed("holiday", Path::new("/tmp/x/a.jpg")), "holiday.jpg");
        assert_eq!(renamed("map.v2.png", Path::new("/tmp/x/map.png")), "map.v2.png");
        assert_eq!(renamed("trip.mov", Path::new("/tmp/x/trip.mp4")), "trip.mp4");
    }
}
