// Clip Video: pick the part of a waiting video to send, with a strip of its frames under a two-handled window,
// and see before sending how watchable that length comes out under the upload limit. Clipping re-encodes from the
// original, so the card goes back to compressing.
use std::{path::PathBuf, sync::Arc};

use gpui_kit::{AnyElement, App, Context, FontWeight, KeyDownEvent, MouseButton, RenderImage, Task, Window, div, prelude::*, px};

use crate::{
    Waffle,
    attachments::watch::{self, Plan, Tier},
    ui::prelude::*,
};

const DIALOG_WIDTH: f32 = 520.;
const STRIP_HEIGHT: f32 = 64.;
const STRIP_FRAMES: usize = 8;
// The preview over the strip: the frame at the handle last moved.
const PREVIEW_HEIGHT: f32 = 240.;
// The shortest clip the handles allow, in seconds.
const MIN_CLIP_SECS: f64 = 1.;

pub(crate) struct ClipDialog {
    source: PathBuf,
    name: String,
    // None while the video is being read.
    video: Option<Video>,
    range: (f32, f32),
    // Where the preview is (seconds), and that exact frame once it's read; until then the nearest strip frame
    // stands in, so dragging shows something at once.
    at: f64,
    still: Option<(f64, Arc<RenderImage>)>,
    // The read under way; a newer one replaces it.
    reading: Option<Task<()>>,
}

struct Video {
    width: u32,
    height: u32,
    secs: f64,
    frames: Vec<Arc<RenderImage>>,
}

impl ClipDialog {
    fn span(&self) -> Option<(f64, f64)> {
        let secs = self.video.as_ref()?.secs;
        Some((self.range.0 as f64 * secs, self.range.1 as f64 * secs))
    }

    fn plan(&self, limit: u64) -> Option<Plan> {
        let video = self.video.as_ref()?;
        let (start, end) = self.span()?;
        watch::plan(video.width, video.height, end - start, limit)
    }
}

impl Waffle {
    pub(crate) fn open_clip(&mut self, index: usize, _: &mut Window, cx: &mut Context<Self>) {
        let Some(file) = self.pending_files.get(index) else {
            return;
        };
        let source = file.source.clone();
        self.clip_dialog = Some(ClipDialog { source: source.clone(), name: file.name.clone(), video: None, range: (0., 1.), at: 0., still: None, reading: None });
        let asked = source.clone();
        let read = cx.background_spawn(async move { read_video(&source) });
        cx.spawn(async move |this, cx| {
            let video = read.await;
            this.update(cx, |this, cx| {
                let limit = this.upload_limit();
                let Some(dialog) = this.clip_dialog.as_mut().filter(|dialog| dialog.source == asked) else {
                    return;
                };
                match video {
                    Ok(video) => {
                        // Open on the longest stretch from the start that still looks clean, when there is one.
                        let end = longest_clean(&video, limit).map_or(1., |secs| (secs / video.secs) as f32);
                        dialog.range = (0., end.clamp(0.05, 1.));
                        dialog.video = Some(video);
                        this.read_still(0., cx);
                    }
                    Err(reason) => {
                        this.clip_dialog = None;
                        this.send_error = Some(format!("This video can't be clipped: {reason}.").into());
                        this.redraw_main(cx);
                    }
                }
                this.redraw_overlays(cx);
            })
            .ok();
        })
        // lint-allow(detached-task): one read of the video, then it ends; a closed dialog drops the result
        .detach();
        cx.notify(); // lint-allow(global-notify): the dialog is drawn by the dialogs view, which opening one swaps in
    }

    // Reads the frame at `at` for the preview, dropping any read still going.
    fn read_still(&mut self, at: f64, cx: &mut Context<Self>) {
        let Some(dialog) = self.clip_dialog.as_mut() else { return };
        dialog.at = at;
        let source = dialog.source.clone();
        let read = cx.background_spawn(async move { still(&source, at) });
        dialog.reading = Some(cx.spawn(async move |this, cx| {
            let Some(frame) = read.await else { return };
            this.update(cx, |this, cx| {
                let Some(dialog) = this.clip_dialog.as_mut() else { return };
                dialog.still = Some((at, Arc::new(RenderImage::new([image::Frame::new(frame)]))));
                this.redraw_overlays(cx);
            })
            .ok();
        }));
    }

    fn close_clip(&mut self, cx: &mut Context<Self>) {
        self.clip_dialog = None;
        cx.notify(); // lint-allow(global-notify): the dialog is drawn by the dialogs view, which closing one swaps out
    }

    fn save_clip(&mut self, cx: &mut Context<Self>) {
        let Some(dialog) = self.clip_dialog.take() else {
            return;
        };
        if let Some(span) = dialog.span() {
            self.clip_pending(&dialog.source, span, cx);
        }
        cx.notify(); // lint-allow(global-notify): the dialog is drawn by the dialogs view, which closing one swaps out
    }

    pub(crate) fn render_clip_dialog(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let dialog = self.clip_dialog.as_ref()?;
        let limit = self.upload_limit();
        let plan = dialog.plan(limit);
        let head = ui::row()
            .child(div().flex_1().text_size(ui::TEXT_LG).line_height(ui::LINE_LG).font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)).child("Clip Video"))
            .child(
                ui::Button::new("clip-close")
                    .variant(ui::ButtonVariant::Secondary)
                    .size(ui::ButtonSize::IconSm)
                    .icon(Glyph::X)
                    .tooltip_text("Close")
                    .on_click(cx.listener(|this, _, _, cx| this.close_clip(cx))),
            );
        let name = ui::line(dialog.name.clone()).text_size(ui::TEXT_SM).text_color(palette::muted(cx));
        let preview = dialog.video.as_ref().map(|video| preview(dialog, video, cx));
        let strip = match &dialog.video {
            Some(video) => self.clip_strip(dialog.range, video, cx),
            None => ui::row().h(px(STRIP_HEIGHT)).justify_center().child(ui::Spinner::new("clip-reading", palette::faint(cx), 14.)).into_any_element(),
        };
        let readout = dialog.span().map(|(start, end)| {
            ui::row()
                .justify_between()
                .text_size(ui::TEXT_SM)
                .child(div().text_color(palette::strong(cx)).child(format!("{} – {}  ·  {}", clock(start), clock(end), clock(end - start))))
                .child(look_label(plan, cx))
        });
        let note = plan.map_or(Some("Too long to fit, even at the lowest quality. Make the clip shorter."), |p| match p.tier {
            Tier::VeryBlurry => Some("This will be very blurry. A shorter clip keeps it sharp."),
            Tier::Blurry => Some("This will be blurry. A shorter clip keeps it sharp."),
            _ => None,
        });
        let note = dialog.video.is_some().then_some(note).flatten().map(|n| div().text_size(ui::TEXT_SM).text_color(palette::muted(cx)).child(n));
        let actions = ui::row()
            .justify_end()
            .gap_2()
            .child(ui::Button::new("clip-cancel").variant(ui::ButtonVariant::Secondary).child("Cancel").on_click(cx.listener(|this, _, _, cx| this.close_clip(cx))))
            .child(ui::Button::new("clip-save").disabled(plan.is_none()).child("Clip").on_click(cx.listener(|this, _, _, cx| this.save_clip(cx))));
        let body = ui::DialogContent::new()
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
                if e.keystroke.key == "escape" {
                    this.close_clip(cx);
                }
            }))
            .child(ui::col().gap_1().child(head).child(name))
            .children(preview)
            .child(strip)
            .children(readout)
            .children(note)
            .child(actions);
        let backdrop = div().id("clip-backdrop").absolute().inset_0().occlude().on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.close_clip(cx)));
        Some(ui::Dialog::modal(backdrop, ui::Dialog::new("clip-video", DIALOG_WIDTH, body, window, cx), cx))
    }

    fn clip_strip(&self, range: (f32, f32), video: &Video, cx: &mut Context<Self>) -> AnyElement {
        let frames = ui::row().size_full().children(video.frames.iter().map(|f| {
            div()
                .flex_1()
                .h_full()
                .min_w_0()
                .overflow_hidden()
                .child(ui::media(gpui_kit::ImageSource::Render(f.clone()), ui::all(0.)).size_full().object_fit(gpui_kit::ObjectFit::Cover))
        }));
        let min_gap = (MIN_CLIP_SECS / video.secs).min(1.) as f32;
        div()
            .h(px(STRIP_HEIGHT))
            .w_full()
            .child(ui::SliderRange::new("clip-range").value(range).min_gap(min_gap).content(frames).on_value_change({
                let this = cx.weak_entity();
                move |value, _, cx| {
                    this.update(cx, |this, cx| {
                        let Some(dialog) = this.clip_dialog.as_mut().filter(|d| d.range != value) else {
                            return;
                        };
                        // The handle that moved; dragging the whole window shows its start.
                        let edge = if dialog.range.1 != value.1 && dialog.range.0 == value.0 { value.1 } else { value.0 };
                        dialog.range = value;
                        let at = dialog.video.as_ref().map_or(0., |v| edge as f64 * v.secs);
                        this.read_still(at, cx);
                        this.redraw_overlays(cx);
                    })
                    .ok();
                }
            }))
            .into_any_element()
    }
}

// The frame at the handle last moved, with its time: exact once read, the nearest strip frame until then.
fn preview(dialog: &ClipDialog, video: &Video, cx: &App) -> AnyElement {
    let exact = dialog.still.as_ref().filter(|(at, _)| *at == dialog.at).map(|(_, f)| f.clone());
    let nearest = || {
        let i = (dialog.at / video.secs.max(f64::EPSILON) * video.frames.len() as f64) as usize;
        video.frames.get(i.min(video.frames.len().saturating_sub(1))).cloned()
    };
    let time = div().absolute().bottom_2().left_2().child(ui::media_label().child(clock(dialog.at)));
    ui::row()
        .relative()
        .h(px(PREVIEW_HEIGHT))
        .w_full()
        .justify_center()
        .overflow_hidden()
        .squircle(ui::RADIUS_MD)
        .bg(palette::surface(palette::Level::Page, cx))
        .children(exact.or_else(nearest).map(|f| ui::media(gpui_kit::ImageSource::Render(f), ui::all(0.)).size_full().object_fit(gpui_kit::ObjectFit::Contain)))
        .child(time)
        .into_any_element()
}

// "Sharp · 720p", or why it can't go.
fn look_label(plan: Option<Plan>, cx: &App) -> AnyElement {
    match plan {
        Some(p) => {
            let ink = if p.tier <= Tier::Blurry { palette::warning_ink(cx) } else { palette::muted(cx) };
            div().text_color(ink).child(format!("{} · {}p", p.tier.label(), p.width.min(p.height))).into_any_element()
        }
        None => div().text_color(palette::danger_ink(cx)).child("Too long to fit").into_any_element(),
    }
}

// The longest clip from the start that still looks at least Soft, in seconds; None when the whole video does.
fn longest_clean(video: &Video, limit: u64) -> Option<f64> {
    let clean = |secs: f64| watch::plan(video.width, video.height, secs, limit).is_some_and(|p| p.tier >= Tier::Soft);
    if clean(video.secs) {
        return None;
    }
    let (mut lo, mut hi) = (0., video.secs);
    for _ in 0..30 {
        let mid = (lo + hi) / 2.;
        if clean(mid) { lo = mid } else { hi = mid }
    }
    (lo >= MIN_CLIP_SECS).then_some(lo)
}

fn clock(secs: f64) -> String {
    let s = secs.max(0.).round() as u64;
    match s / 3600 {
        0 => format!("{}:{:02}", s / 60, s % 60),
        h => format!("{h}:{:02}:{:02}", s / 60 % 60, s % 60),
    }
}

#[cfg(target_os = "macos")]
fn read_video(path: &std::path::Path) -> Result<Video, String> {
    use crate::attachments::transcode;
    let probe = transcode::probe(path)?;
    let frames = transcode::frames(path, STRIP_FRAMES, STRIP_HEIGHT as u32 * 2).into_iter().map(|f| Arc::new(RenderImage::new([image::Frame::new(f)]))).collect();
    Ok(Video { width: probe.width, height: probe.height, secs: probe.secs, frames })
}

#[cfg(target_os = "macos")]
fn still(path: &std::path::Path, at: f64) -> Option<image::RgbaImage> {
    crate::attachments::transcode::still(path, at, PREVIEW_HEIGHT as u32 * 2)
}

#[cfg(not(target_os = "macos"))]
fn still(_: &std::path::Path, _: f64) -> Option<image::RgbaImage> {
    None
}

#[cfg(not(target_os = "macos"))]
fn read_video(_: &std::path::Path) -> Result<Video, String> {
    Err("videos can't be clipped on this system yet".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_reads_like_a_player() {
        assert_eq!(clock(7.4), "0:07");
        assert_eq!(clock(372.), "6:12");
        assert_eq!(clock(3725.), "1:02:05");
    }

    #[test]
    fn opens_on_the_longest_clean_stretch() {
        let video = Video { width: 1920, height: 1080, secs: 372., frames: Vec::new() };
        let secs = longest_clean(&video, 10 << 20).unwrap();
        assert!((140. ..150.).contains(&secs), "{secs}");
        let short = Video { secs: 20., ..video };
        assert_eq!(longest_clean(&short, 10 << 20), None);
    }
}
