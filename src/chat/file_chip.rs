// A link to a Discord attachment in a message's text: its file name on a chip, opened with a signature that still works.
use super::{media::fresh_link, *};

pub(super) const FILE: &str = "waffle://file/";

// The name a link to an attachment ends with; `None` for any other link.
pub(super) fn file_name(url: &str) -> Option<String> {
    let rest = ["https://cdn.discordapp.com/attachments/", "https://media.discordapp.net/attachments/"].iter().find_map(|host| url.strip_prefix(host))?;
    let mut parts = rest.split(['?', '#']).next()?.split('/');
    let (channel, id, name) = (parts.next()?, parts.next()?, parts.next()?);
    let numbers = [channel, id].iter().all(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()));
    // A bracket or a space would end the chip's own link early.
    if !numbers || name.is_empty() || parts.next().is_some() || url.contains(['(', ')', '<', '>']) || url.contains(char::is_whitespace) {
        return None;
    }
    let decoded = reqwest::Url::parse(&format!("https://x/?n={}", name.replace('+', "%2B"))).ok();
    Some(decoded.and_then(|u| u.query_pairs().next().map(|(_, n)| n.into_owned())).unwrap_or_else(|| name.to_owned()))
}

impl Waffle {
    /// Opens a web link; one to an attachment is signed first, since the one written down dies in a day.
    pub(crate) fn open_signed(&mut self, url: &str, cx: &mut Context<Self>) {
        match super::media::is_attachment(url) {
            true => self.open_file_link(url.to_owned(), cx),
            false => cx.open_url(url),
        }
    }

    pub(crate) fn open_file_link(&mut self, url: String, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return crate::link_preview::open_web(&url, cx) };
        cx.spawn(async move |_, cx| {
            // Discord's answer, or the link as it was written: a dead one says so on its own page.
            let fresh = fresh_link(&client, &url).await.unwrap_or(url);
            cx.update(|cx| crate::link_preview::open_web(&fresh, cx));
        })
        // lint-allow(detached-task): at most one request, then it ends
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::file_name;

    #[test]
    fn only_an_attachments_link_has_a_file_name() {
        assert_eq!(file_name("https://cdn.discordapp.com/attachments/1/2/my%20notes+v2.pdf?ex=1&is=2&hm=3").as_deref(), Some("my notes+v2.pdf"));
        assert_eq!(file_name("https://media.discordapp.net/attachments/1/2/a.png").as_deref(), Some("a.png"));
        for other in ["https://cdn.discordapp.com/emojis/1.png", "https://cdn.discordapp.com/attachments/1/2/", "https://cdn.discordapp.com/attachments/x/2/a.png", "https://example.com/attachments/1/2/a.png"] {
            assert_eq!(file_name(other), None, "{other}");
        }
    }
}
