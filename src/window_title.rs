// The window's own title: where you are and what waits, as Mission Control, Alt-Tab, the taskbar and screen readers show it.
use gpui_kit::Window;

use crate::{Waffle, discord::ChannelKind};

impl Waffle {
    // Called as the rail draws, which it does whenever the place or a count changes.
    pub(crate) fn sync_window_title(&mut self, window: &mut Window) {
        let place = match (&self.channel, self.guild()) {
            (Some(c), guild) => {
                let mark = if guild.is_some() && matches!(c.kind, ChannelKind::Text | ChannelKind::Forum) { "#" } else { "" };
                let name = c.recipient.as_ref().map_or(c.name.as_str().into(), |u| crate::streamer_mode::display_name(self.friend_name(u), &u.username));
                [Some(format!("{mark}{name}")), guild.map(|g| g.name.clone())]
            }
            (None, Some(guild)) => [None, Some(guild.name.clone())],
            (None, None) => [self.me.is_some().then(|| "Friends".to_owned()), None],
        };
        let mentions = self.read_states.values().map(|r| r.mentions).sum();
        let unread = self.prefs.dock_badge && self.guilds.iter().any(|g| self.guild_badge(g).0);
        let title = title(&place.into_iter().flatten().collect::<Vec<_>>(), mentions, unread);
        if self.window_title != title {
            window.set_window_title(&title);
            self.window_title = title;
        }
    }
}

fn title(place: &[String], mentions: u32, unread: bool) -> String {
    let lead = match (mentions, unread) {
        (0, false) => String::new(),
        (0, true) => "• ".into(),
        (n, _) => format!("({n}) "),
    };
    let place = place.iter().map(String::as_str).chain(std::iter::once("Waffle")).collect::<Vec<_>>();
    format!("{lead}{}", place.join(" | "))
}

#[cfg(test)]
mod tests {
    use super::title;

    #[test]
    fn a_mention_count_leads_and_plain_unreads_get_a_dot() {
        let place = ["#general".to_owned(), "Waffle Hall".to_owned()];
        assert_eq!(title(&place, 0, false), "#general | Waffle Hall | Waffle");
        assert_eq!(title(&place, 3, true), "(3) #general | Waffle Hall | Waffle");
        assert_eq!(title(&place[..1], 0, true), "• #general | Waffle");
        assert_eq!(title(&[], 0, false), "Waffle");
    }
}
