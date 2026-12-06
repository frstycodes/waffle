// A virtualized list lays out its rows during prepaint. An image in a row has to find the surrounding
// image cache then too; otherwise it falls back to gpui's global asset cache, which keeps every image it
// decodes until the app quits (most of a hidden window's heap after browsing).
use std::{cell::RefCell, rc::Rc, sync::Arc};

use gpui_kit::prelude::*;
use gpui_kit::{
    App, Context, Entity, ImageCache, ImageCacheError, ImgResourceLoader, ListAlignment, ListState, RenderImage, Resource, TestAppContext, Window, image_cache, img, list,
    px,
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

struct Feed {
    cache: Entity<Counting>,
    rows: ListState,
}

impl Render for Feed {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let rows = list(self.rows.clone(), |_, _, _| img("https://cdn.example/row.png").size(px(10.)).into_any_element()).size_full();
        image_cache(self.cache.clone()).size_full().child(rows)
    }
}

#[gpui_kit::test]
fn an_image_in_a_list_row_loads_through_the_surrounding_cache(cx: &mut TestAppContext) {
    let loads = Rc::new(RefCell::new(Vec::new()));
    let cache = cx.new(|_| Counting { loads: loads.clone() });
    cx.add_window(|_, _| Feed { cache, rows: ListState::new(1, ListAlignment::Top, px(100.)) });
    cx.run_until_parked();

    assert!(loads.borrow().iter().any(|uri| uri.ends_with("row.png")), "{:?}", loads.borrow());
    let global = Resource::Uri("https://cdn.example/row.png".into());
    assert!(!cx.update(|cx| cx.has_asset::<ImgResourceLoader>(&global)), "the row's image went to gpui's global cache");
}
