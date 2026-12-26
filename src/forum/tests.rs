use serde_json::json;

use super::*;
use crate::discord::parse_channel;

fn post(id: &str, last: &str, tags: &[&str], pinned: bool, archived: bool) -> Channel {
    let c = json!({ "id": id, "type": 11, "name": format!("post {id}"), "parent_id": "f", "last_message_id": last, "applied_tags": tags, "flags": (if pinned { 2 } else { 0 }), "thread_metadata": { "archived": archived } });
    parse_channel(&c, "g").expect("valid thread")
}

fn ids(posts: &[Channel]) -> Vec<&str> {
    posts.iter().map(|p| p.id.as_str()).collect()
}

const LIST: ForumView = ForumView { by_creation: false, gallery: false, match_all: false };

#[test]
fn pinned_first_then_activity_then_older_posts() {
    let posts = vec![post("1", "50", &[], false, false), post("2", "20", &[], true, false), post("3", "90", &[], false, true), post("4", "60", &[], false, false)];
    let listing = arrange(posts.clone(), &[], LIST, &[], "", &HashMap::new());
    assert_eq!(ids(&listing.active), ["2", "4", "1"]);
    assert_eq!(ids(&listing.older), ["3"]);
    let by_date = arrange(posts, &[], ForumView { by_creation: true, ..LIST }, &[], "", &HashMap::new());
    assert_eq!(ids(&by_date.active), ["2", "4", "1"]);
}

#[test]
fn tag_matching_some_and_all() {
    let posts = vec![post("1", "1", &["a"], false, false), post("2", "2", &["a", "b"], false, false), post("3", "3", &[], false, false)];
    let filter = ["a".to_owned(), "b".to_owned()];
    assert_eq!(ids(&arrange(posts.clone(), &[], LIST, &filter, "", &HashMap::new()).active), ["2", "1"]);
    assert_eq!(ids(&arrange(posts, &[], ForumView { match_all: true, ..LIST }, &filter, "", &HashMap::new()).active), ["2"]);
}

#[test]
fn text_search_matches_previews_adds_server_hits_and_drops_older() {
    let posts = vec![post("1", "1", &[], false, false), post("2", "2", &[], false, true)];
    let mut previews = HashMap::new();
    previews.insert("2".to_owned(), Message { content: "The Minimap pings".into(), ..Default::default() });
    let server = [post("9", "9", &[], false, false)];
    let listing = arrange(posts, &server, LIST, &[], "minimap", &previews);
    assert_eq!(ids(&listing.active), ["9", "2"]);
    assert!(listing.older.is_empty());
}

#[test]
fn hits_are_case_insensitive_and_merged() {
    assert_eq!(hits("Minimap on the MAP", &words("map mini")), vec![0..4, 4..7, 15..18]);
    assert_eq!(hits("İmapẞ", &words("map")), vec![2..5]);
    assert_eq!(hits("ẞ map", &words("map")), vec![4..7]);
}

#[test]
fn gallery_columns_follow_discords_formula() {
    assert_eq!(gallery_columns(300.), 1);
    assert_eq!(gallery_columns(848.), 2);
    assert_eq!(gallery_columns(1400.), 3);
}

#[test]
fn post_errors_in_discords_order() {
    assert_eq!(post_error("", false, true), Some("A title is required"));
    assert_eq!(post_error("t", false, true), Some("A message is required"));
    assert_eq!(post_error("t", true, true), Some("A tag is required to create a post in this channel"));
    assert_eq!(post_error("t", true, false), None);
}

#[test]
fn unread_count_caps_at_25_and_falls_back_to_1() {
    assert_eq!(new_count_label(Some(3)), "3");
    assert_eq!(new_count_label(Some(25)), "25+");
    assert_eq!(new_count_label(Some(140)), "25+");
    assert_eq!(new_count_label(Some(0)), "1+");
    assert_eq!(new_count_label(None), "1+");
}

#[test]
fn mosaic_layout_by_picture_count() {
    assert_eq!(Mosaic::of(0), None);
    assert_eq!(Mosaic::of(1), Some(Mosaic::One));
    assert_eq!(Mosaic::of(2), Some(Mosaic::Pair));
    assert_eq!(Mosaic::of(3), Some(Mosaic::OneTwo));
    assert_eq!(Mosaic::of(4), Some(Mosaic::Grid));
    let first = Message { media: (0..6).map(|i| crate::discord::Media { url: format!("{i}.png"), width: 1., height: 1., kind: MediaKind::Image, ..Default::default() }).collect(), ..Default::default() };
    let tiles = post_media(&first, |m| m.url == "1.png");
    assert_eq!(tiles.len(), MOSAIC_MAX);
    assert_eq!(tiles.iter().map(|t| t.covered).collect::<Vec<_>>(), [false, true, false, false]);
}

#[test]
fn post_body_names_each_file_by_index() {
    let file = |name: &str| crate::discord::Upload { path: name.into(), name: name.into(), size: 1, description: None, spoiler: false, sent: Default::default() };
    let alt = crate::discord::Upload { description: Some("The map".into()), spoiler: true, ..file("b.png") };
    let body = post_body("t", "", &[], &[file("a.png"), alt], None, 4320);
    assert_eq!(body["message"]["attachments"], json!([{ "id": "0", "filename": "a.png" }, { "id": "1", "filename": "b.png", "description": "The map", "is_spoiler": true }]));
    assert!(post_body("t", "m", &[], &[], None, 4320)["message"].get("attachments").is_none());
    assert_eq!(post_body("t", "", &[], &[], Some("7"), 4320)["message"]["sticker_ids"], json!(["7"]));
}

#[test]
fn search_path_carries_tags_and_matching() {
    let key = SearchKey { query: "ult range".into(), tags: vec!["1".into(), "2".into()], match_all: true };
    assert_eq!(search_path("f", &key), "/channels/f/threads/search?name=ult+range&tag=1%2C2&tag_setting=match_all");
}

#[test]
fn archived_posts_are_asked_for_by_tag() {
    let key = ArchiveKey { tags: vec!["1".into(), "2".into()], match_all: true };
    assert!(archive_path("f", &key, 25).ends_with("&tag=1%2C2&tag_setting=match_all&offset=25"));
    assert!(!archive_path("f", &ArchiveKey::default(), 0).contains("&tag="));
}

#[test]
fn only_changed_rows_are_measured_again() {
    use super::feed::changed;
    assert_eq!(changed(&[1, 2, 3], &[1, 2, 3]), None);
    assert_eq!(changed(&[1, 2, 3], &[1, 9, 3]), Some((1..2, 1)));
    assert_eq!(changed(&[1, 2], &[1, 2, 3, 4]), Some((2..2, 2)));
    assert_eq!(changed(&[1, 1, 1], &[1, 1]), Some((2..3, 0)));
    assert_eq!(changed(&[], &[5]), Some((0..0, 1)));
}

#[test]
fn a_gallerys_rows_break_at_older_posts() {
    let mut listing = arrange(vec![post("1", "1", &[], false, false), post("2", "2", &[], false, false), post("3", "3", &[], false, false), post("4", "4", &[], false, true)], &[], LIST, &[], "", &HashMap::new());
    let sizes: Vec<usize> = super::feed::post_rows(&mut listing, 2).iter().map(|r| if let super::feed::PostRow::Cards(posts) = r { posts.len() } else { 0 }).collect();
    assert_eq!(sizes, [2, 1, 0, 1]);
}

#[test]
fn super_reactions_count_toward_the_lead() {
    let forum = post("f", "f", &[], false, false);
    let react = |name: &str, count, burst_count| Reaction { emoji: Emoji::unicode(name), count, me: false, burst_count };
    let first = Message { reactions: vec![react("a", 3, 0), react("b", 1, 4), react("c", 5, 0)], ..Default::default() };
    assert_eq!(top_reaction(&first, &forum).map(|(e, _)| e.name), Some("b".to_owned()));
}

#[test]
fn moderated_tags_are_offered_to_moderators_only() {
    let tag = |id: &str, name: &str, moderated| ForumTag { id: id.into(), name: name.into(), moderated, ..Default::default() };
    let tags = [tag("1", "Bug", false), tag("2", "Big fix", true)];
    assert_eq!(tag_matches(&tags, "b", false).len(), 1);
    assert_eq!(tag_matches(&tags, " FIX", true).iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["2"]);
}
