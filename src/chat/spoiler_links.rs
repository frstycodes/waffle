// A link inside a spoiler: what it unfurls into stays covered, card by card, until clicked.
use super::*;

// Whether a spoiler in `content` holds a link. Discord then covers every preview of the message, not only that link's.
pub(crate) fn spoils_links(content: &str) -> bool {
    spoiled(content).any(|part| !wire::links_in(part).is_empty())
}

// `content` without what its spoilers hide, for reading which links may show a card.
pub(super) fn in_the_open(content: &str) -> String {
    let parts = spoiler_parts(content);
    let closed = parts.len() - 1;
    parts.into_iter().enumerate().filter(|(i, _)| i % 2 == 0 || *i == closed).map(|(_, part)| part).collect::<Vec<_>>().join(" ")
}

// The text between each pair of `||`; an opening one with no end hides nothing.
fn spoiled(content: &str) -> impl Iterator<Item = &str> {
    let parts = spoiler_parts(content);
    let closed = parts.len() - 1;
    parts.into_iter().enumerate().filter(move |(i, _)| i % 2 == 1 && *i < closed).map(|(_, part)| part)
}

// `embed_card` of one of `message`'s embeds, covered while a spoiler hides its link. The card under the cover keeps
// its size and isn't painted, so its words can't be read through it.
pub(super) fn embed(message: &Message, embed: &Embed, row: Option<&Message>, poll_message: Option<&str>, key: String, ctx: &RowContext, cx: &App) -> AnyElement {
    let cover = format!("{key}-spoiler");
    let covered = embed.poll.is_none() && spoils_links(&message.content) && !ctx.spoilers_revealed(&cover);
    let card = embed_card(embed, row, poll_message, key, ctx, cx);
    if !covered {
        return card;
    }
    let corners = ui::all(RADIUS_MD);
    div()
        .relative()
        .self_start()
        .max_w_full()
        .child(ui::col().invisible().child(card))
        .child(div().absolute().left_0().right_0().bottom_0().top(px(ACCESSORY_GAP)).child(media_veil(cover, "SPOILER", corners, ctx)))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_in_a_closed_spoiler_covers_the_previews() {
        assert!(spoils_links("the ending: ||https://a.io/end||"));
        assert!(spoils_links("|| see [this](https://a.io) || and https://b.io"));
        assert!(!spoils_links("||quiet|| https://a.io"));
        assert!(!spoils_links("a || https://a.io"), "never closed");
        assert!(!spoils_links("`||https://a.io||`"), "code");
    }

    #[test]
    fn hidden_links_ask_for_no_card() {
        assert_eq!(in_the_open("one || two || three").split_whitespace().collect::<Vec<_>>(), ["one", "three"]);
        assert_eq!(in_the_open("one || two").split_whitespace().collect::<Vec<_>>(), ["one", "two"]);
    }
}
