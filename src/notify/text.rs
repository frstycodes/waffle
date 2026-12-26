// What a notification says: the message as you'd read it, or what it holds when it has no words.
use crate::{
    Waffle,
    discord::{Emoji, MediaKind, Message},
};

impl Waffle {
    pub(crate) fn notice_body(&self, message: &Message, cx: &gpui_kit::App) -> String {
        match self.in_spoilers(message) && system_line(message).is_none() {
            true => spoiled(message).to_owned(),
            false => body(message, &|text| self.overlay_text(text, cx)),
        }
    }

    // What was said in a channel marked as holding spoilers stays there.
    pub(super) fn in_spoilers(&self, message: &Message) -> bool {
        let Some(channel) = self.guilds.iter().find_map(|g| g.channel(&message.channel_id)) else { return false };
        let parent = channel.parent_id.as_ref().and_then(|id| self.guilds.iter().find_map(|g| g.channel(id)));
        crate::age_gate::is_spoiler(channel) || parent.is_some_and(crate::age_gate::is_spoiler)
    }

    pub(super) fn reaction_body(&self, message: &Message, emoji: &Emoji, cx: &gpui_kit::App) -> String {
        let emoji = if emoji.id.is_some() { format!(":{}:", emoji.name) } else { emoji.name.clone() };
        reaction(message, &emoji, &|text| self.overlay_text(text, cx))
    }
}

fn body(message: &Message, plain: &dyn Fn(&str) -> String) -> String {
    if let Some(files) = crate::p2p::app::summary(message) {
        return format!("Shared {files}");
    }
    if let Some(line) = system_line(message) {
        return line;
    }
    if let Some(invite) = &message.game_invite {
        return crate::game_invites::invite_line(invite.kind, false, &message.author.name, invite.app_name.as_deref().unwrap_or("a game"));
    }
    if let Some(what) = holds(message) {
        return match what {
            Holds::Sticker(name) => format!("Sent a sticker: {name}"),
            Holds::Forward => "Forwarded a message".to_owned(),
            Holds::Gif => "Sent a GIF".to_owned(),
            Holds::Voice => "Sent a voice message".to_owned(),
            Holds::Image | Holds::Video | Holds::File | Holds::Several(_) => match message.media_files.iter().chain(&message.files).next() {
                Some(file) => format!("Uploaded {}", file.name),
                None => "Sent an attachment".to_owned(),
            },
        };
    }
    if !message.content.is_empty() {
        return plain(&message.content);
    }
    if let Some(poll) = &message.poll {
        return format!("[poll] {}", plain(&poll.question));
    }
    let words = message.embeds.first().map(|e| [e.title.as_deref(), e.description.as_deref()].into_iter().flatten().collect::<Vec<_>>().join(" ")).filter(|text| !text.is_empty());
    words.map_or_else(|| "Sent a message".to_owned(), |text| plain(&text))
}

fn spoiled(message: &Message) -> &'static str {
    match holds(message) {
        Some(Holds::Image) => "Sent an image in a spoiler channel",
        Some(Holds::Gif) => "Sent a GIF in a spoiler channel",
        Some(Holds::Video) => "Sent a video in a spoiler channel",
        Some(Holds::File | Holds::Several(_)) => "Sent a message with attachments in a spoiler channel",
        _ if !message.media_files.is_empty() || !message.files.is_empty() => "Sent a message with attachments in a spoiler channel",
        _ => "Sent a message in a spoiler channel",
    }
}

fn reaction(message: &Message, emoji: &str, plain: &dyn Fn(&str) -> String) -> String {
    let what = match holds(message) {
        Some(Holds::Sticker(_)) => "sticker".to_owned(),
        Some(Holds::Forward) => "forwarded message".to_owned(),
        Some(Holds::Image) => "image".to_owned(),
        Some(Holds::Video) => "video".to_owned(),
        Some(Holds::Gif) => "GIF".to_owned(),
        Some(Holds::Voice) => "voice message".to_owned(),
        Some(Holds::File) => "file".to_owned(),
        Some(Holds::Several(n)) => format!("{n} attachments"),
        None => return format!("Reacted {emoji} to you: {}", body(message, plain)),
    };
    format!("Reacted {emoji} to your {what}")
}

enum Holds<'a> {
    Sticker(&'a str),
    Forward,
    Image,
    Video,
    Gif,
    Voice,
    File,
    Several(usize),
}

// The one thing a message without words of its own is.
fn holds(message: &Message) -> Option<Holds<'_>> {
    let link_only = |url: &str| !url.contains(char::is_whitespace) && url.starts_with("https://");
    if let [media] = message.media.as_slice()
        && matches!(media.kind, MediaKind::Gif { .. })
        && (message.content.is_empty() || link_only(&message.content))
    {
        return Some(Holds::Gif);
    }
    if !message.content.is_empty() {
        return None;
    }
    if message.forward.is_some() {
        return Some(Holds::Forward);
    }
    if let Some(sticker) = message.stickers.first() {
        return Some(Holds::Sticker(&sticker.name));
    }
    match (message.media.as_slice(), message.files.as_slice()) {
        ([media], []) => Some(match media.kind {
            MediaKind::Image => Holds::Image,
            MediaKind::Video { .. } => Holds::Video,
            MediaKind::Gif { .. } => Holds::Gif,
        }),
        ([], [file]) if file.duration_secs.is_some() => Some(Holds::Voice),
        ([], [_]) => Some(Holds::File),
        ([], []) => None,
        (media, files) => Some(Holds::Several(media.len() + files.len())),
    }
}

// The notices Discord words itself; the rest of the message types read as ordinary messages.
fn system_line(message: &Message) -> Option<String> {
    let who = &message.author.name;
    let target = message.mentions.first().filter(|t| t.id != message.author.id).map(|t| &t.name);
    if message.call.is_some() {
        return Some(format!("{who} started a call."));
    }
    if message.pin_notice {
        return Some(format!("{who} pinned a message to this channel."));
    }
    Some(match (message.kind, target) {
        (1, Some(target)) => format!("{who} added {target} to the group."),
        (2, Some(target)) => format!("{who} removed {target} from the group."),
        (2, None) => format!("{who} left the group."),
        (4, _) => format!("{who} changed the channel name: {}", message.content),
        (5, _) => format!("{who} changed the group icon."),
        (7, _) => {
            let (before, after) = crate::system_message::join_copy(&message.id);
            format!("{before}{who}{after}")
        }
        (12, _) => format!("{who} has added {} to this channel. Its most important updates will show up here.", message.content),
        (27, _) => format!("{who} started {}", message.content),
        (28, _) => format!("{who} ended {}", message.content),
        (29, _) => format!("{who} is now a speaker."),
        (30, _) => format!("{who} requested to speak."),
        (31, _) => format!("{who} changed the Stage topic: {}", message.content),
        (46, _) => format!("The poll {} has closed", message.embeds.iter().find_map(|e| e.poll.as_ref()).map(|p| p.question.as_str()).unwrap_or_default()),
        (67, _) if message.content.is_empty() => format!("{who} accepted your friend request."),
        (67, _) => format!("{who} accepted your friend request. You said: {}", message.content),
        (8..=11, _) => format!("{who} just boosted the server!"),
        (18, _) => format!("{who} started a thread: {}", message.content),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discord::{File, Media, Sticker, StickerFormat, User};

    fn said(message: &Message) -> String {
        body(message, &|t| t.to_owned())
    }

    fn media(kind: MediaKind) -> Media {
        Media { url: "https://cdn/x".into(), width: 1., height: 1., kind, id: None, description: None, spoiler: false, sensitive: 0 }
    }

    #[test]
    fn a_message_without_words_says_what_it_holds() {
        let image = Message { media: vec![media(MediaKind::Image)], media_files: vec![File { name: "otter.png".into(), ..Default::default() }], ..Default::default() };
        let gif = Message { content: "https://tenor.com/view/x".into(), media: vec![media(MediaKind::Gif { poster: String::new() })], ..Default::default() };
        let voice = Message { files: vec![File { duration_secs: Some(2.), ..Default::default() }], ..Default::default() };
        let sticker = Message { stickers: vec![Sticker { id: "1".into(), name: "Wave".into(), format: StickerFormat::Lottie, tags: String::new() }], ..Default::default() };
        assert_eq!([&image, &gif, &voice, &sticker].map(said), ["Uploaded otter.png", "Sent a GIF", "Sent a voice message", "Sent a sticker: Wave"]);
        let captioned = Message { content: "look".into(), media: vec![media(MediaKind::Image)], ..Default::default() };
        assert_eq!(said(&captioned), "look");
        let game_invite = Some(crate::discord::GameInvite { kind: crate::discord::InviteKind::Stream, app_id: None, app_name: Some("Hades".into()), app_icon: None });
        let asked = Message { game_invite, content: "<@1>".into(), author: crate::discord::User { name: "Wren".into(), ..Default::default() }, ..Default::default() };
        assert_eq!(said(&asked), "Wren asked you to stream Hades");
        assert_eq!([&image, &gif, &voice, &captioned].map(spoiled), ["Sent an image in a spoiler channel", "Sent a GIF in a spoiler channel", "Sent a message with attachments in a spoiler channel", "Sent a message in a spoiler channel"]);
        assert_eq!(reaction(&image, "🔥", &|t| t.to_owned()), "Reacted 🔥 to your image");
        assert_eq!(reaction(&captioned, "🔥", &|t| t.to_owned()), "Reacted 🔥 to you: look");
    }

    #[test]
    fn a_forward_and_a_notice_say_what_they_are() {
        let forward = Message { forward: Some(Box::new(Message { content: "secret".into(), ..Default::default() })), ..Default::default() };
        assert_eq!(said(&forward), "Forwarded a message");
        let author = User { name: "Mia".into(), ..Default::default() };
        let notice = |kind: u8, content: &str| said(&Message { author: author.clone(), kind, content: content.into(), ..Default::default() });
        assert_eq!(notice(27, "Open mic"), "Mia started Open mic");
        assert_eq!(notice(67, "it's me"), "Mia accepted your friend request. You said: it's me");
    }

    #[test]
    fn a_call_names_who_started_it() {
        let author = User { name: "Mia".into(), ..Default::default() };
        let call = Message { author, call: Some(Default::default()), ..Default::default() };
        assert_eq!(said(&call), "Mia started a call.");
    }
}
