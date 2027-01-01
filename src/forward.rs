// Forwarding a message (design/flows-messaging.html#forward, laid out like Discord's "Forward To"): a dialog
// that picks up to five places and an optional note, then one forward per place, a type-1 reference to the
// original, with the note sent after it as a normal message.
use gpui_kit::{
    AnyElement, Context, Entity, Focusable, FontWeight, SharedString, Subscription, Window,
    component::{
        input::{Input, InputEvent, InputState as SearchState},
    },
    div,
    prelude::*,
    px,
};

use crate::ui::Icon;
use crate::{
    EmojiTarget, Waffle,
    discord::{Channel, ChannelKind, Guild, MediaKind, Message, perm},
    icons::Glyph,
    layout::avatar_with_status,
    overlays::backdrop,
    palette,
    ui::{self, Check, RADIUS_XS},
};

const MAX_PLACES: usize = 5;
const DIALOG_WIDTH: f32 = ui::DIALOG_MD;
// Five rows tall; past that the list scrolls.
const LIST_HEIGHT: f32 = 300.;
// Rows listed at once; search reaches the rest.
const LIST_CAP: usize = 50;
const LEAD: f32 = 40.;
const THUMB: f32 = 56.;
// What the message says, past which it's cut: a long one would take the places' room.
const PREVIEW_LINES: usize = 2;

// The part of a message that goes, when it isn't the whole of it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Only {
    attachment_ids: Vec<String>,
}

impl Only {
    // The upload at `url`; None for an embed's picture, which goes with its message.
    // GAP: Discord can send one embed alone by its place in the message's list, which `Message` doesn't keep
    // (link media leaves `embeds`).
    pub fn item(message: &Message, url: &str) -> Option<Self> {
        let id = message.media.iter().find(|m| m.url == url)?.id.clone()?;
        Some(Self { attachment_ids: vec![id] })
    }

    fn wire(&self) -> serde_json::Value {
        serde_json::json!({ "attachment_ids": self.attachment_ids, "embed_indices": [] })
    }

    // The message as it will arrive: that upload and nothing else.
    fn preview(&self, message: &Message) -> Message {
        let kept = |id: Option<&str>| id.is_some_and(|id| self.attachment_ids.iter().any(|a| a == id));
        Message {
            content: String::new(),
            embeds: Vec::new(),
            files: Vec::new(),
            media: message.media.iter().filter(|m| kept(m.id.as_deref())).cloned().collect(),
            media_files: message.media_files.iter().filter(|f| kept(Some(&f.id))).cloned().collect(),
            ..message.clone()
        }
    }
}

pub(crate) struct ForwardDialog {
    message: Message,
    only: Option<Only>,
    // The original's server; history loaded over REST doesn't carry it on the message.
    guild_id: Option<String>,
    search: Entity<SearchState>,
    pub(crate) note: Entity<SearchState>,
    // (channel id, label) in the order picked.
    picked: Vec<(String, String)>,
    _subscriptions: [Subscription; 2],
}

// A place the message can go, as the dialog lists it.
struct Place<'a> {
    channel: &'a Channel,
    // None for a DM.
    guild: Option<&'a Guild>,
    // What the toast calls it: "#clips", or a person's name.
    label: String,
    // The server's name or "Direct message"; for a place you can't post in, why not.
    detail: SharedString,
    locked: bool,
}

impl Waffle {
    pub(crate) fn can_forward(&self, message: &Message) -> bool {
        crate::message_menu::MessageAction::Forward.allowed(message, &self.message_facts(message))
    }

    pub(crate) fn open_forward(&mut self, message: Message, window: &mut Window, cx: &mut Context<Self>) {
        self.open_forward_only(message, None, window, cx);
    }

    pub(crate) fn open_forward_only(&mut self, message: Message, only: Option<Only>, window: &mut Window, cx: &mut Context<Self>) {
        let search = cx.new(|cx| SearchState::new(window, cx).placeholder("Search channels and people"));
        let note = cx.new(|cx| SearchState::new(window, cx).placeholder("Add a note (optional)"));
        let subscriptions = [
            cx.subscribe_in(&search, window, |_, _, _: &InputEvent, _, cx| cx.notify()), // lint-allow(global-notify): the forward dialog is drawn by the root's overlays, over every column
            cx.subscribe_in(&note, window, |this, _, event: &InputEvent, _, cx| match event {
                InputEvent::PressEnter { .. } => this.send_forward(cx),
                _ => cx.notify(), // lint-allow(global-notify): the forward dialog is drawn by the root's overlays, over every column
            }),
        ];
        search.update(cx, |state, cx| state.focus(window, cx));
        let guild_id = message.guild_id.clone().or_else(|| self.place_of(None, &message.channel_id).and_then(|(guild, _)| guild));
        self.forward_dialog = Some(ForwardDialog { message, only, guild_id, search, note, picked: Vec::new(), _subscriptions: subscriptions });
        cx.notify(); // lint-allow(global-notify): the forward dialog is drawn by the root's overlays, over every column
    }

    /// Names for the channels forwarded messages came from, for their source lines. Runs on every render of the feed,
    /// so it walks the known channels once rather than searching every server per forwarded message (a DM carries no
    /// server id, which made each search a scan of every channel and a clone of the one it found).
    // The result is kept until the feed or the channel list changes, so scrolling, which re-renders the feed every frame,
    // asks nothing of it.
    // GAP: a channel renamed without channels being added or removed keeps its old name here until the feed changes.
    pub(crate) fn forward_sources(&self, messages: &[Message]) -> Vec<(String, String)> {
        thread_local! {
            static LAST: std::cell::RefCell<Option<(SourcesKey, Sources)>> = const { std::cell::RefCell::new(None) };
        }
        let channels = self.guilds.iter().map(|g| g.channels.len() + g.threads.len()).sum::<usize>() + self.dms.len();
        let key = SourcesKey { feed: messages.as_ptr() as usize, len: messages.len(), channels };
        if let Some(names) = LAST.with(|last| last.borrow().as_ref().filter(|(k, _)| *k == key).map(|(_, names)| names.clone())) {
            return names;
        }
        let wanted: std::collections::HashSet<&str> = messages.iter().filter_map(|m| m.forward.as_deref()).map(|original| original.channel_id.as_str()).collect();
        let known = self.guilds.iter().flat_map(|g| g.channels.iter().chain(&g.threads)).chain(&self.dms);
        let names = names_of(&wanted, known);
        LAST.with(|last| *last.borrow_mut() = Some((key, names.clone())));
        names
    }

    // DMs and server text and voice channels you can see (a voice channel's text chat takes messages), the
    // most recently active first; ones you can't post in stay listed, locked, so they don't seem to be missing.
    // GAP: a DM whose person doesn't accept messages from you isn't known until a send fails, and a DM row says
    // "Direct message" where Discord shows the username: `User` keeps only the display name.
    fn forward_places(&self, query: &str) -> Vec<Place<'_>> {
        let me = self.my_id();
        let from_nsfw = self.forward_dialog.as_ref().and_then(|d| self.place_of(d.guild_id.as_deref(), &d.message.channel_id)).is_some_and(|(_, c)| c.props.nsfw);
        let dms = self.dms.iter().map(|c| {
            let refused = refusal(true, false, from_nsfw);
            Place { channel: c, guild: None, label: c.name.clone(), detail: refused.unwrap_or("Direct message").into(), locked: refused.is_some() }
        });
        let channels = self
            .guilds
            .iter()
            .flat_map(|g| g.channels.iter().filter(move |c| matches!(c.kind, ChannelKind::Text | ChannelKind::Voice) && g.can_view(me, c)).map(move |c| (g, c)))
            .map(|(g, c)| {
                let refused = refusal(self.can_in(&c.id, perm::SEND_MESSAGES), c.props.nsfw, from_nsfw);
                let refused = refused.or_else(|| (c.props.nsfw && self.my_account.nsfw_allowed == Some(false)).then_some("You can't forward messages to this age-restricted channel."));
                Place { channel: c, guild: Some(g), label: format!("#{}", c.name), detail: refused.map_or_else(|| g.name.clone().into(), Into::into), locked: refused.is_some() }
            });
        let query = query.to_lowercase();
        let mut places: Vec<Place> = dms.chain(channels).filter(|p| p.channel.name.to_lowercase().contains(&query)).collect();
        places.sort_by_key(|p| std::cmp::Reverse(p.channel.last_message_id.as_deref().and_then(|id| id.parse::<u64>().ok()).unwrap_or(0)));
        places.truncate(LIST_CAP);
        places
    }

    pub(crate) fn toggle_forward_place(&mut self, id: String, label: String, cx: &mut Context<Self>) {
        let Some(dialog) = self.forward_dialog.as_mut() else { return };
        match dialog.picked.iter().position(|(picked, _)| *picked == id) {
            Some(at) => _ = dialog.picked.remove(at),
            None if dialog.picked.len() < MAX_PLACES => dialog.picked.push((id, label)),
            None => {}
        }
        cx.notify(); // lint-allow(global-notify): the forward dialog is drawn by the root's overlays, over every column
    }

    fn close_forward(&mut self, cx: &mut Context<Self>) {
        self.forward_dialog = None;
        cx.notify(); // lint-allow(global-notify): the forward dialog is drawn by the root's overlays, over every column
    }

    // Closes at once; the outcome comes back when all have gone.
    // GAP: a note that fails after its forward went counts the place as failed; the dialog can't say which part.
    fn send_forward(&mut self, cx: &mut Context<Self>) {
        let (Some(client), Some(dialog)) = (self.client.clone(), self.forward_dialog.as_ref()) else { return };
        if dialog.picked.is_empty() {
            return;
        }
        let Some(dialog) = self.forward_dialog.take() else { return };
        let note = self.to_wire(dialog.note.read(cx).value().trim());
        let (message, guild_id, places, only) = (dialog.message, dialog.guild_id, dialog.picked, dialog.only.map(|only| only.wire()));
        cx.spawn(async move |this, cx| {
            let mut failed = Vec::new();
            for (channel_id, label) in &places {
                let mut sent = client.forward_message(channel_id, &message, guild_id.as_deref(), only.as_ref(), &crate::nonce()).await.map(drop);
                if sent.is_ok() && !note.is_empty() {
                    sent = client.send_message(channel_id, &note, &crate::nonce(), None, false, Default::default()).await.map(drop);
                }
                if sent.is_err() {
                    failed.push(label.clone());
                }
            }
            this.update(cx, |this, cx| match failed_body(&failed) {
                None => this.show_toast("Message forwarded!", cx),
                Some(body) => this.notice("Forward Failed", body, "Okay", cx),
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): one batch of sends: ends when the last returns, or when Waffle is dropped
        cx.notify(); // lint-allow(global-notify): the forward dialog is drawn by the root's overlays, over every column
    }

    pub(crate) fn forward_overlay(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let dialog = self.forward_dialog.as_ref()?;
        let query = dialog.search.read(cx).value().trim().to_owned();
        let full = dialog.picked.len() >= MAX_PLACES;
        let head = ui::row()
            .items_start()
            .gap_3()
            .child(
                ui::col().min_h_0()
                    .flex_1()
                    .gap_1()
                    .child(div().text_size(ui::TEXT_LG).line_height(ui::LINE_LG).font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)).child("Forward To"))
                    .child(div().text_size(ui::TEXT_SM).text_color(palette::muted(cx)).child(format!("{} · {}", self.forward_subtitle(&dialog.message), picked_count(dialog.picked.len())))),
            )
            .child(ui::Button::close("forward-close").on_click(cx.listener(|this, _, _, cx| this.close_forward(cx))));
        let places = self.forward_places(&query);
        let list: AnyElement = if places.is_empty() {
            ui::Empty::new("forward-empty", crate::mascot::Mood::Waiting, format!("Nothing called “{query}”"), "Search channels, DMs and group DMs by name.", cx).into_any_element()
        } else {
            let rows: Vec<AnyElement> = places
                .into_iter()
                .map(|place| {
                    let on = dialog.picked.iter().any(|(id, _)| *id == place.channel.id);
                    self.forward_place_row(place, on, full && !on, window, cx)
                })
                .collect();
            ui::ScrollArea::fading("forward-places", ui::col().gap_0p5().max_h(px(LIST_HEIGHT)).children(rows)).into_any_element()
        };
        let body = ui::DialogContent::new()
            .child(head)
            .child(ui::InputGroup::search("forward-search", &dialog.search, cx))
            .child(list)
            .children(match &dialog.only {
                Some(only) => self.forward_preview(&only.preview(&dialog.message), cx),
                None => self.forward_preview(&dialog.message, cx),
            })
            .child(self.note_row(dialog, cx));
        Some(ui::Dialog::modal(backdrop("forward-backdrop", cx), ui::Dialog::new("forward-dialog", DIALOG_WIDTH, body, window, cx), cx))
    }

    // "Rosa's message from #general"; a DM's needs no place.
    fn forward_subtitle(&self, message: &Message) -> String {
        let author = &message.author.name;
        match self.place_of(message.guild_id.as_deref(), &message.channel_id) {
            Some((Some(_), channel)) => format!("{author}'s message from #{}", channel.name),
            _ => format!("{author}'s message"),
        }
    }

    // The place's mark, name and where it is, then its check, or a lock where you can't post.
    fn forward_place_row(&self, place: Place, on: bool, full: bool, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let id = place.channel.id.clone();
        let text = ui::col().min_h_0()
            .flex_1()
            .child(ui::line(place.channel.name.clone()))
            .child(ui::line(place.detail.clone()).text_size(ui::TEXT_XS).text_color(palette::muted(cx)));
        let mark = match place.locked {
            true => div().text_color(palette::faint(cx)).child(Icon::new(Glyph::HashtagLock).size(ui::ICON_LG)).into_any_element(),
            false => ui::Checkbox::new(SharedString::from(format!("forward-check-{id}"))).checked(if on { Check::On } else { Check::Off }).into_any_element(),
        };
        let lead = self.place_lead(&place, cx);
        let row = ui::DropdownMenuItem::new(SharedString::from(format!("forward-place-{id}")), cx).disabled(place.locked || full).child(lead).child(text).child(mark);
        if place.locked || full {
            return row.into_any_element();
        }
        let label = place.label;
        row.on_click(cx.listener(move |this, _, _, cx| this.toggle_forward_place(id.clone(), label.clone(), cx))).into_any_element()
    }

    // A server channel: the server's icon with the channel's kind on a badge at its corner. A DM: the person
    // with their presence, or a group's faces.
    fn place_lead(&self, place: &Place, cx: &Context<Self>) -> AnyElement {
        let surface = palette::surface(palette::Level::Raised, cx);
        let Some(guild) = place.guild else {
            let channel = place.channel;
            return match &channel.recipient {
                Some(user) => avatar_with_status(&user.avatar, LEAD, self.presences.read(cx).get(&user.id).map(|p| p.mark()), surface),
                None => ui::dm_face(&channel.face(), LEAD, surface),
            };
        };
        let glyph = match place.channel.kind {
            ChannelKind::Voice => Glyph::VolumeHigh,
            _ if place.channel.private || place.locked => Glyph::HashtagLock,
            _ => Glyph::Hashtag,
        };
        ui::badged(ui::server_tile(guild.icon.as_deref(), &guild.name, LEAD, cx), LEAD, ui::Shape::Tile, surface).icon(ui::Spot::BottomRight, Icon::new(glyph), ui::MarkFill::Surface).into_any_element()
    }

    // What goes out: the text, two lines at most, or what it carries, with the first picture at the right.
    pub(crate) fn forward_preview(&self, message: &Message, cx: &mut Context<Self>) -> Option<AnyElement> {
        let shown = message.forward.as_deref().unwrap_or(message);
        let said = Message { content: crate::cloud::card::text(&shown.content).to_string(), ..shown.clone() };
        let said = if crate::chat::only_media_link(shown) { None } else { self.excerpts(&[said], cx).pop() };
        let text = said.filter(|said| !said.trim().is_empty()).map(|said| crate::chat::excerpt(format!("forward-text-{}", shown.id).into(), said.into(), PREVIEW_LINES));
        let text = text.or_else(|| {
            let (glyph, label) = attachment_summary(shown)?;
            Some(ui::row().gap_1p5().text_color(palette::muted(cx)).child(Icon::new(glyph).size(ui::ICON_MD)).child(label).into_any_element())
        })?;
        let thumb = shown.media.first().map(|m| ui::media(crate::discord::thumb_url(m, THUMB * 2.), ui::all(RADIUS_XS)).size(px(THUMB)).flex_none().object_fit(gpui_kit::ObjectFit::Cover));
        Some(
            ui::row()
                .gap_3()
                .pl_3()
                .border_l_2()
                .border_color(palette::line_strong(cx))
                .text_size(ui::TEXT_SM)
                .text_color(palette::text(cx))
                .child(div().flex_1().min_w_0().child(text))
                .children(thumb)
                .into_any_element(),
        )
    }

    // The note, with its emoji button inside, and Send beside it.
    fn note_row(&self, dialog: &ForwardDialog, cx: &mut Context<Self>) -> AnyElement {
        let focus = dialog.note.read(cx).focus_handle(cx);
        let emoji = ui::Button::new("forward-note-emoji").variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconXs).icon(Glyph::Emoji).tooltip_text("Add emoji").on_click(cx.listener(|this, _, window, cx| this.open_emoji_picker(EmojiTarget::ForwardNote, window, cx)));
        let note = ui::Input::new("forward-note", Input::new(&dialog.note).appearance(false), &focus).trailing(emoji);
        // The field's height, so the two read as one row.
        let send = ui::Button::new("forward-send")
            .h_10()
            .disabled(dialog.picked.is_empty())
            .child(Icon::new(Glyph::PaperPlane).size(ui::ICON_LG))
            .child("Send")
            .on_click(cx.listener(|this, _, _, cx| this.send_forward(cx)));
        ui::row().gap_2().child(div().flex_1().min_w_0().child(note)).child(send).into_any_element()
    }
}

fn picked_count(picked: usize) -> String {
    match picked {
        0 => format!("Pick up to {MAX_PLACES} places"),
        n => format!("{n} of {MAX_PLACES} picked"),
    }
}

// "1 image", "2 files", "Sticker": what a message without text carries.
pub(crate) fn attachment_summary(message: &Message) -> Option<(Glyph, String)> {
    let count = |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    let videos = message.media.iter().filter(|m| matches!(m.kind, MediaKind::Video { .. })).count();
    match (message.media.len(), message.files.len()) {
        (0, 0) if !message.stickers.is_empty() => Some((Glyph::Sticker, "Sticker".into())),
        (0, 0) => None,
        (0, files) => Some((Glyph::File, count(files, "file", "files"))),
        (media, _) if videos == media => Some((Glyph::Image, count(media, "video", "videos"))),
        (media, _) => Some((Glyph::Image, count(media, "image", "images"))),
    }
}

// What the failure dialog says; None when every place took it.
fn failed_body(failed: &[String]) -> Option<String> {
    (!failed.is_empty()).then(|| format!("The message could not be forwarded to the following: {}.", failed.join(", ")))
}

// Why a place can't take the message.
fn refusal(can_send: bool, nsfw: bool, from_nsfw: bool) -> Option<&'static str> {
    match () {
        _ if !can_send => Some("You do not have permission to send messages in this channel."),
        _ if from_nsfw && !nsfw => Some("Messages cannot be forwarded from age-restricted to unrestricted channels."),
        _ => None,
    }
}

// Channel ids and their names.
type Sources = Vec<(String, String)>;

// What `forward_sources` was last asked about: the feed (its messages, which change only by being replaced) and how
// many channels the client knows.
#[derive(Clone, Copy, PartialEq, Eq)]
struct SourcesKey {
    feed: usize,
    len: usize,
    channels: usize,
}

// The names of the `wanted` channels among `known`, each once.
fn names_of<'a>(wanted: &std::collections::HashSet<&str>, known: impl Iterator<Item = &'a Channel>) -> Vec<(String, String)> {
    if wanted.is_empty() {
        return Vec::new();
    }
    known.filter(|c| wanted.contains(c.id.as_str())).map(|c| (c.id.clone(), c.name.clone())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discord::{File, Media};

    #[test]
    fn a_failure_names_the_places() {
        assert_eq!(failed_body(&[]), None);
        assert_eq!(failed_body(&["#clips".into(), "Mira".into()]).as_deref(), Some("The message could not be forwarded to the following: #clips, Mira."));
        assert_eq!(picked_count(0), "Pick up to 5 places");
        assert_eq!(picked_count(2), "2 of 5 picked");
    }

    #[test]
    fn a_locked_place_says_why() {
        assert_eq!(refusal(true, false, false), None);
        assert!(refusal(false, true, true).is_some_and(|r| r.contains("permission")));
        assert!(refusal(true, false, true).is_some_and(|r| r.contains("age-restricted")));
        assert_eq!(refusal(true, true, true), None);
    }

    #[test]
    fn one_picture_goes_without_the_rest() {
        let image = |id: &str| Media { url: format!("{id}.png"), id: Some(id.into()), ..Default::default() };
        let message = Message { content: "hi".into(), media: vec![image("1"), image("2")], ..Default::default() };
        let only = Only::item(&message, "2.png").expect("an upload");
        assert_eq!(only.wire(), serde_json::json!({ "attachment_ids": ["2"], "embed_indices": [] }));
        let sent = only.preview(&message);
        assert_eq!((sent.content.as_str(), sent.media.len()), ("", 1));
        assert_eq!(Only::item(&message, "elsewhere.png"), None);
    }

    #[test]
    fn forward_sources_name_only_the_wanted_channels() {
        let channel = |id: &str, name: &str| crate::discord::parse_channel(&serde_json::json!({ "id": id, "type": 0, "name": name }), "g").expect("a text channel parses");
        let known = [channel("1", "general"), channel("2", "clips"), channel("3", "memes")];
        let wanted: std::collections::HashSet<&str> = ["2", "9"].into_iter().collect();
        assert_eq!(names_of(&wanted, known.iter()), vec![("2".to_owned(), "clips".to_owned())]);
        assert!(names_of(&std::collections::HashSet::new(), known.iter()).is_empty());
    }

    #[test]
    fn attachments_read_as_counts() {
        let image = Media { url: "a.png".into(), width: 1., height: 1., kind: MediaKind::Image, ..Default::default() };
        let file = File { name: "a.zip".into(), url: "a.zip".into(), size: 1, ..Default::default() };
        let summary = |m: Message| attachment_summary(&m).map(|(_, label)| label);
        assert_eq!(summary(Message { media: vec![image.clone()], ..Default::default() }).as_deref(), Some("1 image"));
        assert_eq!(summary(Message { files: vec![file.clone(), file], ..Default::default() }).as_deref(), Some("2 files"));
        assert_eq!(summary(Message::default()), None);
    }
}
