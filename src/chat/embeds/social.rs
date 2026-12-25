// Spotify, X and Bluesky links unfurled as cards of their own: a song or album as a compact player row, a post
// as its author, text, pictures and counts. Discord's own fields feed them; anything else stays a plain embed.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Site {
    Spotify,
    X,
    Bluesky,
}

impl Site {
    fn label(self) -> &'static str {
        match self {
            Site::Spotify => "Spotify",
            Site::X => "X",
            Site::Bluesky => "Bluesky",
        }
    }
}

// Which site an embed comes from: by Discord's provider name, else by the link's host. A bot's own embed that only
// links there is no unfurled post and keeps the plain card with everything the bot wrote.
pub(super) fn site_of(embed: &Embed) -> Option<Site> {
    let provider = embed.provider.as_deref().unwrap_or_default().to_ascii_lowercase();
    let host = embed.url.as_deref().and_then(|url| url.split("://").nth(1)).and_then(|rest| rest.split(['/', '?', '#']).next()).unwrap_or_default().trim_start_matches("www.").to_ascii_lowercase();
    let host = if embed.rich { "" } else { host.as_str() };
    match (provider.as_str(), host) {
        ("spotify", _) | (_, "open.spotify.com") => Some(Site::Spotify),
        ("twitter" | "x", _) | (_, "twitter.com" | "x.com") => Some(Site::X),
        ("bluesky" | "bluesky social", _) | (_, "bsky.app") => Some(Site::Bluesky),
        _ => None,
    }
}

// "Jules Park (@julespark)" → the name and "@julespark"; an author without a handle is all name.
pub(super) fn name_and_handle(author: &str) -> (&str, Option<&str>) {
    let Some((name, rest)) = author.rsplit_once(" (@") else { return (author, None) };
    match rest.strip_suffix(')') {
        Some(_) => (name.trim(), Some(&author[name.len() + 2..author.len() - 1])),
        None => (author, None),
    }
}

// The counts a post's fields carry, as "128 replies", in reply, repost, like order.
pub(super) fn engagement(fields: &[(String, String, bool)]) -> Vec<String> {
    let count = |names: &[&str], label: &str| {
        let field = fields.iter().find(|(name, _, _)| names.iter().any(|n| name.to_ascii_lowercase().contains(n)));
        field.map(|(_, value, _)| format!("{} {label}", value.trim()))
    };
    [count(&["repl", "comment"], "replies"), count(&["repost", "retweet", "share"], "reposts"), count(&["like", "favorite"], "likes")].into_iter().flatten().collect()
}

pub(super) fn unfurl(site: Site, embed: &Embed, row: Option<&Message>, key: String, ctx: &RowContext, cx: &App) -> AnyElement {
    let width = EMBED_WIDTH.min(ctx.column);
    let bar = embed.color.map_or(palette::line_strong(cx), palette::data_color);
    let provider = div().text_size(ui::TEXT_XS).font_weight(FontWeight::MEDIUM).text_color(palette::faint(cx)).child(site.label());
    let body = match site {
        Site::Spotify => track(embed, &key, ctx, cx),
        Site::X | Site::Bluesky => post(embed, row, &key, width, ctx, cx),
    };
    let card = card_shell(bar, site != Site::Spotify, width, cx).child(provider).child(body);
    div().pt(px(ACCESSORY_GAP)).child(card).into_any_element()
}

fn open_link(ctx: &RowContext, url: String) -> impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static {
    let this = ctx.this.clone();
    move |_, window, cx| {
        cx.stop_propagation();
        this.update(cx, |this, cx| this.open_link(&url, window, cx)).ok();
    }
}

// The art, then the title and what Discord says under it, and a play button that opens the track.
fn track(embed: &Embed, key: &str, ctx: &RowContext, cx: &App) -> AnyElement {
    let art = embed.thumbnail.as_ref().or(embed.images.first()).map(|m| img(crate::discord::sized_image(&m.url, SPOTIFY_ART, SPOTIFY_ART, (m.width, m.height))).size(px(SPOTIFY_ART)).flex_none().squircle(RADIUS_SM).object_fit(gpui_kit::ObjectFit::Cover));
    let subtitle = embed.description.as_deref().and_then(|d| d.lines().next()).filter(|l| !l.is_empty());
    let url = embed.url.clone();
    ui::row()
        .gap_3()
        .children(art)
        .child(
            ui::col().min_h_0().flex_1().gap_0p5().child(ui::line(embed.title.clone().unwrap_or_default()).text_size(ui::TEXT_MD).font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx))).children(subtitle.map(|s| ui::line(s.to_owned()).text_size(ui::TEXT_XS).text_color(palette::muted(cx)))),
        )
        .children(url.map(|url| {
            ui::Button::new(SharedString::from(format!("{key}-play"))).size(ui::ButtonSize::IconSm).icon(Glyph::Play).tooltip_text("Play on Spotify").on_click(open_link(ctx, url))
        }))
        .into_any_element()
}

// The author over the post's text, its pictures, and one line of counts.
fn post(embed: &Embed, row: Option<&Message>, key: &str, width: f32, ctx: &RowContext, cx: &App) -> AnyElement {
    let author = embed.author.as_deref().map(|author| {
        let (name, handle) = name_and_handle(author);
        let target = embed.author_url.clone().or_else(|| embed.url.clone());
        ui::row()
            .id(SharedString::from(format!("{key}-author")))
            .gap_2()
            .children(embed.author_icon.clone().map(|icon| ui::Avatar::new(icon, 32.)))
            .child(ui::line(name.to_owned()).font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)))
            .children(handle.map(|h| ui::line(h.to_owned()).flex_1().text_size(ui::TEXT_XS).text_color(palette::faint(cx))))
            .when_some(target, |d, url| d.cursor_pointer().hover(|s| s.underline()).on_click(super::follow(ctx, row, url)))
    });
    let text = embed.description.as_deref().map(|text| div().text_color(palette::text(cx)).child(markdown(SharedString::from(format!("{key}-text")), text, EMBED_TEXT, ctx)));
    let inner = width - EMBED_PAD.1 - EMBED_PAD.3 - EMBED_BAR - 2.;
    let media = ctx.media.links.then(|| embed_media(embed, row, key, inner, ctx, cx)).flatten();
    let counts = engagement(&embed.fields).join(" · ");
    ui::col().gap_1p5().children(author).children(text).children(media).children((!counts.is_empty()).then(|| div().pt_1().text_size(ui::TEXT_XS).text_color(palette::faint(cx)).child(counts))).into_any_element()
}

// A track's square art.
const SPOTIFY_ART: f32 = 64.;

#[cfg(test)]
mod tests {
    use super::*;

    fn from(provider: Option<&str>, url: Option<&str>) -> Embed {
        Embed { provider: provider.map(str::to_owned), url: url.map(str::to_owned), ..Default::default() }
    }

    #[test]
    fn sites_by_provider_or_host() {
        assert_eq!(site_of(&from(Some("Spotify"), None)), Some(Site::Spotify));
        assert_eq!(site_of(&from(None, Some("https://open.spotify.com/track/1"))), Some(Site::Spotify));
        assert_eq!(site_of(&from(Some("Twitter"), None)), Some(Site::X));
        assert_eq!(site_of(&from(None, Some("https://www.x.com/jules/status/1"))), Some(Site::X));
        assert_eq!(site_of(&from(Some("Bluesky Social"), None)), Some(Site::Bluesky));
        assert_eq!(site_of(&from(None, Some("https://bsky.app/profile/sam/post/1"))), Some(Site::Bluesky));
        let bots = |provider| Embed { rich: true, ..from(provider, Some("https://x.com/jules/status/1")) };
        assert_eq!(site_of(&bots(None)), None, "a bot's embed keeps its fields");
        assert_eq!(site_of(&bots(Some("Twitter"))), Some(Site::X));
        assert_eq!(site_of(&from(Some("YouTube"), Some("https://youtu.be/x"))), None);
    }

    #[test]
    fn author_splits_into_name_and_handle() {
        assert_eq!(name_and_handle("Jules Park (@julespark)"), ("Jules Park", Some("@julespark")));
        assert_eq!(name_and_handle("Sam (Ito) (@sam.example)"), ("Sam (Ito)", Some("@sam.example")));
        assert_eq!(name_and_handle("Just A Name"), ("Just A Name", None));
    }

    #[test]
    fn counts_in_reply_repost_like_order() {
        let field = |name: &str, value: &str| (name.to_owned(), value.to_owned(), true);
        let fields = [field("Likes", "4.1K"), field("Retweets", "940"), field("Replies", "128"), field("Views", "9")];
        assert_eq!(engagement(&fields), ["128 replies", "940 reposts", "4.1K likes"]);
        assert!(engagement(&[]).is_empty());
    }
}
