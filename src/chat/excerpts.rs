// Messages in a few lines for places outside a feed: a forum's cards.
use super::*;

// Custom emoji beside a card's small text.
const EMOJI: f32 = 18.;

impl Waffle {
    /// What each message says with its styling and emoji, on one line: its mentions named and its spoilers covered.
    pub(crate) fn excerpts(&self, messages: &[Message], cx: &mut Context<Self>) -> Vec<String> {
        let tables = self.feed_tables(messages, cx);
        let look = wire::Lookup { names: &tables.names, roles: &tables.role_names, channels: &tables.channel_names, marks: &tables.channel_marks, emoji: wire::Faces::Pictures { animate: true } };
        messages
            .iter()
            .map(|m| crate::p2p::app::summary(m).unwrap_or_else(|| inline_emoji_sized(&format::styled_line(&outside_code(&m.content, |text| wire::prose(text, &look))), EMOJI)))
            .collect()
    }
}

/// An excerpt as its card shows it, cut to `lines`.
pub(crate) fn excerpt(id: SharedString, text: SharedString, lines: usize) -> AnyElement {
    crate::link_preview::markdown(id, text).selectable(false).max_lines(lines).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_excerpt_keeps_its_styling_and_loses_its_links() {
        assert_eq!(format::styled_line("# **Bold** news\nfrom [@Wren](waffle://user/1)"), "**Bold** news from @Wren");
        assert_eq!(format::styled_line(r"hi [:cat\_nap:](waffle://emoji/a/42) [😀](waffle://emoji/u/😀)"), "hi <a:cat_nap:42> 😀");
        assert_eq!(format::linked_line("## ask [@Wren](waffle://user/1)\nor ||him||"), "ask [@Wren](waffle://user/1) or ███");
        assert_eq!(format::styled_line("the end: ||he wins|| ||open"), "the end: ███████ ||open");
    }
}
