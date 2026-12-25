// Acting on a message and its media: the confirms, the viewer's zoom and menu, what a right-click was on, where a
// forward can't go, and covered or broken pictures.
use super::*;
use crate::message_menu::{MenuTarget, MessageAction};

pub(super) fn media_menu_scenes(waffle: &mut Waffle, scene: &str, window: &mut Window, cx: &mut Context<Waffle>) {
    match scene {
        // Deleting Wren's picture message, or pinning it: the message is drawn in the dialog.
        "message-delete-confirm" | "message-pin-confirm" => {
            let action = if scene == "message-pin-confirm" { MessageAction::Pin } else { MessageAction::Delete };
            if let Some(message) = with_media(waffle, vec![demo_item(0)]) {
                waffle.run_message_action(action, &message, false, window, cx);
            }
        }
        // The viewer over #general at 2.5 times, or with its More menu open.
        "viewer-zoomed" | "viewer-menu" => {
            let Some(message) = with_media(waffle, vec![demo_item(0), demo_item(3)]) else { return };
            waffle.open_viewer(&demo_item(0).url, Some(&message), window, cx);
            if scene == "viewer-menu" {
                waffle.open_viewer_menu(demo_at(900., 60.), true, cx);
                return;
            }
            // Zooming reads the picture's place on screen, so it waits for the first draw.
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(std::time::Duration::from_millis(800)).await;
                this.update_in(cx, |this, window, cx| this.zoom_viewer(window, cx)).ok();
            })
            .detach(); // lint-allow(detached-task): one-shot fixture step; ends after one timer and update, or when the view is gone
        }
        // Two words selected in Wren's message, over a server with two keyword rules: the Filter submenu open.
        "message-menu-filter" => {
            let Some(message) = waffle.feed_message("general", "102") else { return };
            waffle.open_message_menu(message, demo_at(560., 120.), cx);
            let rule = |id: &str, name: &str, kinds: &[u8]| serde_json::json!({ "id": id, "name": name, "trigger_type": 1, "trigger_metadata": {}, "actions": kinds.iter().map(|k| serde_json::json!({ "type": k })).collect::<Vec<_>>() });
            waffle.menu_under.text = "free nitro".into();
            waffle.menu_under.rules = crate::message_menu::Rules::Ready(vec![rule("1", "Scams", &[1, 2]), rule("2", "Block Words 2", &[1, 3])]);
            waffle.open_submenu_named("Filter (2 Words)", cx);
        }
        "message-menu-link" => {
            let Some(message) = waffle.feed_message("general", "102") else { return };
            demo_app_menu(waffle);
            waffle.open_message_menu_on(message, Some(MenuTarget::Link("https://example.com/patch-notes".into())), demo_at(560., 120.), cx);
        }
        // Four pictures: one Discord flagged and covered until clicked, one blocked, one whose file is gone, one plain.
        "sensitive-media" => {
            waffle.account_settings.sensitive.sexual.guilds = 2;
            waffle.account_settings.sensitive.graphic.guilds = 3;
            let flagged = |n: usize, sensitive: u64| Media { sensitive, ..demo_item(n) };
            let broken = Media { url: "https://cdn.discordapp.com/attachments/demo/99/gone.png".into(), ..demo_item(4) };
            with_media_on(waffle, None, vec![flagged(0, 1 << 4), flagged(2, 1 << 6), broken, demo_item(6)]);
        }
        _ => {}
    }
}

// One app with two commands for messages, so the menu has its Apps entry.
fn demo_app_menu(waffle: &mut Waffle) {
    let command = |id: &str, name: &str| serde_json::json!({ "id": id, "application_id": "900002", "version": "1", "type": 3, "name": name, "description": "" });
    let index = serde_json::json!({ "applications": [{ "id": "900002", "name": "Quizzy" }], "application_commands": [command("1", "Make a quiz from this"), command("2", "Report to Quizzy")] });
    waffle.command_picker.set_index("1", crate::app_commands::parse_index(&index));
}

// Gives message 102 these items, served without the network, and returns it.
fn with_media(waffle: &mut Waffle, media: Vec<Media>) -> Option<Message> {
    with_media_on(waffle, Some("102"), media)
}

// The same for any message; without one, the newest someone wrote, which the feed opens on.
fn with_media_on(waffle: &mut Waffle, id: Option<&str>, media: Vec<Media>) -> Option<Message> {
    let _ = crate::discord::DEMO_MEDIA.set(demo_media);
    let feed = waffle.feeds.get_mut("general")?;
    let mut messages = feed.messages.as_ref().clone();
    let at = id.map_or(messages.iter().rposition(|m| !m.content.is_empty()), |id| messages.iter().position(|m| m.id == id))?;
    let message = &mut messages[at];
    message.media = media;
    let changed = message.clone();
    feed.messages = std::sync::Arc::new(messages);
    let count = feed.messages.len();
    waffle.list.reset(count);
    Some(changed)
}
