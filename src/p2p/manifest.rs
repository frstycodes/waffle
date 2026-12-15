// The link a Waffle P2P message carries: `https://waffle.frsty.dev/p2p#v1.<base64url JSON>`. The details sit after
// `#`, which browsers never send to a server, so the key never reaches the site or its link preview.
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};

pub const LINK_PREFIX: &str = "https://waffle.frsty.dev/p2p#v1.";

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
        format!("{LINK_PREFIX}{}", URL_SAFE_NO_PAD.encode(json))
    }

    /// Every manifest linked in a message's text, in order.
    pub fn find_all(text: &str) -> Vec<Manifest> {
        text.match_indices(LINK_PREFIX).filter_map(|(at, _)| parse(&text[at + LINK_PREFIX.len()..])).collect()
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
    fn the_link_fits_a_message_with_room_to_spare() {
        assert!(sample().link().len() < 500, "{}", sample().link().len());
    }

    #[test]
    fn a_broken_or_foreign_link_is_ignored() {
        assert!(Manifest::find_all("https://waffle.frsty.dev/p2p#v1.not-json").is_empty());
        assert!(Manifest::find_all("https://example.com/p2p#v1.e30").is_empty());
        let cut = &sample().link()[..60];
        assert!(Manifest::find_all(cut).is_empty());
    }
}
