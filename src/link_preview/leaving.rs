// Going somewhere outside Discord: the question asked first, the sites trusted there, and the known abusive ones that
// never open.
use std::collections::HashSet;

use gpui_kit::{App, Context, FontWeight, HighlightStyle, SharedString, StyledText, Window, div, prelude::*, px};
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::{is_web, places::{Outside, outside}, web_host};
use crate::{Waffle, discord, palette, ui::{self, Squircle}};

const BAD_DOMAINS: &str = "https://cdn.discordapp.com/bad-domains/updated_hashes.json";
const WAIT: std::time::Duration = std::time::Duration::from_secs(20);
// How tall an address may stand before it scrolls: the whole of it can be read, never cut.
const ADDRESS_MAX: f32 = 160.;

// The hashes of sites known to be abusive.
#[derive(Default)]
struct BadDomains(HashSet<Vec<u8>>);

impl gpui_kit::Global for BadDomains {}

// Not verified: that each entry is the SHA-256 of a domain in hex. Anything else is skipped, and matches nothing.
fn hashes(body: &Value) -> HashSet<Vec<u8>> {
    body.as_array().into_iter().flatten().filter_map(|v| unhex(v.as_str()?)).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    if text.len() != 64 || !text.is_ascii() {
        return None;
    }
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok()).collect()
}

// Whether `host`, or a domain it is under, is on the list.
fn listed(host: &str, bad: &HashSet<Vec<u8>>) -> bool {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    let mut domain = host.as_str();
    loop {
        if bad.contains(Sha256::digest(domain.as_bytes()).as_slice()) {
            return true;
        }
        match domain.split_once('.').filter(|(_, parent)| parent.contains('.')) {
            Some((_, parent)) => domain = parent,
            None => return false,
        }
    }
}

// An address as what leads to its host, the host, and the rest.
fn split_host<'a>(url: &'a str, host: &str) -> (&'a str, &'a str, &'a str) {
    let start = url.find("://").map_or(0, |at| at + 3);
    let end = start + url[start..].find(['/', '?', '#']).unwrap_or(url.len() - start);
    match url[start..end].to_ascii_lowercase().rfind(host).map(|at| start + at) {
        Some(at) => (&url[..at], &url[at..at + host.len()], &url[at + host.len()..]),
        None => ("", "", url),
    }
}

// The address the question is about, its site standing out.
struct Address {
    url: SharedString,
    host: String,
    scroll: gpui_kit::ScrollHandle,
}

impl Render for Address {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("Address");
        let (lead, host, _) = split_host(&self.url, &self.host);
        let strong = HighlightStyle { color: Some(palette::strong(cx)), font_weight: Some(FontWeight::SEMIBOLD), ..Default::default() };
        let text = StyledText::new(self.url.clone()).with_highlights([(lead.len()..lead.len() + host.len(), strong)]);
        let text = div().w_full().min_w_0().p_3().text_size(ui::TEXT_SM).line_height(ui::LINE_SM).text_color(palette::muted(cx)).child(text);
        // Sized by its content up to the cap.
        ui::col().squircle(ui::RADIUS_LG).bg(palette::surface(palette::Level::Page, cx)).max_h(px(ADDRESS_MAX)).child(ui::ScrollArea::new(div().id("leaving-address").max_h(px(ADDRESS_MAX)).child(text), &self.scroll))
    }
}

impl Waffle {
    /// Once a session: the abusive sites no link may open.
    pub(crate) fn fetch_bad_domains(&mut self, cx: &mut Context<Self>) {
        if cx.has_global::<BadDomains>() {
            return;
        }
        cx.set_global(BadDomains::default());
        cx.spawn(async move |_, cx| {
            // A public file: nothing of the account goes with the request.
            let fetch = async move { reqwest::Client::new().get(BAD_DOMAINS).timeout(WAIT).send().await?.error_for_status()?.json::<Value>().await };
            if let Ok(Ok(body)) = discord::runtime().spawn(fetch).await {
                let found = cx.background_spawn(async move { hashes(&body) }).await;
                cx.update(|cx: &mut App| cx.set_global(BadDomains(found)));
            }
        })
        // lint-allow(detached-task): one request, ended by its answer
        .detach();
    }

    // True, and says so, when a link goes to a known abusive site.
    fn stops_abusive(&mut self, url: &str, cx: &mut Context<Self>) -> bool {
        let bad = web_host(url).is_some_and(|host| cx.try_global::<BadDomains>().is_some_and(|bad| listed(&host, &bad.0)));
        if bad {
            self.warn_abusive(cx);
        }
        bad
    }

    pub(crate) fn warn_abusive(&mut self, cx: &mut Context<Self>) {
        self.notice(
            "Dangerous Website Ahead",
            "Heads up, this link goes to a known abusive domain. Websites like these might try to trick you into sharing personal information, steal your password, or install unwanted software on your device.",
            "Go Back",
            cx,
        );
    }

    // A web link that shows where it goes: the browser, unless the site is known to be abusive.
    pub(super) fn open_shown(&mut self, url: &str, cx: &mut Context<Self>) {
        if is_web(url) && !self.stops_abusive(url, cx) {
            self.open_signed(url, cx);
        }
    }

    // A link somewhere else, asked about first unless its site or app was trusted there.
    pub(crate) fn leave_for(&mut self, url: String, cx: &mut Context<Self>) {
        let (body, domain) = match outside(&url) {
            Outside::Refused => return,
            Outside::Malformed => return self.notice("Hold Up!", format!("This link {url} is malformed and potentially dangerous."), "Okay", cx),
            Outside::Site(site) => ("This link is taking you to the following website", site),
            Outside::App(scheme) => ("This link is trying to open an application on your device", format!("{scheme}:")),
        };
        if self.stops_abusive(&url, cx) {
            return;
        }
        let url = url.trim_start().to_owned();
        if self.prefs.trusted_link_domains.contains(&domain) {
            return self.open_signed(&url, cx);
        }
        let address = Address { url: url.clone().into(), host: domain.clone(), scroll: Default::default() };
        self.confirm("Leaving Discord", body, if domain.ends_with(':') { "Open" } else { "Visit Site" }, move |this, _, cx| this.open_signed(&url, cx), cx);
        self.set_dialog_plain();
        self.set_dialog_cancel("Go Back");
        let address = cx.new(|_| address);
        self.set_dialog_view(address.into());
        self.set_dialog_check(format!("Trust {domain} links from now on"), move |this, _| {
            this.prefs.trusted_link_domains.push(domain.clone());
            this.prefs.save();
        });
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_listed_site_and_what_is_under_it_are_stopped() {
        let hex: String = Sha256::digest(b"evil.example").iter().map(|b| format!("{b:02x}")).collect();
        let bad = hashes(&json!([hex, "nonsense", 4]));
        assert_eq!(bad.len(), 1);
        assert!(listed("evil.example", &bad) && listed("Login.Evil.Example.", &bad));
        assert!(!listed("notevil.example", &bad) && !listed("example", &bad));
    }

    #[test]
    fn the_site_stands_out_of_its_address() {
        assert_eq!(split_host("https://evil.example/a?b=evil.example", "evil.example"), ("https://", "evil.example", "/a?b=evil.example"));
        assert_eq!(split_host("https://discord.com@Evil.example", "evil.example"), ("https://discord.com@", "Evil.example", ""), "a name in front of the host isn't it");
        assert_eq!(split_host("steam://run/440", "steam:"), ("", "", "steam://run/440"));
    }
}
