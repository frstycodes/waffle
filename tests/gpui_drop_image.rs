// images.rs drops pictures while a window renders or runs its callbacks, when gpui holds that window outside `App`:
// the drop has to reach its atlas anyway, once no frame shows the picture, or its GPU pages stay.
use std::sync::Arc;

use gpui_kit::prelude::*;
use gpui_kit::{Context, RenderImage, TestAppContext, VisualTestContext, Window, div, img, px};

struct Picture(Option<Arc<RenderImage>>);

impl Render for Picture {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().children(self.0.clone().map(|picture| img(picture).size(px(4.))))
    }
}

#[gpui_kit::test]
fn a_drop_inside_the_window_reaches_its_atlas(cx: &mut TestAppContext) {
    let picture = Arc::new(RenderImage::new([image::Frame::new(image::RgbaImage::new(4, 4))]));
    let (view, cx) = cx.add_window_view(|_, _| Picture(Some(picture.clone())));
    cx.run_until_parked();
    assert!(in_atlas(cx, &picture), "drawn into the window's atlas");

    let image = picture.clone();
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.0 = None;
            cx.notify();
        });
        cx.drop_image(image, None);
    });
    cx.run_until_parked();
    assert!(!in_atlas(cx, &picture), "dropped from inside the window: freed");
}

fn in_atlas(cx: &mut VisualTestContext, picture: &RenderImage) -> bool {
    cx.update(|window, _| window.has_image_atlas_entry(picture))
}
