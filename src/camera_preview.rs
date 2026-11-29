//! Your camera's picture before it goes out: Discord's "Ready to video chat?" dialog, and the Camera section's
//! Test video tile in Settings (design/settings.html, .set-cam), which stays dark in both themes like the call stage.

use std::sync::Arc;

use futures::StreamExt;
use gpui_kit::{Context, RenderImage, Task, WeakEntity, Window, div, prelude::*};

use gpui_kit::component::Icon;

use crate::{
    Waffle,
    icons::Glyph,
    palette::{self, stage},
    part::Column,
    render_image,
    ui::{self, RADIUS_MD, Squircle},
    voice,
};

// Its own view, so each frame redraws only the preview. Dropping it closes the camera.
pub(crate) struct CameraPreview {
    waffle: WeakEntity<Waffle>,
    place: Place,
    picture: Option<Arc<RenderImage>>,
    _camera: Option<voice::PreviewCamera>,
    _frames: Task<()>,
}

impl CameraPreview {
    // `waffle` is set by the caller: it holds the Always preview video setting.
    fn new(camera: &str, cx: &mut Context<Self>) -> Self {
        let (tx, mut rx) = futures::channel::mpsc::channel::<voice::VideoFrame>(1);
        let opened = voice::preview_camera(camera, move |frame| _ = tx.clone().try_send(frame));
        if let Err(e) = &opened {
            eprintln!("camera preview: {e}");
        }
        let frames = cx.spawn(async move |this, cx| {
            while let Some(frame) = rx.next().await {
                let shown = this.update(cx, |preview, cx| {
                    let Some(image) = render_image(Arc::new(frame)) else { return };
                    if let Some(old) = preview.picture.replace(image) {
                        cx.drop_image(old, None);
                    }
                    cx.notify();
                });
                if shown.is_err() {
                    return;
                }
            }
        });
        Self { waffle: WeakEntity::new_invalid(), place: Place::Dialog, picture: None, _camera: opened.ok(), _frames: frames }
    }

    // The Settings tile's preview of the picked camera, with your name; None when there's no camera.
    pub(crate) fn settings(waffle: &Waffle, cx: &mut Context<Waffle>) -> Option<gpui_kit::Entity<Self>> {
        let camera = waffle.prefs.camera.clone().or_else(|| voice::cameras().into_iter().next().map(|c| c.id))?;
        let name = waffle.me.as_ref().map_or_else(|| "You".into(), |me| me.name.clone());
        let weak = cx.weak_entity();
        Some(cx.new(|cx| Self { waffle: weak, place: Place::Settings { name: format!("{name} \u{b7} Preview").into() }, ..Self::new(&camera, cx) }))
    }
}

// Where the preview shows: the dialog holds the Always preview video switch, the Settings tile its labels and Stop video.
enum Place {
    Dialog,
    Settings { name: gpui_kit::SharedString },
}

impl Render for CameraPreview {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("CameraPreview");
        // A mirror, as our own camera shows everywhere.
        let picture = match self.picture.clone() {
            Some(image) => ui::media(gpui_kit::ImageSource::Render(image), ui::all(RADIUS_MD)).size_full().object_fit(gpui_kit::ObjectFit::Cover).map(crate::call::mirrored).into_any_element(),
            None => ui::row().size_full().justify_center().child(ui::Spinner::new("camera-preview-loading", gpui_kit::white().opacity(0.7), 16.)).into_any_element(),
        };
        let frame = div().relative().w_full().aspect_ratio(16. / 9.).squircle(RADIUS_MD).overflow_hidden().bg(gpui_kit::black()).child(picture);
        let waffle = self.waffle.clone();
        if let Place::Settings { name } = &self.place {
            let stop = ui::Button::new("camera-test-stop")
                .size(ui::ButtonSize::Sm)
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
        ui::col().gap_3().child(frame).child(toggle).into_any_element()
    }
}

// The Settings tile with the camera off: what it is, and Test video to start the preview.
// Keywords: camera off, test video, camera preview, webcam test, video settings
pub(crate) fn camera_off(on_test: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut gpui_kit::App) + 'static) -> impl IntoElement {
    let test = ui::Button::new("camera-test").size(ui::ButtonSize::Sm).scope(ui::ButtonScope::Stage).icon(Glyph::Video).child("Test video").on_click(on_test);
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
    pub(crate) fn preview_camera(&mut self, cx: &mut Context<Self>) {
        let Some(camera) = self.prefs.camera.clone().or_else(|| voice::cameras().into_iter().next().map(|c| c.id)) else {
            self.voice_error = Some("No camera found".into());
            return self.redraw(Column::Nav, cx);
        };
        let waffle = cx.weak_entity();
        let preview = cx.new(|cx| CameraPreview { waffle, ..CameraPreview::new(&camera, cx) });
        self.confirm("Ready to video chat?", "", "Turn On Camera", |this, _, cx| this.set_camera_on(true, cx), cx);
        self.set_dialog_view(preview.into());
        if let Some(dialog) = &mut self.dialog {
            dialog.danger = false;
        }
    }
}
