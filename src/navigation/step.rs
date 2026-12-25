//! Alt+↑/↓: the row above or below the open one in the channel list or your DMs, wrapping round.
use gpui_kit::{Context, Window};

use crate::{
    Waffle,
    discord::{Channel, ChannelKind},
    joining::GuildPage,
    shortcuts::wrap,
};

enum Stop {
    Guide,
    Friends,
    Requests,
    Channel(Box<Channel>),
}

impl Waffle {
    pub(crate) fn step_channel(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        let mut stops = self.stops();
        let here = stops.iter().position(|s| self.at(s));
        let Some(next) = step(here, delta, stops.len()) else { return };
        match stops.swap_remove(next) {
            Stop::Guide => self.open_guild_page(GuildPage::Guide, cx),
            Stop::Friends => self.open_home(cx),
            Stop::Requests => self.open_requests(crate::requests::RequestsTab::Requests, cx),
            Stop::Channel(channel) if channel.kind == ChannelKind::Voice => self.show_call(*channel, window, cx),
            Stop::Channel(channel) => self.open_channel(*channel, window, cx),
        }
    }

    // What the keys stop at, in the list's order: everything that opens in the main column, and of the voice channels
    // only the one you're in.
    fn stops(&self) -> Vec<Stop> {
        let channel = |c: Channel| Stop::Channel(Box::new(c));
        let Some(guild) = self.guild() else {
            let requests = (!self.dm_requests.is_empty()).then_some(Stop::Requests);
            return std::iter::once(Stop::Friends).chain(requests).chain(self.dm_order().into_iter().map(channel)).collect();
        };
        let mut stops = Vec::new();
        stops.extend(crate::joining::has_guide(guild).then_some(Stop::Guide));
        for c in self.sidebar_sections(guild).into_iter().flat_map(|(_, channels)| channels) {
            let threads: Vec<Channel> = self.listed_threads(&c, guild).into_iter().cloned().collect();
            let shown = match c.kind {
                ChannelKind::Text | ChannelKind::Forum => true,
                ChannelKind::Voice => self.call.as_ref().is_some_and(|call| call.channel.id == c.id),
                ChannelKind::Category | ChannelKind::Dm | ChannelKind::Thread | ChannelKind::Other => false,
            };
            stops.extend(shown.then(|| channel(c)));
            stops.extend(threads.into_iter().map(channel));
        }
        stops
    }

    fn at(&self, stop: &Stop) -> bool {
        let open = self.channel.as_ref().map(|c| c.id.as_str());
        let call = self.call.as_ref().filter(|_| self.call_view).map(|c| c.channel.id.as_str());
        match stop {
            Stop::Guide => call.is_none() && self.guild_page == Some(GuildPage::Guide),
            Stop::Requests => self.requests_page.is_some(),
            Stop::Friends => open.is_none() && self.requests_page.is_none(),
            Stop::Channel(c) => call.or(open.filter(|_| self.guild_page.is_none())) == Some(c.id.as_str()),
        }
    }
}

// The row `delta` from `current` in a list of `len`, round its ends; from none, the first or the last.
fn step(current: Option<usize>, delta: isize, len: usize) -> Option<usize> {
    let from = current.unwrap_or(if delta > 0 { len.wrapping_sub(1) } else { 0 });
    (len > 0).then(|| wrap(from, delta, len))
}

#[cfg(test)]
mod tests {
    use super::step;

    #[test]
    fn stepping_wraps_round_and_never_panics_on_an_empty_list() {
        assert_eq!(step(None, 1, 0), None);
        assert_eq!(step(None, 1, 3), Some(0));
        assert_eq!(step(None, -1, 3), Some(2));
        assert_eq!(step(Some(0), -1, 3), Some(2));
        assert_eq!(step(Some(1), 1, 3), Some(2));
        assert_eq!(step(Some(2), 1, 3), Some(0));
    }
}
