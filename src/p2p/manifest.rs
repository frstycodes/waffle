// The link a Waffle P2P message carries: `https://trywaffle.dev/p2p#v1.<base64url JSON>`. The details sit after
// `#`, which browsers never send to a server, so the key never reaches the site or its link preview.
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};

const PAGE: &str = "https://trywaffle.dev/p2p";
// Links up to 0.44.1 carry the site's first address. They stay in people's messages, so they still have to open.
const OLD_PAGE: &str = "https://waffle.frsty.dev/p2p";
const VERSION: &str = "#v1.";

pub fn has_link(text: &str) -> bool {
    link_payloads(text).next().is_some()
}

pub fn is_link_page(url: &str) -> bool {
    url.starts_with(PAGE) || url.starts_with(OLD_PAGE)
}

// What follows each link's `#v1.`, in the text's order.
fn link_payloads(text: &str) -> impl Iterator<Item = &str> {
    text.match_indices(VERSION).filter(|(at, _)| [PAGE, OLD_PAGE].iter().any(|page| text[..*at].ends_with(page))).map(|(at, _)| &text[at + VERSION.len()..])
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub name: String,
    pub size: u64,
    pub mime: String,
    // The swarm's name: SHA-256 over the encrypted pieces' hashes (crypt::root).
    #[serde(with = "b64")]
    pub root: [u8; 32],
    #[serde(with = "b64")]
    pub key: [u8; 32],
    pub sender_id: String,
    // The sender's iroh endpoint key: where a downloader dials first, and, since Discord vouches for who posted the
    // link, the only peer whose user id is proven. Any other peer's is its own claim.
    #[serde(with = "b64")]
    pub sender_node: [u8; 32],
    // Videos only: enough to draw the card's shape before any piece arrives.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video: Option<VideoShape>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct VideoShape {
    pub secs: f64,
    pub width: u32,
    pub height: u32,
}

impl Manifest {
    pub fn link(&self) -> String {
        let json = serde_json::to_vec(self).expect("a manifest always serializes");
        format!("{PAGE}{VERSION}{}", URL_SAFE_NO_PAD.encode(json))
    }

    /// Every manifest linked in a message's text, in order.
    pub fn find_all(text: &str) -> Vec<Manifest> {
        link_payloads(text).filter_map(parse).collect()
    }
}

// The base64url run at the start of `rest`, decoded.
fn parse(rest: &str) -> Option<Manifest> {
    let end = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_')).unwrap_or(rest.len());
    let json = URL_SAFE_NO_PAD.decode(&rest[..end]).ok()?;
    serde_json::from_slice(&json).ok()
}

mod b64 {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    pub fn serialize<S: Serializer>(bytes: &[u8; 32], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&URL_SAFE_NO_PAD.encode(bytes))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<[u8; 32], D::Error> {
        let text = String::deserialize(d)?;
        URL_SAFE_NO_PAD.decode(text).map_err(D::Error::custom)?.try_into().map_err(|_| D::Error::custom("expected 32 bytes"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Manifest {
        Manifest {
            name: "skate day (final).mp4".into(),
            size: 2_400_000_000,
            mime: "video/mp4".into(),
            root: [7; 32],
            key: [9; 32],
            sender_id: "80351110224678912".into(),
            sender_node: [1; 32],
            video: Some(VideoShape { secs: 372.5, width: 1920, height: 1080 }),
        }
    }

    #[test]
    fn a_link_reads_back_from_a_message() {
        let m = sample();
        let text = format!("**skate day (final).mp4** (2.4 GB), shared with Waffle P2P: {}\nlook!", m.link());
        assert_eq!(Manifest::find_all(&text), vec![m]);
    }

    #[test]
    fn links_from_the_old_address_still_open_in_order() {
        let (first, second) = (sample(), Manifest { name: "second.mp4".into(), ..sample() });
        let old = first.link().replace(PAGE, OLD_PAGE);
        assert!(old.starts_with("https://waffle.frsty.dev/p2p#v1."), "{old}");
        let text = format!("{old} then {}", second.link());
        assert!(has_link(&old) && is_link_page(&old));
        assert_eq!(Manifest::find_all(&text), vec![first, second]);
    }

    #[test]
    fn the_link_fits_a_message_with_room_to_spare() {
        assert!(sample().link().len() < 500, "{}", sample().link().len());
    }

    #[test]
    fn a_broken_or_foreign_link_is_ignored() {
        assert!(Manifest::find_all("https://trywaffle.dev/p2p#v1.not-json").is_empty());
        assert!(Manifest::find_all("https://example.com/p2p#v1.e30").is_empty());
        let cut = &sample().link()[..60];
        assert!(Manifest::find_all(cut).is_empty());
    }
}
