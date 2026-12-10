// Your rootlist, the ordered list behind Your Library's playlists and folders, changed as Spotify's web player
// changes it: playlist4 ops posted to spclient. A folder is a pair of markers around its playlists.
use librespot_core::Session;
use librespot_protocol::playlist4_external::{
    Add, ChangeInfo, Delta, Item, ItemAttributes, ItemAttributesPartialState, ListChanges, Mov, Op, Rem, SelectedListContent, SourceInfo, UpdateItemAttributes, op::Kind, source_info::Client,
};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use protobuf::Message as _;
use reqwest::Method;

// Where new entries go: the top of your library, or the top of one folder (by its hash).
#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    Top,
    Folder(String),
}

// A folder's hash from its uri, `spotify:user:{u}:folder:{hash}`.
pub fn folder_hash(uri: &str) -> Option<&str> {
    uri.split_once(":folder:").map(|(_, hash)| hash)
}

pub fn folder_uri(session: &Session, hash: &str) -> String {
    format!("spotify:user:{}:folder:{hash}", session.username())
}

pub fn folder_markers(hash: &str, name: &str) -> [String; 2] {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let name = utf8_percent_encode(&name, URI_COMPONENT).to_string().replace("%20", "+");
    [format!("spotify:start-group:{hash}:{name}"), format!("spotify:end-group:{hash}")]
}

// What JavaScript's encodeURIComponent leaves as it is.
const URI_COMPONENT: &AsciiSet = &NON_ALPHANUMERIC.remove(b'-').remove(b'_').remove(b'.').remove(b'!').remove(b'~').remove(b'*').remove(b'\'').remove(b'(').remove(b')');

pub async fn read(session: &Session) -> Result<SelectedListContent, String> {
    let path = format!("{}?decorate=revision,attributes", root_path(session));
    let bytes = session.spclient().request(&Method::GET, &path, None, None).await.map_err(|e| format!("GET {path}: {e}"))?;
    SelectedListContent::parse_from_bytes(&bytes).map_err(|e| e.to_string())
}

pub async fn add(session: &Session, uris: &[String], at: &Place) -> Result<(), String> {
    let at_ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|e| e.to_string())?.as_millis();
    let attributes = ItemAttributes { timestamp: i64::try_from(at_ms).ok(), ..ItemAttributes::default() };
    let items = uris.iter().map(|uri| Item { uri: Some(uri.clone()), attributes: Some(attributes.clone()).into(), ..Item::default() }).collect();
    let add = match at {
        Place::Top => Add { add_first: Some(true), items, ..Add::default() },
        Place::Folder(hash) => Add { add_after_item: Some(item(&start_marker(&read(session).await?, hash)?)).into(), items, ..Add::default() },
    };
    send(session, None, vec![Op { kind: Some(Kind::ADD.into()), add: Some(add).into(), ..Op::default() }]).await
}

// Takes playlists (or anything else by uri) out of your library.
pub async fn remove(session: &Session, uris: &[String]) -> Result<(), String> {
    send(session, None, vec![rem_by_key(uris)]).await
}

// Moves entries to the top of a folder, or out of every folder to the top of your library.
pub async fn move_to(session: &Session, uris: &[String], to: &Place) -> Result<(), String> {
    let items = uris.iter().map(|u| item(u)).collect();
    let mov = match to {
        Place::Top => Mov { items, add_first: Some(true), ..Mov::default() },
        Place::Folder(hash) => Mov { items, add_after_item: Some(item(&start_marker(&read(session).await?, hash)?)).into(), ..Mov::default() },
    };
    send(session, None, vec![Op { kind: Some(Kind::MOV.into()), mov: Some(mov).into(), ..Op::default() }]).await
}

// A folder's new name is a new start marker in place of the old one; the hash, and so the uri, stays.
pub async fn rename_folder(session: &Session, hash: &str, name: &str) -> Result<(), String> {
    let old = start_marker(&read(session).await?, hash)?;
    let [new, _] = folder_markers(hash, name);
    let add = Add { add_before_item: Some(item(&old)).into(), items: vec![item(&new)], ..Add::default() };
    send(session, None, vec![Op { kind: Some(Kind::ADD.into()), add: Some(add).into(), ..Op::default() }, rem_by_key(&[old])]).await
}

// Deletes a folder with everything in it, as one range at the revision it was read at.
pub async fn delete_folder(session: &Session, hash: &str) -> Result<(), String> {
    let root = read(session).await?;
    let (from, to) = folder_range(&root, hash).ok_or("no such folder")?;
    let rem = Rem { from_index: Some(from as i32), length: Some((to - from + 1) as i32), ..Rem::default() };
    send(session, root.revision.clone(), vec![Op { kind: Some(Kind::REM.into()), rem: Some(rem).into(), ..Op::default() }]).await
}

// "Add to profile": whether a playlist shows on your public profile.
pub async fn set_published(session: &Session, uri: &str, on: bool) -> Result<(), String> {
    let values = ItemAttributes { public: Some(on), ..ItemAttributes::default() };
    let update = UpdateItemAttributes { item: Some(item(uri)).into(), new_attributes: Some(ItemAttributesPartialState { values: Some(values).into(), ..ItemAttributesPartialState::default() }).into(), ..UpdateItemAttributes::default() };
    send(session, None, vec![Op { kind: Some(Kind::UPDATE_ITEM_ATTRIBUTES.into()), update_item_attributes: Some(update).into(), ..Op::default() }]).await
}

// Indexes of a folder's start and end markers.
fn folder_range(root: &SelectedListContent, hash: &str) -> Option<(usize, usize)> {
    let items = &root.contents.items;
    let start = items.iter().position(|i| i.uri().starts_with(&format!("spotify:start-group:{hash}:")))?;
    let end = items.iter().position(|i| i.uri() == format!("spotify:end-group:{hash}"))?;
    (start < end).then_some((start, end))
}

fn start_marker(root: &SelectedListContent, hash: &str) -> Result<String, String> {
    let (start, _) = folder_range(root, hash).ok_or("no such folder")?;
    Ok(root.contents.items[start].uri().to_owned())
}

fn item(uri: &str) -> Item {
    Item { uri: Some(uri.to_owned()), ..Item::default() }
}

fn rem_by_key(uris: &[String]) -> Op {
    let rem = Rem { items: uris.iter().map(|u| item(u)).collect(), items_as_key: Some(true), ..Rem::default() };
    Op { kind: Some(Kind::REM.into()), rem: Some(rem).into(), ..Op::default() }
}

fn root_path(session: &Session) -> String {
    format!("/playlist/v2/user/{}/rootlist", utf8_percent_encode(&session.username(), URI_COMPONENT))
}

// Ops by index need the revision they were counted at; ops by item don't.
async fn send(session: &Session, base: Option<Vec<u8>>, ops: Vec<Op>) -> Result<(), String> {
    let changes = ListChanges { base_revision: base, deltas: vec![delta(ops)], want_resulting_revisions: Some(false), want_sync_result: Some(false), ..ListChanges::default() };
    post(session, &format!("{}/changes", root_path(session)), &changes).await.map(|_| ())
}

pub fn delta(ops: Vec<Op>) -> Delta {
    let source = SourceInfo { client: Some(Client::WEBPLAYER.into()), ..SourceInfo::default() };
    Delta { ops, info: Some(ChangeInfo { source: Some(source).into(), ..ChangeInfo::default() }).into(), ..Delta::default() }
}

pub async fn post<M: protobuf::MessageFull>(session: &Session, path: &str, body: &M) -> Result<bytes::Bytes, String> {
    session.spclient().request_with_protobuf(&Method::POST, path, None, body).await.map_err(|e| format!("POST {path}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_is_named_as_spotifys_markers_name_it() {
        assert_eq!(folder_markers("ab12", "  Road   trip & co.  "), ["spotify:start-group:ab12:Road+trip+%26+co.".to_owned(), "spotify:end-group:ab12".to_owned()]);
    }

    #[test]
    fn a_folder_spans_its_markers() {
        let mut root = SelectedListContent::default();
        let uris = ["spotify:playlist:a", "spotify:start-group:f1:Mine", "spotify:playlist:b", "spotify:end-group:f1", "spotify:playlist:c"];
        root.contents.mut_or_insert_default().items = uris.iter().map(|u| item(u)).collect();
        assert_eq!(folder_range(&root, "f1"), Some((1, 3)));
        assert_eq!(start_marker(&root, "f1").as_deref(), Ok("spotify:start-group:f1:Mine"));
        assert_eq!(folder_range(&root, "f2"), None);
        assert_eq!(folder_hash("spotify:user:me:folder:f1"), Some("f1"));
    }
}
