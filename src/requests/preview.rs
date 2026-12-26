// What a message request says before you open it: its last message, shown in the row while the pointer is over it.
use std::collections::HashMap;

use gpui_kit::{AnyElement, Context, IntoElement, SharedString, div, prelude::*};

use super::mutual_servers;
use crate::{
    Waffle,
    discord::{Channel, Client, Message, Method, Relation, parse_message},
    palette,
    part::Column,
    profile::profile_key,
    ui::{self},
};

// Channels Discord answers for in one call.
const PER_CALL: usize = 25;
const FACES: usize = 3;

pub(crate) enum Preview {
    Loading,
    Failed,
    // None: the last message is gone.
    Ready(Option<Box<Message>>),
}

/// Each request's last message, by channel.
// lint-allow(unbounded-growth): one per request waiting on an answer, a few dozen at most
#[derive(Default)]
pub(crate) struct Previews(HashMap<String, Preview>);

async fn fetch(client: &Client, ids: &[String]) -> Result<HashMap<String, Message>, String> {
    let query: Vec<String> = ids.iter().map(|id| format!("channel_ids={id}")).collect();
    let body = client.call(Method::GET, format!("/users/@me/message-requests/supplemental-data?{}", query.join("&")), None).await?;
    Ok(body.as_array().into_iter().flatten().filter_map(|r| Some((r["channel_id"].as_str()?.to_owned(), parse_message(&r["message_preview"])?))).collect())
}

fn text_of(message: &Message) -> String {
    let text = message.content.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() { "Attachment".to_owned() } else { text }
}

impl Waffle {
    /// Asks for the previews not asked for yet, or that failed.
    pub(super) fn fetch_request_previews(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        let previews = &mut self.request_previews.0;
        previews.retain(|id, _| self.dm_requests.iter().any(|d| &d.id == id));
        let wanted: Vec<String> = self.dm_requests.iter().map(|d| d.id.clone()).filter(|id| !matches!(previews.get(id), Some(Preview::Loading | Preview::Ready(_)))).collect();
        for id in &wanted {
            previews.insert(id.clone(), Preview::Loading);
        }
        if wanted.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            for ids in wanted.chunks(PER_CALL) {
                let mut found = fetch(&client, ids).await;
                let kept = this.update(cx, |this, cx| {
                    for id in ids {
                        let preview = match &mut found {
                            Ok(found) => Preview::Ready(found.remove(id).map(Box::new)),
                            Err(_) => Preview::Failed,
                        };
                        this.request_previews.0.insert(id.clone(), preview);
                    }
                    this.redraw(Column::Main, cx);
                });
                if kept.is_err() {
                    return;
                }
            }
        })
        .detach(); // lint-allow(detached-task): ends after its last batch, and holds only a WeakEntity
    }

    // The servers you share and how many; the last message takes its place while the row is hovered.
    pub(super) fn request_line(&self, dm: &Channel, group: SharedString, cx: &mut Context<Self>) -> AnyElement {
        let profile = dm.recipient.as_ref().and_then(|u| self.profiles.peek(&profile_key(&u.id, None)));
        let known = profile.as_ref().map(|p| {
            // lint-allow(render-scan): up to three servers by id, for the rows on screen
            let faces = p.mutual_guilds.iter().filter_map(|m| self.guilds.iter().find(|g| g.id == m.id)).take(FACES).map(|g| ui::server_tile(g.icon.as_deref(), &g.name, f32::from(ui::ICON_MD), cx));
            let username = Some(crate::streamer_mode::username(&p.username).into_owned()).filter(|u| !u.is_empty());
            let words = [username, Some(mutual_servers(p.mutual_server_count))].into_iter().flatten().collect::<Vec<_>>().join(" · ");
            ui::row().gap_1().children(faces).child(ui::line(words))
        });
        let preview = self.request_preview_text(dm);
        let line = ui::row().relative().w_full();
        match preview {
            None => line.children(known).into_any_element(),
            Some(text) => line
                .child(div().min_w_0().children(known).group_hover(group.clone(), |s| s.opacity(0.)))
                .child(div().absolute().inset_0().opacity(0.).group_hover(group, |s| s.opacity(1.)).child(ui::line(text).text_color(palette::text(cx))))
                .into_any_element(),
        }
    }

    fn request_preview_text(&self, dm: &Channel) -> Option<String> {
        let from = dm.recipient.as_ref().map(|u| u.id.as_str()).unwrap_or_default();
        preview_text(self.request_previews.0.get(&dm.id)?, self.relation(from) == Some(Relation::Blocked), self.ignored.contains(from))
    }

    // The first says `text`, the second's message is gone, the third couldn't be read.
    #[cfg(debug_assertions)]
    pub(crate) fn demo_request_previews(&mut self, text: &str) {
        let said = Message { content: text.to_owned(), ..Default::default() };
        let previews = [Preview::Ready(Some(Box::new(said))), Preview::Ready(None), Preview::Failed];
        self.request_previews = Previews(self.dm_requests.iter().map(|d| d.id.clone()).zip(previews).collect());
    }
}

// Discord's words for a preview it holds back or couldn't get; None while it's on its way.
fn preview_text(preview: &Preview, blocked: bool, ignored: bool) -> Option<String> {
    Some(match preview {
        Preview::Loading => return None,
        Preview::Failed => "Error loading message preview.".to_owned(),
        Preview::Ready(_) if blocked => "Message is from a blocked user.".to_owned(),
        Preview::Ready(_) if ignored => "Message is from an ignored user.".to_owned(),
        Preview::Ready(None) => "The last message was deleted.".to_owned(),
        Preview::Ready(Some(message)) => text_of(message),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_preview_says_why_it_has_nothing_to_show() {
        let said = |content: &str| Preview::Ready(Some(Box::new(Message { content: content.into(), ..Default::default() })));
        assert_eq!(preview_text(&Preview::Loading, false, false), None);
        assert_eq!(preview_text(&Preview::Failed, true, false).as_deref(), Some("Error loading message preview."));
        assert_eq!(preview_text(&said("hi"), true, true).as_deref(), Some("Message is from a blocked user."));
        assert_eq!(preview_text(&said("hi"), false, true).as_deref(), Some("Message is from an ignored user."));
        assert_eq!(preview_text(&Preview::Ready(None), false, false).as_deref(), Some("The last message was deleted."));
        assert_eq!(preview_text(&said("hi\n  there"), false, false).as_deref(), Some("hi there"));
        assert_eq!(preview_text(&said(""), false, false).as_deref(), Some("Attachment"));
    }
}
