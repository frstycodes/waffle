// Taking one attachment off your own message, and what a refused reaction says.
use gpui_kit::{BackgroundExecutor, Context};
use serde_json::{Value, json};

use super::request::{Refused, unarchived};
use crate::{
    Waffle,
    discord::{Client, Emoji, Message, Method},
};

// Whether the message still has something to show without one of its attachments; Discord refuses an empty one.
pub(crate) fn can_lose_attachment(message: &Message) -> bool {
    !message.content.is_empty() || message.media_files.len() + message.files.len() > 1
}

impl Waffle {
    pub(crate) fn remove_attachment(&mut self, message: &Message, id: &str, quick: bool, cx: &mut Context<Self>) {
        let body = json!({ "attachments": kept(message, id) });
        let (channel_id, path) = (message.channel_id.clone(), format!("/channels/{}/messages/{}", message.channel_id, message.id));
        // Not shown before Discord agrees, as with embeds: its MESSAGE_UPDATE takes the attachment away.
        let send = move |this: &mut Waffle, cx: &mut Context<Waffle>| this.rest_in_thread(&channel_id, Method::PATCH, path.clone(), Some(body.clone()), cx);
        if quick {
            return send(self, cx);
        }
        self.confirm("Remove Attachment", "This will remove this attachment from this message permanently.", "Remove Attachment", move |this, _, cx| send(this, cx), cx);
    }

    pub(crate) fn reaction_refused(&mut self, refused: &Refused, cx: &mut Context<Self>) {
        match refused.code {
            Some(30010) => self.notice("We appreciate the enthusiasm, but...", "Your reaction was not added because there are too many reactions on this message.", "Okay", cx),
            _ => self.show_failure(reaction_failure(refused), cx),
        }
    }
}

fn kept(message: &Message, id: &str) -> Vec<Value> {
    message.media.iter().filter_map(|m| m.id.as_deref()).chain(message.files.iter().map(|f| f.id.as_str())).filter(|kept| *kept != id).map(|id| json!({ "id": id })).collect()
}

fn reaction_failure(refused: &Refused) -> String {
    match refused.code {
        // Someone who blocked you wrote the message.
        Some(90001) => "You can't react to this message.".into(),
        Some(50083) => "You cannot add or remove reactions in archived threads.".into(),
        _ => refused.text.clone(),
    }
}

// Your own reaction, on or off. An archived thread is brought back first.
pub(crate) async fn react(client: &Client, unarchive: Option<(String, Value)>, (channel_id, message_id): (&str, &str), emoji: &Emoji, add: bool, timer: &BackgroundExecutor) -> Result<(), Refused> {
    let method = if add { Method::PUT } else { Method::DELETE };
    unarchived(client, unarchive, method, format!("/channels/{channel_id}/messages/{message_id}/reactions/{}/@me", emoji.path()), None, timer).await.map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discord::{File, Media};

    #[test]
    fn removing_one_attachment_keeps_the_rest() {
        let media = |id: &str| Media { id: Some(id.into()), ..Default::default() };
        let file = |id: &str| File { id: id.into(), ..Default::default() };
        let message = Message { media: vec![media("1"), media("2")], media_files: vec![file("1"), file("2")], files: vec![file("3")], ..Default::default() };
        assert_eq!(kept(&message, "2"), [json!({ "id": "1" }), json!({ "id": "3" })]);
        assert!(can_lose_attachment(&message));
        let alone = Message { media: vec![media("1")], media_files: vec![file("1")], ..Default::default() };
        assert!(!can_lose_attachment(&alone));
        assert!(can_lose_attachment(&Message { content: "hi".into(), ..alone }));
    }
}
