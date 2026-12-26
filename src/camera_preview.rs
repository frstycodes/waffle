//! Your camera's picture before it goes out: Discord's "Ready to video chat?" dialog, and the Camera section's
//! Test video tile in Settings (design/settings.html, .set-cam), which stays dark in both themes like the call stage.

use std::sync::{Arc, Mutex};

use futures::{StreamExt, channel::oneshot};
use gpui_kit::{Context, RenderImage, SharedString, Task, WeakEntity, Window, div, prelude::*};

use crate::ui::Icon;
use crate::{
    Waffle,
    icons::Glyph,
    palette::{self, stage},
    render_image,
    ui::{self, RADIUS_MD, Squircle},
    voice,
};

// The Camera select's trigger, which its list opens under.
const SELECT_HEIGHT: f32 = 40.;

// Its own view, so each frame redraws only the preview. Dropping it closes the camera, one still opening too.
pub(crate) struct CameraPreview {
    waffle: WeakEntity<Waffle>,
    place: Place,
    shown: Shown,
    camera: Option<voice::PreviewCamera>,
    // The dialog's Camera select: what there is to pick, and whether its list is down.
    cameras: Vec<voice::Device>,
    choosing: bool,
    _open: Arc<()>,
    _frames: Task<()>,
}

enum Shown {
    Opening,
    Picture(Arc<RenderImage>),
    // Why there's no picture, as a sentence.
    Failed(SharedString),
}

// What a camera that is opening is given: where its frames go, whom to tell if it stops, and whether anyone still
// wants it.
struct Source {
    frames: Box<dyn Fn(voice::VideoFrame) + Send + Sync>,
    ended: Box<dyn Fn(String) + Send + Sync>,
    wanted: Box<dyn Fn() -> bool + Send>,
}

impl CameraPreview {
    // `camera` is the picked one; the first there is stands in for one that's gone.
    fn new(camera: Option<String>, waffle: WeakEntity<Waffle>, place: Place, cx: &mut Context<Self>) -> Self {
        let lists = matches!(place, Place::Dialog);
        let preview = Self::opening(waffle, place, cx, open_camera(camera));
        if lists {
            let listed = cx.background_spawn(async { voice::cameras() });
            cx.spawn(async move |this, cx| {
                let cameras = listed.await;
                _ = this.update(cx, |preview, cx| {
                    preview.cameras = cameras;
                    cx.notify(); // lint-allow(waffle-notify): notifies the preview's own view
                });
            })
            .detach(); // lint-allow(detached-task): one listing of the cameras, holding a weak handle
        }
        preview
    }

    // Another camera picked in the dialog: kept as the one to use, and shown from now on.
    fn choose(&mut self, id: String, cx: &mut Context<Self>) {
        self.choosing = false;
        _ = self.waffle.update(cx, |this, cx| this.choose_device(crate::call::DeviceKind::Camera, Some(id.clone()), cx));
        // The old one closes before the new one opens.
        self.camera = None;
        self.show(Shown::Opening, cx);
        (self._open, self._frames) = Self::start(cx, open_camera(Some(id)));
    }

    fn camera_select(&self, cx: &mut Context<Self>) -> Option<gpui_kit::Div> {
        let picked = self.waffle.upgrade().and_then(|w| w.read(cx).prefs.camera.clone());
        let chosen = self.cameras.iter().find(|c| Some(&c.id) == picked.as_ref()).or(self.cameras.first())?;
        let trigger = ui::Select::new("preview-camera", None, chosen.name.clone(), self.choosing, cx).on_click(cx.listener(|this, _, _, cx| {
            this.choosing = !this.choosing;
            cx.notify();
        }));
        let list = self.choosing.then(|| {
            let options: Vec<(String, String)> = self.cameras.iter().map(|c| (c.id.clone(), c.name.clone())).collect();
            let (choose, close) = (cx.weak_entity(), cx.weak_entity());
            let on_choose = move |id: String, _: &mut Window, cx: &mut gpui_kit::App| _ = choose.update(cx, |this, cx| this.choose(id, cx));
            let on_dismiss = move |_: &mut Window, cx: &mut gpui_kit::App| {
                _ = close.update(cx, |this, cx| {
                    this.choosing = false;
                    cx.notify();
                })
            };
            ui::Select::options("preview-camera-list", &options, &chosen.id, SELECT_HEIGHT, on_choose, on_dismiss, cx)
        });
        Some(ui::Field::new("Camera", cx).child(div().relative().w_full().child(trigger).children(list)))
    }

    // `open` blocks for as long as macOS asks for permission, so it runs off the UI thread.
    fn opening(waffle: WeakEntity<Waffle>, place: Place, cx: &mut Context<Self>, open: impl FnOnce(Source) -> Result<voice::PreviewCamera, String> + Send + 'static) -> Self {
        let (alive, frames) = Self::start(cx, open);
        // Each picture is a GPU texture, the last one too.
        cx.on_release(|preview, cx| {
            if let Shown::Picture(last) = std::mem::replace(&mut preview.shown, Shown::Opening) {
                cx.drop_image(last, None);
            }
        })
        .detach(); // lint-allow(detached-task): a subscription that runs once, as this view is released
        Self { waffle, place, shown: Shown::Opening, camera: None, cameras: Vec::new(), choosing: false, _open: alive, _frames: frames }
    }

    // Opens a camera and shows what it sends; dropping what this returns calls it off.
    fn start(cx: &mut Context<Self>, open: impl FnOnce(Source) -> Result<voice::PreviewCamera, String> + Send + 'static) -> (Arc<()>, Task<()>) {
        let (tx, mut rx) = futures::channel::mpsc::channel::<voice::VideoFrame>(1);
        let (end, ended) = oneshot::channel::<String>();
        let (tx, end) = (Mutex::new(tx), Mutex::new(Some(end)));
        let alive = Arc::new(());
        let view = Arc::downgrade(&alive);
        let source = Source {
            frames: Box::new(move |frame| {
                // One sender throughout: each clone of it has room for one more, and frames would pile up.
                if let Ok(mut tx) = tx.lock() {
                    let _ = tx.try_send(frame);
                }
            }),
            ended: Box::new(move |why| {
                if let Some(end) = end.lock().ok().and_then(|mut end| end.take()) {
                    let _ = end.send(why);
                }
            }),
            wanted: Box::new(move || view.strong_count() > 0),
        };
        let opened = cx.background_spawn(async move { open(source) });
        let frames = cx.spawn(async move |this, cx| {
            let started = match opened.await {
                Ok(camera) => this.update(cx, |preview, _| preview.camera = Some(camera)),
                Err(why) => return drop(this.update(cx, |preview, cx| preview.show(Shown::Failed(why.into()), cx))),
            };
            if started.is_err() {
                return;
            }
            while let Some(frame) = rx.next().await {
                let shown = this.update(cx, |preview, cx| {
                    if let Some(image) = render_image(Arc::new(frame)) {
                        preview.show(Shown::Picture(image), cx);
                    }
                });
                if shown.is_err() {
                    return;
                }
            }
            // The camera is gone, and its reason is on the way.
            if let Ok(why) = ended.await {
                let _ = this.update(cx, |preview, cx| {
                    preview.camera = None;
                    preview.show(Shown::Failed(why.into()), cx);
                });
            }
        });
        (alive, frames)
    }

    fn show(&mut self, shown: Shown, cx: &mut Context<Self>) {
        if let Shown::Picture(old) = std::mem::replace(&mut self.shown, shown) {
            cx.drop_image(old, None);
        }
        cx.notify();
    }

    // The Settings tile's preview of the picked camera, with your name. With no camera it says so.
    pub(crate) fn settings(waffle: &Waffle, cx: &mut Context<Waffle>) -> Option<gpui_kit::Entity<Self>> {
        let camera = waffle.prefs.camera.clone();
        let name = waffle.me.as_ref().map_or_else(|| "You".into(), |me| me.name.clone());
        let weak = cx.weak_entity();
        Some(cx.new(|cx| Self::new(camera, weak, Place::Settings { name: format!("{name} \u{b7} Preview").into() }, cx)))
    }
}

// Where the preview shows: the dialog holds the Always preview video switch, the Settings tile its labels and Stop video.
enum Place {
    Dialog,
    Settings { name: SharedString },
}

impl Render for CameraPreview {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("CameraPreview");
        // A mirror, as our own camera shows everywhere.
        let picture = match &self.shown {
            Shown::Picture(image) => ui::media(gpui_kit::ImageSource::Render(image.clone()), ui::all(RADIUS_MD)).size_full().object_fit(gpui_kit::ObjectFit::Cover).map(crate::call::mirrored).into_any_element(),
            Shown::Failed(why) => failed(why.clone()).into_any_element(),
            Shown::Opening => ui::row().size_full().justify_center().child(ui::Spinner::new("camera-preview-loading", gpui_kit::white().opacity(0.7), 16.)).into_any_element(),
        };
        let frame = div().relative().w_full().aspect_ratio(16. / 9.).squircle(RADIUS_MD).overflow_hidden().bg(gpui_kit::black()).child(picture);
        let waffle = self.waffle.clone();
        if let Place::Settings { name } = &self.place {
            let stop = ui::Button::new("camera-test-stop")
                .scope(ui::ButtonScope::Media)
                .icon(Glyph::VideoOff)
                .child("Stop video")
                .on_click(move |_, _, cx| _ = waffle.update(cx, |this, cx| this.stop_camera_test(cx)));
            let foot = ui::row().absolute().bottom_2().left_2().right_2().gap_2().justify_between().child(ui::media_label().min_w_0().child(ui::line(name.clone()))).child(stop);
            return frame.child(ui::media_label().absolute().top_2().left_2().child("Mirrored for you")).child(foot).into_any_element();
        }
        let always = self.waffle.upgrade().is_some_and(|w| w.read(cx).prefs.always_preview_video);
        let toggle = ui::row()
            .id("always-preview-video")
            .gap_2()
            .cursor_pointer()
            .child(ui::Checkbox::new("always-preview-video-box").checked(if always { ui::Check::On } else { ui::Check::Off }))
            .child(div().text_size(ui::TEXT_SM).text_color(palette::muted(cx)).child("Always preview video"))
            .on_click(move |_, _, cx| {
                waffle.update(cx, |this, cx| this.update_prefs(cx, |p| p.always_preview_video = !p.always_preview_video)).ok();
            });
        ui::col().gap_3().child(frame).children(self.camera_select(cx)).child(toggle).into_any_element()
    }
}

fn open_camera(id: Option<String>) -> impl FnOnce(Source) -> Result<voice::PreviewCamera, String> + Send + 'static {
    move |to| voice::preview_camera(id.as_deref(), &*to.wanted, to.frames, to.ended)
}

// In place of the picture: what's wrong with the camera.
fn failed(why: SharedString) -> impl IntoElement {
    ui::col()
        .size_full()
        .justify_center()
        .items_center()
        .gap_2()
        .px_4()
        .child(Icon::new(Glyph::VideoOff).size_7().text_color(stage::muted()))
        .child(div().max_w_full().text_center().text_size(ui::TEXT_SM).font_weight(gpui_kit::FontWeight::MEDIUM).text_color(stage::strong()).child(why))
}

// The Settings tile with the camera off: what it is, and Test video to start the preview.
// Keywords: camera off, test video, camera preview, webcam test, video settings
pub(crate) fn camera_off(on_test: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut gpui_kit::App) + 'static) -> impl IntoElement {
    let test = ui::Button::new("camera-test").scope(ui::ButtonScope::Stage).icon(Glyph::Video).child("Test video").on_click(on_test);
    ui::col()
        .w_full()
        .aspect_ratio(16. / 9.)
        .squircle(RADIUS_MD)
        .bg(stage::bg())
        .justify_center()
        .items_center()
        .gap_1()
        .px_4()
        .child(Icon::new(Glyph::VideoOff).size_7().text_color(stage::muted()))
        .child(div().pt_1().text_size(ui::TEXT_SM).font_weight(gpui_kit::FontWeight::SEMIBOLD).text_color(stage::strong()).child("Camera is off"))
        .child(div().text_size(ui::TEXT_XS).text_color(stage::muted()).child("Only you see this preview"))
        .child(div().pt_2().child(test))
}

impl Waffle {
    // Discord's preview before the camera turns on: Turn On Camera sends it, closing the dialog keeps it off.
    // The dialog with made-up cameras; no real one is listed or opened.
    #[cfg(debug_assertions)]
    pub(crate) fn demo_preview_camera(&mut self, cx: &mut Context<Self>) {
        let waffle = cx.weak_entity();
        let camera = |name: &str| voice::Device { id: name.into(), name: name.into(), default: false };
        let preview = cx.new(|cx| {
            let mut preview = CameraPreview::opening(waffle, Place::Dialog, cx, |_| Err("Waffle doesn't have permission to use your camera".into()));
            preview.cameras = vec![camera("FaceTime HD Camera"), camera("Elgato HD60 X")];
            preview
        });
        self.ask_for_camera(preview, cx);
    }

    pub(crate) fn preview_camera(&mut self, cx: &mut Context<Self>) {
        let (camera, waffle) = (self.prefs.camera.clone(), cx.weak_entity());
        let preview = cx.new(|cx| CameraPreview::new(camera, waffle, Place::Dialog, cx));
        self.ask_for_camera(preview, cx);
    }

    fn ask_for_camera(&mut self, preview: gpui_kit::Entity<CameraPreview>, cx: &mut Context<Self>) {
        self.confirm("Ready to video chat?", "", "Turn On Camera", |this, _, cx| this.set_camera_on(true, cx), cx);
        self.set_dialog_view(preview.into());
        if let Some(dialog) = &mut self.dialog {
            dialog.danger = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use gpui_kit::TestAppContext;

    use super::*;

    fn preview(cx: &mut TestAppContext, open: impl FnOnce(Source) -> Result<voice::PreviewCamera, String> + Send + 'static) -> gpui_kit::Entity<CameraPreview> {
        cx.new(|cx| CameraPreview::opening(WeakEntity::new_invalid(), Place::Dialog, cx, open))
    }

    #[gpui_kit::test]
    fn a_camera_that_does_not_open_says_why(cx: &mut TestAppContext) {
        let view = preview(cx, |_| Err("No camera found".into()));
        view.read_with(cx, |view, _| assert!(matches!(view.shown, Shown::Opening), "made without waiting for the camera"));
        cx.run_until_parked();
        view.read_with(cx, |view, _| assert!(matches!(&view.shown, Shown::Failed(why) if why == "No camera found")));
    }

    #[gpui_kit::test]
    fn closing_the_preview_calls_off_a_camera_still_opening(cx: &mut TestAppContext) {
        let (sources, opening) = std::sync::mpsc::channel();
        let view = preview(cx, move |source| {
            sources.send(source).unwrap();
            Err("The prompt was closed".into())
        });
        cx.run_until_parked();
        let source = opening.recv_timeout(Duration::from_secs(1)).unwrap();
        assert!((source.wanted)());
        cx.update(|_| drop(view));
        cx.run_until_parked();
        assert!(!(source.wanted)());
    }
}
