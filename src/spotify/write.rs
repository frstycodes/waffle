// The rest of what the item menus change or look up, as Spotify's web player does it: a playlist's name and
// description, who may see it, its invite link, your taste profile and the artists you've banned, pins, radio,
// and a song's credits.
use librespot_core::Session;
use librespot_protocol::playlist4_external::{ListAttributeKind, ListAttributes, ListAttributesPartialState, ListChanges, Op, UpdateListAttributes, op::Kind};
use reqwest::{Method, header::HeaderMap};
use serde_json::{Value, json};

use super::{internal::query_as, rootlist};

const CREDITS: (&str, &str) = ("queryTrackCreditsGroupedModal", "5c109593bca8ea4cb28104e178820ff035418fb4694d34d10c89cc755fe64694");
// One persisted query answers several library mutations; the name says which.
const PIN: (&str, &str) = ("pinLibraryItem", "896ebcb47815681340860d121cb5d494e157e2a78d3950385cd54e0393c67148");
const UNPIN: (&str, &str) = ("unpinLibraryItem", "896ebcb47815681340860d121cb5d494e157e2a78d3950385cd54e0393c67148");
// How long an invite to collaborate stays open: a week, as Spotify's own.
const INVITE_TTL_MS: u64 = 604_800_000;

// The collection sets behind "Exclude from your taste profile" and "Don't play this artist".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Set {
    Taste,
    Banned,
}

impl Set {
    fn name(self) -> &'static str {
        match self {
            Self::Taste => "ignoreinrecs",
            Self::Banned => "artistban",
        }
    }
}

// One credited person: their name, what they did, and their artist page when they have one.
#[derive(Clone, Debug, PartialEq)]
pub struct Credit {
    pub name: String,
    pub role: String,
    pub uri: Option<String>,
}

// What Save does to a playlist's photo: the picture register-image answered with, or none.
#[derive(Clone, Debug, PartialEq)]
pub enum Picture {
    Keep,
    Set(Vec<u8>),
    Drop,
}

// Renames a playlist and sets its description and photo; an empty description clears it.
// Not verified: that clearing LIST_PICTURE is how Spotify's Remove photo takes the photo off.
pub async fn edit_details(session: &Session, uri: &str, name: &str, description: &str, picture: Picture) -> Result<(), String> {
    let id = uri.trim_start_matches("spotify:playlist:");
    let set = match &picture {
        Picture::Set(p) => Some(p.clone()),
        Picture::Keep | Picture::Drop => None,
    };
    let values = ListAttributes { name: Some(name.to_owned()), description: (!description.is_empty()).then(|| description.to_owned()), picture: set, ..ListAttributes::default() };
    let mut no_value = if description.is_empty() { vec![ListAttributeKind::LIST_DESCRIPTION.into()] } else { Vec::new() };
    if picture == Picture::Drop {
        no_value.extend([ListAttributeKind::LIST_PICTURE, ListAttributeKind::LIST_PICTURE_SIZE].map(protobuf::EnumOrUnknown::new));
    }
    let update = UpdateListAttributes { new_attributes: Some(ListAttributesPartialState { values: Some(values).into(), no_value, ..ListAttributesPartialState::default() }).into(), ..UpdateListAttributes::default() };
    let op = Op { kind: Some(Kind::UPDATE_LIST_ATTRIBUTES.into()), update_list_attributes: Some(update).into(), ..Op::default() };
    let changes = ListChanges { deltas: vec![rootlist::delta(vec![op])], want_resulting_revisions: Some(false), want_sync_result: Some(false), ..ListChanges::default() };
    rootlist::post(session, &format!("/playlist/v2/playlist/{id}/changes"), &changes).await.map(|_| ())
}

// Whether only you (and its collaborators) can find a playlist.
pub async fn private(session: &Session, uri: &str) -> Result<bool, String> {
    Ok(permission(session, uri).await?["permissionLevel"] == "BLOCKED")
}

pub async fn set_private(session: &Session, uri: &str, on: bool) -> Result<(), String> {
    let mut base = permission(session, uri).await?;
    base["permissionLevel"] = json!(if on { "BLOCKED" } else { "VIEWER" });
    request(session, Method::POST, &permission_path(uri), Some(&base)).await?;
    // A private playlist can't show on your profile.
    if on { rootlist::set_published(session, uri, false).await } else { Ok(()) }
}

// A week-long link that makes whoever opens it a collaborator.
pub async fn invite_link(session: &Session, uri: &str) -> Result<String, String> {
    let id = uri.trim_start_matches("spotify:playlist:");
    let body = json!({ "permission": { "permissionLevel": "CONTRIBUTOR" }, "ttlMs": INVITE_TTL_MS });
    let grant = request(session, Method::POST, &format!("/playlist-permission/v1/playlist/{id}/permission-grant"), Some(&body)).await?;
    let token = grant["token"].as_str().ok_or("Spotify sent no invite")?;
    Ok(format!("https://open.spotify.com/playlist/{id}?pt={token}"))
}

pub async fn in_set(session: &Session, set: Set, uri: &str) -> Result<bool, String> {
    let body = json!({ "username": session.username(), "set": set.name(), "items": [{ "uri": uri }] });
    Ok(request(session, Method::POST, "/collection/v2/contains", Some(&body)).await?["found"][0] == true)
}

pub async fn set_in(session: &Session, set: Set, uri: &str, on: bool) -> Result<(), String> {
    let item = if on { json!({ "uri": uri }) } else { json!({ "uri": uri, "is_removed": true }) };
    let body = json!({ "username": session.username(), "set": set.name(), "items": [item] });
    request(session, Method::POST, "/collection/v2/write", Some(&body)).await.map(|_| ())
}

// Pins an item to the top of your library; Liked Songs pins by your collection's uri.
pub async fn pin(session: &Session, uri: &str, on: bool) -> Result<(), String> {
    let uri = if uri == super::catalog::LIKED { format!("spotify:user:{}:collection", session.username()) } else { uri.to_owned() };
    query_as(session, if on { PIN } else { UNPIN }, json!({ "pinnableItemUri": uri })).await.map(|_| ())
}

// The radio playlist Spotify makes from a song or an artist.
pub async fn radio(session: &Session, seed: &str) -> Result<String, String> {
    let made = request(session, Method::GET, &format!("/inspiredby-mix/v2/seed_to_playlist/{seed}?response-format=json"), None).await?;
    made["mediaItems"][0]["uri"].as_str().map(str::to_owned).ok_or_else(|| "Spotify made no radio".to_owned())
}

// A song's credits, grouped as Spotify groups them ("Artist", "Composition & Lyrics", …), in its order.
pub async fn credits(session: &Session, track: &str) -> Result<Vec<(String, Vec<Credit>)>, String> {
    let data = query_as(session, CREDITS, json!({ "trackUri": track, "contributorsLimit": 100, "contributorsOffset": 0 })).await?;
    Ok(group_credits(&data["trackUnion"]["creditsTrait"]["contributors"]["items"]))
}

fn group_credits(items: &Value) -> Vec<(String, Vec<Credit>)> {
    let mut groups: Vec<(String, Vec<Credit>)> = Vec::new();
    for c in items.as_array().into_iter().flatten() {
        let (Some(name), Some(group)) = (c["name"].as_str(), c["roleGroup"]["name"].as_str()) else { continue };
        let credit = Credit { name: name.to_owned(), role: c["role"].as_str().unwrap_or_default().to_owned(), uri: c["uri"].as_str().map(str::to_owned) };
        match groups.iter_mut().find(|(g, _)| g == group) {
            Some((_, list)) => list.push(credit),
            None => groups.push((group.to_owned(), vec![credit])),
        }
    }
    groups
}

// The embed code Spotify's Share ▸ Embed offers, at its default size.
pub fn embed_code(uri: &str) -> String {
    let path = uri.trim_start_matches("spotify:").replace(':', "/");
    format!(r#"<iframe style="border-radius:12px" src="https://open.spotify.com/embed/{path}?utm_source=generator" width="100%" height="352" frameBorder="0" allowfullscreen="" allow="autoplay; clipboard-write; encrypted-media; fullscreen; picture-in-picture" loading="lazy"></iframe>"#)
}

async fn permission(session: &Session, uri: &str) -> Result<Value, String> {
    request(session, Method::GET, &permission_path(uri), None).await
}

fn permission_path(uri: &str) -> String {
    format!("/playlist-permission/v1/playlist/{}/permission/base", uri.trim_start_matches("spotify:playlist:"))
}

async fn request(session: &Session, method: Method, path: &str, body: Option<&Value>) -> Result<Value, String> {
    let mut headers = HeaderMap::new();
    headers.insert("accept", "application/json".parse().map_err(|_| "header")?);
    headers.insert("content-type", "application/json".parse().map_err(|_| "header")?);
    let body = body.map(Value::to_string);
    let bytes = session.spclient().request(&method, path, Some(headers), body.as_deref().map(str::as_bytes)).await.map_err(|e| format!("{method} {path}: {e}"))?;
    if bytes.is_empty() {
        return Ok(Value::Null);
    }
    serde_json::from_slice(&bytes).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credits_keep_spotifys_groups_in_order() {
        let items = json!([
            { "name": "Rick Astley", "role": "Main Artist", "roleGroup": { "name": "Artist" }, "uri": "spotify:artist:a" },
            { "name": "Mike Stock", "role": "Composer", "roleGroup": { "name": "Composition & Lyrics" }, "uri": null },
            { "name": "Rick Astley", "role": "Vocals", "roleGroup": { "name": "Artist" }, "uri": "spotify:artist:a" },
        ]);
        let groups = group_credits(&items);
        assert_eq!(groups.iter().map(|(g, l)| (g.as_str(), l.len())).collect::<Vec<_>>(), [("Artist", 2), ("Composition & Lyrics", 1)]);
        assert_eq!(groups[1].1[0].uri, None);
    }
}
