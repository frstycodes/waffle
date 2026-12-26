// Edit Image: what opens after picking an avatar, banner, icon or cover, to crop it before it's used. A moving
// picture skips it, since a crop would keep one frame.
use std::path::PathBuf;

use gpui_kit::{AnyElement, AppContext as _, Context, Entity, FontWeight, InteractiveElement, IntoElement, MouseButton, ParentElement, StatefulInteractiveElement as _, Styled, Window, div};

use crate::{
    Waffle,
    icons::Glyph,
    palette,
    server_settings::{api::image_data, view::mime_of},
    ui::{self, CropMask, CropperState},
};

// The picture as it's sent, and the file it came from.
pub(crate) struct Cropped {
    pub data: String,
    pub path: PathBuf,
    // The cut itself, for a preview; none when the file goes as picked.
    pub image: Option<std::sync::Arc<gpui_kit::Image>>,
}

// What an editor shows of a picture before it's saved: the file, or the cut made from it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Picked {
    File(PathBuf),
    Cut(std::sync::Arc<gpui_kit::Image>),
}

impl From<Picked> for gpui_kit::ImageSource {
    fn from(picked: Picked) -> Self {
        match picked {
            Picked::File(path) => path.into(),
            Picked::Cut(image) => image.into(),
        }
    }
}

impl Cropped {
    pub(crate) fn picked(&self) -> Picked {
        self.image.clone().map_or_else(|| Picked::File(self.path.clone()), Picked::Cut)
    }
}

const MAX_BYTES: usize = 10 * 1024 * 1024;
const TOO_LARGE: &str = "Uh oh! That file size was too large. Please use a different image under 10 MB.";

// Why a file can't be used at all. One that is cropped comes out smaller, so only one sent as it is has a limit.
fn problem(bytes: &[u8], as_is: bool) -> Option<&'static str> {
    use image::ImageFormat::{Avif, Gif, Jpeg, Png, WebP};
    // AVIF and HEIC name themselves in their first box, whatever the brand.
    let known = matches!(image::guess_format(bytes), Ok(Png | Jpeg | Gif | WebP | Avif)) || bytes.get(4..8) == Some(b"ftyp");
    match known {
        false => Some("That file type is not supported. Use a PNG, JPG, GIF, WEBP or AVIF."),
        true => (as_is && bytes.len() > MAX_BYTES).then_some(TOO_LARGE),
    }
}

// Discord recommends at least half of what a picture is sent at.
fn too_small(size: (u32, u32), output: (u32, u32)) -> Option<String> {
    let least = (output.0 / 2, output.1 / 2);
    (size.0 < least.0 || size.1 < least.1).then(|| format!("This image is {}x{}, so it may look blurry. We recommend at least {}x{}.", size.0, size.1, least.0, least.1))
}

type Done = Box<dyn FnOnce(&mut Waffle, Cropped, &mut Context<Waffle>)>;

pub(crate) struct CropDialog {
    state: Entity<CropperState>,
    path: PathBuf,
    output: (u32, u32),
    raw: String,
    small: Option<String>,
    done: Option<Done>,
    busy: bool,
}

impl Waffle {
    // Asks for a picture, then crops it to `mask`; `done` gets the cut, at most `output` pixels.
    pub(crate) fn pick_cropped(&mut self, mask: CropMask, output: (u32, u32), done: impl FnOnce(&mut Waffle, Cropped, &mut Context<Waffle>) + 'static, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(gpui_kit::PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            this.update(cx, |this, cx| this.crop_picture(path, mask, output, done, cx)).ok();
        })
        .detach(); // lint-allow(detached-task): ends once the file prompt resolves, and holds only a weak handle
    }

    pub(crate) fn crop_picture(&mut self, path: PathBuf, mask: CropMask, output: (u32, u32), done: impl FnOnce(&mut Waffle, Cropped, &mut Context<Waffle>) + 'static, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let read = cx.background_executor().spawn(async move {
                let bytes = std::fs::read(&path).ok()?;
                let picture = if ui::is_animated(&bytes) { None } else { image::load_from_memory(&bytes).ok() };
                Some((image_data(mime_of(&path), &bytes), problem(&bytes, picture.is_none()), picture, path))
            });
            let read = read.await;
            this.update(cx, |this, cx| {
                let Some((raw, problem, picture, path)) = read else { return this.show_failure("Couldn't read that file", cx) };
                if let Some(problem) = problem {
                    return this.show_failure(problem, cx);
                }
                // GAP: a format we can't decode (AVIF, HEIC) goes as picked, as a GIF does.
                let Some(picture) = picture else { return done(this, Cropped { data: raw, path, image: None }, cx) };
                let small = too_small((picture.width(), picture.height()), output);
                let state = cx.new(|_| CropperState::new(picture, mask));
                cx.observe(&state, |_, _, cx| cx.notify()).detach(); // lint-allow(detached-task, global-notify): ends when the cropper drops; dialogs are drawn by the app's root
                this.crop = Some(CropDialog { state, path, output, raw, small, done: Some(Box::new(done)), busy: false });
                cx.notify(); // lint-allow(global-notify): the dialog is drawn by the app's root, over every column
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): ends once the file is read, and holds only a weak handle
    }

    pub(crate) fn close_crop(&mut self, cx: &mut Context<Self>) -> bool {
        let open = self.crop.take().is_some();
        if open {
            cx.notify(); // lint-allow(global-notify): the dialog is drawn by the app's root, over every column
        }
        open
    }

    // Skip: the picture as it was picked.
    fn skip_crop(&mut self, cx: &mut Context<Self>) {
        // Base64 holds three bytes in four letters.
        if self.crop.as_ref().is_some_and(|d| d.raw.len() / 4 * 3 > MAX_BYTES) {
            return self.show_failure(TOO_LARGE, cx);
        }
        let Some(dialog) = self.crop.take() else { return };
        if let Some(done) = dialog.done {
            done(self, Cropped { data: dialog.raw, path: dialog.path, image: None }, cx);
        }
        cx.notify(); // lint-allow(global-notify): the dialog is drawn by the app's root, over every column
    }

    fn apply_crop(&mut self, cx: &mut Context<Self>) {
        let Some(dialog) = self.crop.as_mut().filter(|d| !d.busy) else { return };
        dialog.busy = true;
        let (crop, id) = (dialog.state.read(cx).crop(dialog.output), dialog.state.entity_id());
        cx.spawn(async move |this, cx| {
            let made = cx.background_executor().spawn(async move { crop.encode().map(|(bytes, mime)| (image_data(mime, &bytes), bytes, mime)) }).await;
            this.update(cx, |this, cx| {
                let Some(mut dialog) = this.crop.take_if(|d| d.state.entity_id() == id) else { return };
                let Some((data, bytes, mime)) = made else {
                    dialog.busy = false;
                    this.crop = Some(dialog);
                    return this.show_failure("Couldn't crop that picture", cx);
                };
                let format = if mime == "image/png" { gpui_kit::ImageFormat::Png } else { gpui_kit::ImageFormat::Jpeg };
                let image = Some(std::sync::Arc::new(gpui_kit::Image::from_bytes(format, bytes)));
                if let Some(done) = dialog.done {
                    done(this, Cropped { data, path: dialog.path, image }, cx);
                }
                cx.notify(); // lint-allow(global-notify): the dialog is drawn by the app's root, over every column
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): ends once the picture is encoded, and holds only a weak handle
        cx.notify(); // lint-allow(global-notify): the dialog is drawn by the app's root, over every column
    }

    pub(crate) fn render_crop(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let dialog = self.crop.as_ref()?;
        let head = ui::row()
            .child(div().flex_1().text_size(ui::TEXT_LG).line_height(ui::LINE_LG).font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)).child("Edit Image"))
            .child(ui::Button::new("crop-close").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconSm).icon(Glyph::X).tooltip_text("Close").on_click(cx.listener(|this, _, _, cx| _ = this.close_crop(cx))));
        let foot = ui::row()
            .gap_2()
            .child(ui::Button::new("crop-skip").variant(ui::ButtonVariant::Ghost).disabled(dialog.busy).child("Skip").on_click(cx.listener(|this, _, _, cx| this.skip_crop(cx))))
            .child(div().flex_1())
            .child(ui::Button::new("crop-cancel").variant(ui::ButtonVariant::Secondary).child("Cancel").on_click(cx.listener(|this, _, _, cx| _ = this.close_crop(cx))))
            .child(ui::Button::new("crop-apply").loading(dialog.busy.then_some("Applying")).child("Apply").on_click(cx.listener(|this, _, _, cx| this.apply_crop(cx))));
        let body = ui::DialogContent::new().child(head).child(ui::ImageCropper::new(&dialog.state)).children(dialog.small.clone().map(|small| ui::settings_caption(small, cx))).child(foot);
        let backdrop = div().id("crop-backdrop").absolute().inset_0().occlude().on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| _ = this.close_crop(cx)));
        Some(ui::Dialog::modal(backdrop, ui::Dialog::new("crop", ui::DIALOG_LG, body, window, cx), cx).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_pictures_discord_takes_are_opened() {
        let png = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
        assert_eq!(problem(&png, false), None);
        assert_eq!(problem(b"\0\0\0\x20ftypheic", true), None);
        assert!(problem(b"%PDF-1.7 and more", true).is_some());
        assert!(problem(b"", true).is_some());
        let mut big = png.to_vec();
        big.resize(MAX_BYTES + 1, 0);
        assert_eq!((problem(&big, true), problem(&big, false)), (Some(TOO_LARGE), None));
    }

    #[test]
    fn small_pictures_say_so() {
        assert_eq!(too_small((960, 540), (1920, 1080)), None);
        assert!(too_small((960, 539), (1920, 1080)).unwrap().contains("960x540"));
    }
}
