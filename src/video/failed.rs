// What stands over a clip that won't play: why, and the ways to it that are left.
use super::*;
use gpui_kit::FontWeight;

use crate::{playback::Failure, restart::Main, ui::Button};

// A tile smaller than this has room for the icons alone.
const ROOMY: (f32, f32) = (340., 170.);

impl VideoPlayer {
    pub(super) fn failed(&self, failure: &Failure, cx: &mut Context<Self>) -> AnyElement {
        let (width, height) = self.size.get();
        let roomy = width >= ROOMY.0 && height >= ROOMY.1;
        let button = |id: &'static str, glyph: Glyph, label: &'static str| match roomy {
            true => Button::new(id).scope(ui::ButtonScope::Media).child(label),
            false => ui::pip_button(id, glyph, label),
        };
        let (url, shared) = (self.url.clone(), self.shared.is_some());
        let again = failure.may_pass().then(|| {
            button("video-again", Glyph::Retry, "Try Again").on_click(cx.listener(
                |this, _, _, cx| {
                    cx.stop_propagation();
                    this.toggle(cx);
                },
            ))
        });
        let download = button("video-download", Glyph::Download, "Download").on_click(cx.listener(
            |this, _, _, cx| {
                cx.stop_propagation();
                this.download(cx);
            },
        ));
        let open =
            button("video-open", Glyph::Link, "Open in Browser").on_click(move |_, _, cx| {
                cx.stop_propagation();
                match shared {
                    true => crate::link_preview::open_web(&url, cx),
                    false => cx.open_url(&url),
                }
            });
        ui::col()
            .absolute()
            .inset_0()
            .items_center()
            .justify_center()
            .gap_3()
            .p_3()
            .bg(palette::media_scrim().opacity(0.8))
            .text_color(gpui_kit::white())
            .text_center()
            .child(
                ui::col()
                    .w_full()
                    .gap_1()
                    .child(
                        ui::line(if roomy {
                            "Waffle can't play this video"
                        } else {
                            "Can't play this"
                        })
                        .text_size(ui::TEXT_SM)
                        .font_weight(FontWeight::SEMIBOLD),
                    )
                    .when(roomy, |d| {
                        d.child(
                            div()
                                .text_size(ui::TEXT_SM)
                                .text_color(gpui_kit::white().opacity(0.75))
                                .child(failure.sentence()),
                        )
                    }),
            )
            .child(
                ui::row()
                    .gap_2()
                    .justify_center()
                    .children(again)
                    .child(download)
                    .child(open),
            )
            .into_any_element()
    }

    pub(super) fn download(&self, cx: &mut Context<Self>) {
        let Some(waffle) = cx.try_global::<Main>().and_then(|main| main.0.upgrade()) else {
            return;
        };
        if let Some(file) = self.shared.clone() {
            // Its card is what redraws, and the card's own update would find this one under way.
            return cx.defer(move |cx| crate::cloud::card::start(file, waffle.downgrade(), cx));
        }
        let (url, name) = (self.url.clone(), file_name(&self.url));
        waffle.update(cx, |waffle, cx| {
            waffle.save_download(url, move |_| name.clone(), cx)
        });
    }
}

fn file_name(url: &str) -> String {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    path.rsplit('/')
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or("video")
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_download_keeps_the_files_name() {
        assert_eq!(
            file_name("https://cdn.example/attachments/1/2/Show.S01E02.mkv?ex=1&is=2"),
            "Show.S01E02.mkv"
        );
        assert_eq!(file_name("https://cdn.example/"), "video");
    }

    #[test]
    fn every_failure_is_a_whole_sentence() {
        assert_eq!(
            Failure::Codec("ProRes".into()).sentence(),
            "It needs ProRes, which Waffle can't play."
        );
        assert_eq!(
            Failure::File("Windows Media files".into()).sentence(),
            "Waffle can't read Windows Media files."
        );
        assert!(
            Failure::Other("HTTP 404".into()).may_pass()
                && !Failure::Codec(String::new()).may_pass()
        );
    }
}
