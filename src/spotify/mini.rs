// The rail record's hover card, the first prototype's mini player: the song's art and name, the scrubber and
// the keys, without opening the client.
use gpui_kit::{AnyElement, AnyView, App, AppContext, Context, Entity, IntoElement, ParentElement, Render, SharedString, Styled, Subscription, Task, Window, div, prelude::*, px};

use super::{disc::artists, player::SpotifyPlayer};
use crate::ui::prelude::*;

const MINI_WIDTH: f32 = 320.;
const MINI_ART: f32 = 56.;
const TICK: std::time::Duration = std::time::Duration::from_secs(1);

pub(super) struct MiniPlayer {
    player: Entity<SpotifyPlayer>,
    _observing: Subscription,
    // Runs the scrubber's clock while the card shows; dropped with the card.
    _tick: Task<()>,
    second: i64,
}

impl MiniPlayer {
    pub(super) fn view(player: Entity<SpotifyPlayer>, cx: &mut App) -> AnyView {
        cx.new(|cx| {
            let observing = cx.observe(&player, |_, _, cx| cx.notify());
            let tick = cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(TICK).await;
                    let alive = this.update(cx, |this: &mut Self, cx| {
                        let second = this.player.read(cx).state.as_ref().map_or(0, |s| s.position_ms(chrono::Utc::now().timestamp_millis()) / 1000);
                        if second != this.second {
                            this.second = second;
                            cx.notify();
                        }
                    });
                    if alive.is_err() {
                        break;
                    }
                }
            });
            Self { player, _observing: observing, _tick: tick, second: -1 }
        })
        .into()
    }
}

impl Render for MiniPlayer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("Spotify mini player");
        let card = self.player.update(cx, |player, cx| player.mini_player(window, cx));
        div().children(card)
    }
}

impl SpotifyPlayer {
    fn mini_player(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let state = self.state.clone()?;
        let art = ui::artwork(state.track.thumb.clone().map(SharedString::from), MINI_ART).squircle(ui::RADIUS_SM);
        let name = ui::col()
            .flex_1()
            .child(ui::line(state.track.name.clone()).font_weight(gpui_kit::FontWeight::BOLD).text_color(palette::strong(cx)))
            .child(ui::line(artists(&state.track)).text_size(TEXT_SM).text_color(palette::muted(cx)));
        let head = ui::row().gap_3().child(art).child(name);
        let keys = ui::row().justify_center().child(self.keys("spotify-mini", &state, window, cx));
        let card = ui::PopoverContent::new(cx).id("spotify-mini").occlude().w(px(MINI_WIDTH)).p_4().gap_3().child(head).child(self.scrubber("spotify-mini", &state, true, cx)).child(keys);
        Some(card.into_any_element())
    }
}
