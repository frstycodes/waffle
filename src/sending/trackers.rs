//! Links pasted into the composer without what they carry to follow you: `utm_source` and its kind.
use std::rc::Rc;

use gpui_kit::{Context, Entity, Window};

use crate::{ComposerState, Waffle, icons::Glyph, toast::ToastAction};

// Checked against ClearURLs' public rules, 2026-12-25: only names it drops too, less the ones that could mean
// something to a site (`cmpid`, `spm`, `ref`, `__s`). A name ending in "*" stands for everything that starts so.
const ANYWHERE: [&str; 29] = [
    "utm_*", "mtm_*", "_ga", "_gl", "fbclid", "gclid", "dclid", "msclkid", "twclid", "yclid", "srsltid", "mc_cid", "mc_eid", "mkt_tok", "_hsenc", "__hssc", "__hstc", "__hsfp", "hsctatracking", "vero_id", "vero_conv",
    "oly_enc_id", "oly_anon_id", "_openstat", "wickedid", "rb_clickid", "ml_subscriber", "ml_subscriber_hash", "__twitter_impression",
];

// Names that mean something else on other sites, so they go only on these and what's under them.
const ON_SITE: [(&str, &[&str]); 10] = [
    ("youtube.com", &["si", "pp", "feature"]),
    ("youtu.be", &["si", "pp", "feature"]),
    ("twitter.com", &["s", "t", "ref_src", "ref_url"]),
    ("x.com", &["s", "t", "ref_src", "ref_url"]),
    ("spotify.com", &["si"]),
    ("instagram.com", &["igsh", "igshid"]),
    ("tiktok.com", &["_r", "_t", "_d", "u_code", "share_app_name", "share_iid"]),
    ("reddit.com", &["share_id", "rdt", "correlation_id", "ref_campaign", "ref_source", "_branch_match_id"]),
    ("facebook.com", &["__tn__", "__cft__*", "__xts__*", "mibextid", "paipv", "eav"]),
    ("aliexpress.com", &["spm", "scm", "algo_pvid", "algo_expid"]),
];

// Sites those rules leave alone: their links can break without a name above.
const LEFT_ALONE: [&str; 15] = [
    "matrix.org", "cloudflare.com", "prismic.io", "tangerine.ca", "gitlab.com", "github.com", "stripe.com", "irs.gov", "onet.pl", "sendgb.com", "firebaseappdistribution.googleapis.com", "youtrack.cloud", "ieeexplore.ieee.org",
    "steampowered.com", "agenciatributaria.gob.es",
];

// A sign-in, a redirect or a signed link is only good whole.
const WHOLE_PATHS: [&str; 7] = ["login", "signin", "oauth", "oauth2", "sso", "redirect", "verify"];
const WHOLE_NAMES: [&str; 6] = ["signature", "x-amz-signature", "x-goog-signature", "sig", "hmac", "hash"];

fn under(host: &str, site: &str) -> bool {
    host == site || host.strip_suffix(site).is_some_and(|sub| sub.ends_with('.'))
}

fn only_whole(host: &str, path: &str, query: &str) -> bool {
    let kept = |word: &str| WHOLE_PATHS.iter().any(|w| word.eq_ignore_ascii_case(w));
    let signed = query.split('&').filter_map(|pair| pair.split('=').next()).any(|name| WHOLE_NAMES.iter().any(|w| name.eq_ignore_ascii_case(w)));
    let account = host.starts_with("accounts.") || host.starts_with("myaccount.") || host.starts_with("login.");
    signed || account || LEFT_ALONE.iter().any(|site| under(host, site)) || path.split(|c: char| !c.is_ascii_alphanumeric()).any(kept) || path.ends_with("photo.php")
}

fn named(name: &str, patterns: &[&str]) -> bool {
    patterns.iter().any(|p| match p.strip_suffix('*') {
        Some(start) => name.starts_with(start),
        None => name == *p,
    })
}

fn tracks(host: &str, name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    named(&name, &ANYWHERE) || ON_SITE.iter().any(|(site, names)| under(host, site) && named(&name, names))
}

// One address without its trackers; None when it has none.
fn clean_link(link: &str) -> Option<String> {
    let (address, fragment) = link.split_once('#').map_or((link, None), |(a, f)| (a, Some(f)));
    let (base, query) = address.split_once('?')?;
    let place = base.split_once("://")?.1;
    let path = place.split_once('/').map_or("", |(_, path)| path);
    let host = place.split('/').next()?.rsplit('@').next()?.split(':').next()?.to_ascii_lowercase();
    if only_whole(&host, path, query) {
        return None;
    }
    let kept: Vec<&str> = query.split('&').filter(|pair| !tracks(&host, pair.split('=').next().unwrap_or_default())).collect();
    if kept.len() == query.split('&').count() {
        return None;
    }
    let mut out = base.to_owned();
    if !kept.is_empty() {
        out = format!("{out}?{}", kept.join("&"));
    }
    if let Some(fragment) = fragment {
        out = format!("{out}#{fragment}");
    }
    Some(out)
}

/// `text` with every address in it cleaned, and how many were; None when there was nothing to take out. Code keeps
/// its addresses as they are.
pub(crate) fn clean(text: &str) -> Option<(String, usize)> {
    if text.contains('`') {
        return None;
    }
    let (mut out, mut rest, mut cleaned) = (String::with_capacity(text.len()), text, 0);
    while let Some(start) = ["https://", "http://"].iter().filter_map(|scheme| rest.find(scheme)).min() {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let end = rest.find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '|' | ')')).unwrap_or(rest.len());
        let link = rest[..end].trim_end_matches(['.', ',', ';', ':', '!', '\'']);
        match clean_link(link) {
            Some(link) => {
                out.push_str(&link);
                cleaned += 1;
            }
            None => out.push_str(link),
        }
        rest = &rest[link.len()..];
    }
    out.push_str(rest);
    (cleaned > 0).then_some((out, cleaned))
}

impl Waffle {
    /// What a paste puts in the box for `text`, and how many of its links lost a tracker.
    pub(super) fn without_trackers(&self, text: &str) -> Option<(String, usize)> {
        self.prefs.clean_links.then(|| clean(text)).flatten()
    }

    /// Pastes the clipboard's words without the trackers in their links. False when they carry none, and the box's own
    /// paste should run.
    pub(super) fn paste_clean(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let input = self.composer.clone();
        self.paste_clean_in(&input, window, cx)
    }

    /// The same into any message box: the one a message is edited in.
    pub(crate) fn paste_clean_in(&mut self, input: &Entity<ComposerState>, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else { return false };
        let Some((cleaned, links)) = self.without_trackers(&text) else { return false };
        input.update(cx, |state, cx| state.replace(cleaned.clone(), window, cx));
        self.tell_cleaned(input, cleaned, text, links, cx);
        true
    }

    /// Says trackers went, with a way to have the links back as they were copied.
    pub(crate) fn tell_cleaned(&mut self, input: &Entity<ComposerState>, cleaned: String, original: String, links: usize, cx: &mut Context<Self>) {
        let input = input.downgrade();
        let run = Rc::new(move |this: &mut Waffle, cx: &mut Context<Waffle>| {
            let (main, input, cleaned, original) = (this.main_window, input.clone(), cleaned.clone(), original.clone());
            cx.defer(move |cx| {
                main.update(cx, |_, window, cx| {
                    input.update(cx, |state, cx| {
                        let Some(at) = state.value().rfind(&cleaned) else { return };
                        state.set_selected_range(at..at + cleaned.len(), cx);
                        state.replace(original, window, cx);
                        state.focus(window, cx);
                    })
                })
                .ok();
            });
        });
        let text = if links == 1 { "Removed tracking from the link" } else { "Removed tracking from the links" };
        self.show_toast_action(text, ToastAction { glyph: Glyph::Link, detail: None, label: "Undo".into(), run }, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trackers_go_and_the_rest_of_a_link_stays() {
        let one = |link: &str| clean(link).map(|(text, _)| text);
        assert_eq!(one("https://shop.example/a?utm_source=x&id=4&fbclid=y#top").as_deref(), Some("https://shop.example/a?id=4#top"));
        assert_eq!(one("https://shop.example/a?UTM_Medium=x").as_deref(), Some("https://shop.example/a"));
        assert_eq!(one("https://shop.example/a?id=4&page=2"), None);
        assert_eq!(one("https://shop.example/a"), None);
    }

    #[test]
    fn a_sites_own_trackers_go_only_there() {
        assert_eq!(clean("https://music.youtube.com/watch?v=abc&si=zzz").map(|c| c.0).as_deref(), Some("https://music.youtube.com/watch?v=abc"));
        assert_eq!(clean("https://example.com/watch?v=abc&si=zzz"), None);
        assert_eq!(clean("https://notx.com/a?s=20"), None);
        assert_eq!(clean("https://www.instagram.com/p/abc/?igsh=zzz").map(|c| c.0).as_deref(), Some("https://www.instagram.com/p/abc/"));
    }

    #[test]
    fn a_link_only_good_whole_stays_whole() {
        for link in ["https://site.example/login?utm_source=x", "https://accounts.google.com/a?utm_source=x", "https://github.com/a/b?utm_source=x", "https://files.example/a?utm_source=x&X-Amz-Signature=y", "https://site.example/OAuth2/start?gclid=1"] {
            assert_eq!(clean(link), None, "{link}");
        }
    }

    #[test]
    fn every_link_in_a_text_is_cleaned_and_its_words_kept() {
        let text = "see [this](https://a.example/?utm_id=1) and https://b.example/?gclid=2, then <https://c.example/?q=1>.";
        assert_eq!(clean(text), Some(("see [this](https://a.example/) and https://b.example/, then <https://c.example/?q=1>.".into(), 2)));
        assert_eq!(clean("`https://a.example/?utm_id=1`"), None);
    }
}
