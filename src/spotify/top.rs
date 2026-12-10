// The client's bar across the whole window, over the rail, the library and the page: back and forward after the
// traffic lights, home, the search and Browse centred on the window, as in Spotify's desktop app. A view of its own,
// so its hovers redraw only it.
use gpui_kit::{Context, Entity, IntoElement, Render, Subscription, Window, div, prelude::*};

use super::player::SpotifyPlayer;

pub struct SpotifyTopBar {
    player: Entity<SpotifyPlayer>,
    _observing: Subscription,
}

impl SpotifyTopBar {
    pub(super) fn new(player: Entity<SpotifyPlayer>, cx: &mut Context<Self>) -> Self {
        let observing = cx.observe(&player, |_, _, cx| cx.notify());
        Self { player, _observing: observing }
    }
}

impl Render for SpotifyTopBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("Spotify top bar");
        let lead = crate::layout::RAIL_WIDTH + crate::layout::traffic_lights_overhang(window) + crate::sidebar::HEADER_PAD;
        let bar = self.player.update(cx, |player, cx| player.signed_in().then(|| player.top_bar(lead, cx).into_any_element()));
        div().w_full().children(bar)
    }
}
