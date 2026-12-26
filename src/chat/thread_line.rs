// The last thing said in a thread, beside the count on its card. A thread nobody has opened is asked for its newest
// message once, when its card is first drawn; what arrives after that keeps it current.
use super::*;
use crate::{
    discord::{Method, parse_message},
    part::Column,
};

// The newest message of each thread whose card was drawn; `None` while it's asked for, or when there is none.
#[derive(Default)]
pub(crate) struct ThreadLines(
    HashMap<String, Option<Message>>, // lint-allow(unbounded-growth): one message per thread whose card was drawn
    // Those Discord had no message for, though people have talked there.
    std::collections::HashSet<String>, // lint-allow(unbounded-growth): one id per thread whose card was drawn
);

// What a card says: "Wren: see you at six", and when it was sent.
#[derive(Clone)]
pub(super) struct Said {
    words: String,
    at: String,
    // Who said it.
    face: Option<String>,
}

const QUIET: &str = "There are no recent messages in this thread.";

impl ThreadLines {
    #[cfg(debug_assertions)]
    pub(crate) fn set(&mut self, thread_id: &str, message: Message) {
        self.0.insert(thread_id.to_owned(), Some(message));
    }

    #[cfg(debug_assertions)]
    pub(crate) fn set_quiet(&mut self, thread_id: &str) {
        self.0.insert(thread_id.to_owned(), None);
        self.1.insert(thread_id.to_owned());
    }
}

impl Waffle {
    // A message arrived in a thread whose card is known.
    pub(crate) fn note_thread_line(&mut self, message: &Message, cx: &mut Context<Self>) {
        match self.thread_lines.0.get_mut(&message.channel_id) {
            Some(last) => {
                *last = Some(message.clone());
                self.thread_lines.1.remove(&message.channel_id);
            }
            // An open thread's own feed says it.
            None if self.feeds.contains_key(&message.channel_id) => {}
            None => return,
        }
        self.redraw_thread_card(&message.channel_id, cx);
    }

    pub(crate) fn thread_line_deleted(&mut self, channel_id: &str, message_id: &str, cx: &mut Context<Self>) {
        let loaded = self.feeds.contains_key(channel_id);
        // Forgotten, its card asks for the one before it.
        if self.thread_lines.0.get(channel_id).is_some_and(|m| m.as_ref().is_some_and(|m| m.id == message_id)) {
            self.thread_lines.0.remove(channel_id);
        } else if !loaded {
            return;
        }
        self.redraw_thread_card(channel_id, cx);
    }

    // Only when the channel the thread hangs in is the one open.
    fn redraw_thread_card(&mut self, thread_id: &str, cx: &mut Context<Self>) {
        let parent = self.guild().and_then(|g| g.threads.iter().find(|t| t.id == thread_id)).and_then(|t| t.parent_id.as_ref());
        if parent.is_some() && parent == self.channel.as_ref().map(|c| &c.id) {
            self.redraw(Column::Main, cx);
        }
    }

    // The newest message of each thread `messages` started, for those known or already asked for.
    pub(super) fn thread_lasts(&self, messages: &[Message]) -> Vec<(String, Option<Message>)> {
        let last = |id: &String| {
            let loaded = self.feeds.get(id).filter(|f| f.loaded && !f.has_newer).and_then(|f| f.messages.last());
            loaded.cloned().map(Some).or_else(|| self.thread_lines.0.get(id).cloned())
        };
        messages.iter().filter_map(|m| m.thread.as_ref()).filter_map(|t| Some((t.id.clone(), last(&t.id)?))).collect()
    }

    // What a card says of a thread `last` was said in, or of one with nothing to show.
    pub(super) fn thread_line(&self, thread_id: &str, last: Option<&Message>, look: &wire::Lookup) -> Option<Said> {
        let quiet = || self.thread_lines.1.contains(thread_id).then(|| Said { words: QUIET.to_owned(), at: String::new(), face: None });
        last.map(|last| self.thread_said(last, look)).or_else(quiet)
    }

    fn thread_said(&self, last: &Message, look: &wire::Lookup) -> Said {
        let name = look.names.get(&last.author.id).unwrap_or(&last.author.name);
        let words = match self.hidden_author(&last.author.id) {
            Some(Hidden::Blocked) => "Blocked message".to_owned(),
            Some(Hidden::Ignored) => "Ignored message".to_owned(),
            None if !last.content.is_empty() => format!("{name}: {}", plain(&outside_code(&last.content, |text| wire::prose(text, look)))),
            None if !last.stickers.is_empty() => format!("{name} sent a sticker"),
            None if !last.media.is_empty() || !last.files.is_empty() => format!("{name} sent an attachment"),
            None => format!("{name} sent a message"),
        };
        let face = self.hidden_author(&last.author.id).is_none().then(|| last.author.avatar.clone());
        Said { words, at: last.timestamp.clone(), face }
    }

    fn ask_thread_line(&mut self, thread_id: String, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        if self.thread_lines.0.contains_key(&thread_id) {
            return;
        }
        self.thread_lines.0.insert(thread_id.clone(), None);
        cx.spawn(async move |this, cx| {
            // A refusal leaves the count alone on the card.
            let Ok((200, page)) = client.call_raw(Method::GET, format!("/channels/{thread_id}/messages?limit=1"), None).await else { return };
            let last = page.get(0).and_then(parse_message);
            this.update(cx, |this, cx| {
                let Some(last) = last else {
                    this.thread_lines.1.insert(thread_id);
                    return this.redraw(Column::Main, cx);
                };
                // One that arrived meanwhile is newer.
                let line = this.thread_lines.0.entry(thread_id).or_default();
                if line.is_none() {
                    *line = Some(last);
                    this.redraw(Column::Main, cx);
                }
            })
            .ok();
        })
        // lint-allow(detached-task): one request, then it ends; holds only a WeakEntity
        .detach();
    }
}

// Called as a message with a thread is drawn.
pub(super) fn ask(thread: &Channel, ctx: &RowContext, cx: &mut App) {
    if thread.thread.as_ref().is_none_or(|t| t.message_count == 0) || ctx.thread_lines.contains_key(&thread.id) {
        return;
    }
    let (this, id) = (ctx.this.clone(), thread.id.clone());
    cx.defer(move |cx| _ = this.update(cx, |this, cx| this.ask_thread_line(id, cx)));
}

// Muted, and cut to what room the count leaves.
pub(super) fn line(thread: &Channel, ctx: &RowContext, cx: &App) -> Option<AnyElement> {
    let said = ctx.thread_lines.get(&thread.id)?.as_ref()?;
    let when = chrono::DateTime::parse_from_rfc3339(&said.at).ok().map(|t| relative(chrono::Utc::now() - t.with_timezone(&chrono::Utc)));
    let row = ui::row().gap_1().text_size(ui::TEXT_SM).font_weight(FontWeight::NORMAL).text_color(palette::muted(cx)).children(said.face.clone().map(|url| ui::Avatar::new(url, ui::AVATAR_XS).flex_none())).child(ui::line(said.words.clone()));
    Some(row.children(when.map(|w| div().flex_none().text_color(palette::faint(cx)).child(format!("· {w}")))).into_any_element())
}
