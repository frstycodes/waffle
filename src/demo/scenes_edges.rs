// Loads that failed, each with its way to try again.
use super::*;

pub(super) fn edge_scenes(waffle: &mut Waffle, scene: &str, window: &mut Window, cx: &mut Context<Waffle>) {
    const OFFLINE: &str = "Can't reach Discord. Check your connection.";
    match scene {
        "gifs-failed" => {
            waffle.open_gifs(window, cx);
            waffle.gif_search.update(cx, |state, cx| state.set_value("capybara", window, cx));
            waffle.gif_picker = Some(crate::overlays::GifPicker { results: Some(Err(OFFLINE.into())), ..Default::default() });
        }
        "gif-categories-failed" => {
            waffle.open_gifs(window, cx);
            waffle.gif_picker = Some(crate::overlays::GifPicker { categories: Some(Err(OFFLINE.into())), ..Default::default() });
        }
        "report-failed" => scenes_files::demo_report(waffle, scene, cx),
        "jump-failed" => waffle.jump_failed("general".into(), "1".into(), OFFLINE.into(), cx),
        _ => {}
    }
}
