// Discord signs attachment links for about a day. A feed left open longer asks for fresh ones before drawing them.
use std::collections::{HashMap, HashSet};

use super::*;
use crate::{discord::Method, store::now_ms};

// What signs a link: when it ends, when it was made, and the signature.
const SIGNED: [&str; 3] = ["ex", "is", "hm"];
// How many links one request asks for.
const AT_ONCE: usize = 50;

#[derive(Default)]
struct Asked {
    // Messages whose links were asked for; one that was refused stays, so it isn't asked again every frame.
    // lint-allow(unbounded-growth): one id per message seen with dead links and refused, a handful in a long run
    messages: HashSet<String>,
    // A favorite GIF's link as the account has it, and as signed again: None when Discord wouldn't.
    // lint-allow(unbounded-growth): one entry per favorite whose link died, and an account holds a few hundred
    gifs: HashMap<String, Option<String>>,
}

impl gpui_kit::Global for Asked {}

// Called as the message is drawn. The new links replace the old ones and it draws again.
pub(super) fn refresh_expired(message: &Message, ctx: &RowContext, cx: &mut App) {
    let dead = dead_links(message);
    if dead.is_empty() || !cx.default_global::<Asked>().messages.insert(message.id.clone()) {
        return;
    }
    let (this, channel_id, id) = (ctx.this.clone(), message.channel_id.clone(), message.id.clone());
    cx.defer(move |cx| _ = this.update(cx, |this, cx| this.refresh_links(channel_id, id, dead, cx)));
}

impl Waffle {
    fn refresh_links(&mut self, channel_id: String, id: String, dead: Vec<String>, cx: &mut Context<Self>) {
        // Not one of the feed's own rows: a forwarded copy, whose links go with the message that carries it.
        if self.message_mut(&channel_id, &id).is_none() {
            return;
        }
        let Some(client) = self.client.clone() else { return };
        cx.spawn(async move |this, cx| {
            let body = serde_json::json!({ "attachment_urls": dead });
            let Ok((200, answer)) = client.call_raw(Method::POST, "/attachments/refresh-urls".into(), Some(body)).await else { return };
            let fresh: Vec<String> = answer["refreshed_urls"].as_array().into_iter().flatten().filter_map(|u| u["refreshed"].as_str().map(str::to_owned)).collect();
            this.update(cx, |this, cx| {
                let Some(message) = this.message_mut(&channel_id, &id) else { return };
                fresh.iter().for_each(|fresh| resign_all(message, fresh));
                // Links that are still dead stay asked for, or every frame would ask again.
                if dead_links(message).is_empty() {
                    cx.default_global::<Asked>().messages.remove(&id);
                }
                this.redraw(crate::part::Column::Main, cx);
                this.redraw(crate::part::Column::Panel, cx);
            })
            .ok();
        })
        // lint-allow(detached-task): one request, then it ends; holds only a WeakEntity
        .detach();
    }
}

impl Waffle {
    /// Favorites keep the link their GIF had when it was starred, long dead when it was an upload. The account's
    /// list stays as it is: only what the picker draws is signed again.
    pub(crate) fn sign_favorite_gifs(&mut self, cx: &mut Context<Self>) {
        let now = now_ms() / 1000;
        let asked = cx.default_global::<Asked>();
        let mut dead = Vec::new();
        for gif in self.desk.favorites.gifs.iter_mut().filter(|gif| unsigned(&gif.src, now)) {
            match asked.gifs.get(&gif.src).cloned() {
                Some(Some(fresh)) if !unsigned(&fresh, now) => gif.src = fresh,
                Some(None) => {}
                _ => dead.push(gif.src.clone()),
            }
        }
        let Some(client) = self.client.clone().filter(|_| !dead.is_empty()) else { return };
        asked.gifs.extend(dead.iter().map(|url| (url.clone(), None)));
        cx.spawn(async move |this, cx| {
            for urls in dead.chunks(AT_ONCE) {
                let body = serde_json::json!({ "attachment_urls": urls });
                let answer = client.call_raw(Method::POST, "/attachments/refresh-urls".into(), Some(body)).await;
                let kept = this.update(cx, |this, cx| {
                    let asked = cx.default_global::<Asked>();
                    let Ok((200, answer)) = answer else {
                        // The picker's next opening asks again.
                        urls.iter().for_each(|url| _ = asked.gifs.remove(url));
                        return;
                    };
                    let signed = answer["refreshed_urls"].as_array().into_iter().flatten().filter_map(|u| u["refreshed"].as_str());
                    for fresh in signed {
                        for url in urls {
                            let mut again = url.clone();
                            resign(&mut again, fresh);
                            if again != *url {
                                asked.gifs.insert(url.clone(), Some(again));
                            }
                        }
                    }
                    for gif in &mut this.desk.favorites.gifs {
                        if let Some(Some(fresh)) = asked.gifs.get(&gif.src) {
                            gif.src.clone_from(fresh);
                        }
                    }
                    this.redraw_overlays(cx);
                });
                if kept.is_err() {
                    return;
                }
            }
        })
        // lint-allow(detached-task): a request per fifty favorites, then it ends; holds only a WeakEntity
        .detach();
    }
}

pub(in crate::chat) fn is_attachment(url: &str) -> bool {
    split(url).is_some()
}

// An attachment's link that won't open as it is: its time is over, or it was never signed.
fn unsigned(url: &str, now: u64) -> bool {
    is_attachment(url) && expires(url).is_none_or(|at| at <= now)
}

// `url` signed again when its time is over or it was never signed; `None` when it's good as it is, or Discord refuses.
pub(in crate::chat) async fn fresh_link(client: &crate::discord::Client, url: &str) -> Option<String> {
    if expires(url).is_some_and(|at| at > now_ms() / 1000) {
        return None;
    }
    let body = serde_json::json!({ "attachment_urls": [url] });
    let (_, answer) = client.call_raw(Method::POST, "/attachments/refresh-urls".into(), Some(body)).await.ok().filter(|(status, _)| *status == 200)?;
    answer["refreshed_urls"][0]["refreshed"].as_str().map(str::to_owned)
}

// The attachment links past their time, on the message and on the one it forwards.
fn dead_links(message: &Message) -> Vec<String> {
    let now = now_ms() / 1000;
    let own = message.media.iter().map(|m| &m.url).chain(message.files.iter().map(|f| &f.url));
    let mut dead: Vec<String> = own.filter(|url| expires(url).is_some_and(|at| at <= now)).cloned().collect();
    dead.extend(message.forward.iter().flat_map(|original| dead_links(original)));
    dead
}

fn resign_all(message: &mut Message, fresh: &str) {
    for media in &mut message.media {
        resign(&mut media.url, fresh);
        if let MediaKind::Video { poster } | MediaKind::Gif { poster } = &mut media.kind {
            resign(poster, fresh);
        }
    }
    message.media_files.iter_mut().chain(&mut message.files).for_each(|file| resign(&mut file.url, fresh));
    if let Some(original) = &mut message.forward {
        resign_all(original, fresh);
    }
}

// The path both of Discord's hosts serve an attachment at, and the link's parameters.
fn split(url: &str) -> Option<(&str, &str)> {
    let at = url.find("/attachments/").filter(|_| url.starts_with("https://cdn.discordapp.com/") || url.starts_with("https://media.discordapp.net/"))?;
    Some(url[at..].split_once('?').unwrap_or((&url[at..], "")))
}

fn param<'a>(query: &'a str, key: &str) -> Option<&'a str> {
    query.split('&').find_map(|kv| kv.strip_prefix(key)?.strip_prefix('='))
}

// When a signed link ends, in Unix seconds.
fn expires(url: &str) -> Option<u64> {
    u64::from_str_radix(param(split(url)?.1, "ex")?, 16).ok()
}

// Moves a fresh link's signature onto `url` when both name one file; its host and size stay.
fn resign(url: &mut String, fresh: &str) {
    let (Some((path, query)), Some((fresh_path, signature))) = (split(url), split(fresh)) else { return };
    if path != fresh_path {
        return;
    }
    let kept = query.split('&').filter(|kv| !kv.is_empty() && !SIGNED.contains(&kv.split('=').next().unwrap_or_default()));
    let signed = signature.split('&').filter(|kv| SIGNED.contains(&kv.split('=').next().unwrap_or_default()));
    let params: Vec<&str> = signed.chain(kept).collect();
    let base = url.split('?').next().unwrap_or_default();
    *url = format!("{base}?{}", params.join("&"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fresh_signature_moves_onto_the_same_file() {
        let old = "https://media.discordapp.net/attachments/1/2/a.png?ex=10&is=1&hm=aa&format=webp";
        assert_eq!(expires(old), Some(16));
        assert_eq!(expires("https://example.com/attachments/1/2/a.png?ex=10"), None);
        let mut url = old.to_owned();
        resign(&mut url, "https://cdn.discordapp.com/attachments/1/2/a.png?ex=ff&is=2&hm=bb&");
        assert_eq!(url, "https://media.discordapp.net/attachments/1/2/a.png?ex=ff&is=2&hm=bb&format=webp");
        let mut other = "https://cdn.discordapp.com/attachments/1/3/b.png?ex=10".to_owned();
        resign(&mut other, "https://cdn.discordapp.com/attachments/1/2/a.png?ex=ff");
        assert!(other.ends_with("ex=10"));
    }

    #[test]
    fn only_an_attachments_dead_link_is_sent_to_be_signed() {
        assert!(unsigned("https://media.discordapp.net/attachments/1/2/a.gif?ex=10&is=1&hm=a", 17));
        assert!(unsigned("https://cdn.discordapp.com/attachments/1/2/a.gif", 17));
        assert!(!unsigned("https://cdn.discordapp.com/attachments/1/2/a.gif?ex=ff", 17));
        for other in ["https://media.tenor.com/x/a.mp4", "https://example.com/attachments/1/2/a.gif", "https://cdn.discordapp.com.evil.example/attachments/1/2/a.gif"] {
            assert!(!unsigned(other, 17), "{other}");
        }
    }

    #[test]
    fn a_forwarded_copy_is_refreshed_with_its_message() {
        let media = crate::discord::Media { url: "https://cdn.discordapp.com/attachments/1/2/a.png?ex=10&is=1&hm=aa".into(), ..Default::default() };
        let mut message = Message { forward: Some(Box::new(Message { media: vec![media], ..Default::default() })), ..Default::default() };
        assert_eq!(dead_links(&message).len(), 1);
        resign_all(&mut message, "https://cdn.discordapp.com/attachments/1/2/a.png?ex=ffffffff&is=2&hm=bb");
        assert!(dead_links(&message).is_empty());
    }
}
