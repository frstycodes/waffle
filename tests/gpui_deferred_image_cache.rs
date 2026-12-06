// Waffle draws every image through its own cache (images.rs), which frees them when they leave the screen
// and when the window hides. An image inside `deferred()` (every floating popover) is laid out after the
// cache's element has finished, so it has to find the same cache then; otherwise it falls back to gpui's
// global asset cache, which keeps every image it decodes until the app quits.
use std::{cell::RefCell, rc::Rc, sync::Arc};

use gpui_kit::prelude::*;
use gpui_kit::{
    App, Context, Entity, ImageCache, ImageCacheError, ImgResourceLoader, RenderImage, Resource, TestAppContext, Window, deferred, div, image_cache, img, px,
};

#[derive(Default)]
struct Counting {
    loads: Rc<RefCell<Vec<String>>>,
}

impl ImageCache for Counting {
    fn load(&mut self, resource: &Resource, _: &mut Window, _: &mut App) -> Option<Result<Arc<RenderImage>, ImageCacheError>> {
        if let Resource::Uri(uri) = resource {
            self.loads.borrow_mut().push(uri.to_string());
        }
        None
    }
}

struct Popover {
    cache: Entity<Counting>,
}

impl Render for Popover {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let inline = img("https://cdn.example/inline.png").size(px(10.));
        let floating = deferred(img("https://cdn.example/floating.png").size(px(10.)));
        image_cache(self.cache.clone()).size_full().child(div().size_full().child(inline).child(floating))
    }
}

#[gpui_kit::test]
fn an_image_in_a_deferred_popover_loads_through_the_surrounding_cache(cx: &mut TestAppContext) {
    let loads = Rc::new(RefCell::new(Vec::new()));
    let cache = cx.new(|_| Counting { loads: loads.clone() });
    cx.add_window(|_, _| Popover { cache });
    cx.run_until_parked();

    assert!(loads.borrow().iter().any(|uri| uri.ends_with("inline.png")), "{:?}", loads.borrow());
    assert!(loads.borrow().iter().any(|uri| uri.ends_with("floating.png")), "{:?}", loads.borrow());
    for uri in ["https://cdn.example/inline.png", "https://cdn.example/floating.png"] {
        let global = Resource::Uri(uri.into());
        assert!(!cx.update(|cx| cx.has_asset::<ImgResourceLoader>(&global)), "{uri} went to gpui's global cache");
    }
}
