// One message's actions: what each needs, its key and name, and what it runs. The menu, the hover bar and
// the keys all read `allowed`, so none offers what another wouldn't.
use gpui_kit::{Context, Window};

use super::speech;
use crate::{
    EmojiTarget, Waffle,
    discord::{Channel, ChannelKind, Message, SendState, message_flag, perm},
    icons::Glyph,
    menu::item,
};

const FORWARDING_DISABLED: &str = "FORWARDING_DISABLED";
const DELETE_TIP: &str = "You can hold down shift when clicking delete message to bypass this confirmation entirely.";

// Message flags a forwardable message may carry (urgent, has a thread, a failed role mention, hidden from the
// feed, a link warning, silent, voice, a snapshot, components v2); any other (ephemeral, loading) keeps it here.
const FORWARDABLE_FLAGS: u64 = message_flag::SUPPRESS_EMBEDS | Message::CROSSPOSTED | Message::IS_CROSSPOST | 0b11 << 4 | 0b111 << 8 | 0b1111 << 12;

// What can be done to one message, from its menu or, while it has keyboard focus, by key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MessageAction {
    Edit,
    Reply,
    Forward,
    Thread,
    React,
    CopyText,
    Pin,
    MarkUnread,
    Save,
    Speak,
    Delete,
    CopyId,
}

// Who you are to a message and what its channel lets you do.
#[derive(Clone, Copy, Default)]
pub(crate) struct Facts {
    pub mine: bool,
    pub manage: bool,
    pub pin: bool,
    pub in_dm: bool,
    pub threads: bool,
    pub send: bool,
    pub react: bool,
    pub developer: bool,
    // In your saved-for-later messages.
    pub saved: bool,
    // A server channel whose history you can't read.
    pub no_history: bool,
    // A server that turned forwarding off.
    pub no_forwarding: bool,
    // The chat beside a voice or stage channel, which has no pins.
    pub voice_chat: bool,
    // Text-to-speech is off in the settings.
    pub no_speech: bool,
    // An archived thread you can't bring back: nothing in it can change.
    pub sealed: bool,
    // You run the server: the line that greets a member leads to its settings.
    pub configure: bool,
}

impl MessageAction {
    pub const ALL: [Self; 12] = [Self::Edit, Self::Reply, Self::Forward, Self::Thread, Self::React, Self::CopyText, Self::Pin, Self::MarkUnread, Self::Save, Self::Speak, Self::Delete, Self::CopyId];

    pub fn allowed(self, message: &Message, facts: &Facts) -> bool {
        match message.state {
            SendState::Sending => return false,
            SendState::Failed => return self == Self::Delete,
            SendState::Sent => {}
        }
        // Only you have it: there is nothing on the server to act on.
        if message.flags & message_flag::EPHEMERAL != 0 {
            return match self {
                Self::CopyText => !message.content.is_empty(),
                Self::CopyId => facts.developer,
                _ => false,
            };
        }
        match self {
            Self::Edit => {
                let written = !crate::system_message::is_notice(message) && message.poll.is_none() && message.forward.is_none();
                facts.mine && !facts.sealed && written && !message.is_voice() && crate::p2p::app::summary(message).is_none()
            }
            Self::Reply => facts.send && !facts.no_history && replyable(message.kind),
            Self::React => facts.react && !facts.sealed,
            Self::MarkUnread | Self::Save => true,
            Self::Speak => speech::available() && !facts.no_speech && !message.content.is_empty(),
            Self::Forward => forwardable(message) && !facts.no_history && !facts.no_forwarding,
            Self::Thread => message.thread.is_some() || (facts.threads && !crate::system_message::is_notice(message)),
            Self::CopyText => !message.content.is_empty(),
            Self::Pin => (facts.in_dm || (facts.pin && !facts.no_history)) && !facts.voice_chat && !facts.sealed && !crate::system_message::is_notice(message),
            Self::Delete => !facts.sealed && deletable(message.kind) && if message.kind == 24 { facts.manage } else { facts.mine || facts.manage },
            Self::CopyId => facts.developer,
        }
    }

    // Keys in Waffle's saved-keybind form, with `secondary` for ⌘ on macOS and Ctrl elsewhere; the first
    // is the one the menu shows. Discord's own (support article 1500000056121): e, r, +, Backspace, p,
    // ⌘/Ctrl+C, Alt+Enter; s speaks in its client. The rest aren't in it: d (Waffle's own delete, and d again
    // confirms it), f, a, t, c, b,
    // Delete, ⇧ to skip a confirm or the reply's ping, ⇧⌘C.
    pub const fn keys(self) -> &'static [&'static str] {
        match self {
            Self::Edit => &["e"],
            Self::Reply => &["r", "shift+r"],
            Self::Forward => &["f", "shift+f"],
            Self::Thread => &["t", "shift+t"],
            Self::React => &["plus", "a"],
            Self::CopyText => &["secondary+c", "c"],
            Self::Pin => &["p", "shift+p"],
            Self::MarkUnread => &["alt+enter"],
            Self::Save => &["b"],
            Self::Speak => &["s"],
            Self::Delete => &["d", "backspace", "delete", "shift+d", "shift+backspace", "shift+delete"],
            Self::CopyId => &["shift+secondary+c"],
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Edit => "Edit Message",
            Self::Reply => "Reply",
            Self::Forward => "Forward",
            Self::Thread => "Create Thread",
            Self::React => "Add Reaction",
            Self::CopyText => "Copy Text",
            Self::Pin => "Pin Message",
            Self::MarkUnread => "Mark Unread",
            Self::Save => "Bookmark Message",
            Self::Speak => "Speak Message",
            Self::Delete => "Delete Message",
            Self::CopyId => "Copy Message ID",
        }
    }

    pub fn for_combo(combo: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.keys().contains(&combo))
    }
}

// Discord's message types that take a reply.
fn replyable(kind: u8) -> bool {
    matches!(kind, 0 | 7 | 19 | 20 | 23..=25 | 32..=42 | 45 | 46 | 69)
}

// Discord's types that never offer Delete.
fn deletable(kind: u8) -> bool {
    !matches!(kind, 1..=5 | 21 | 35 | 56 | 57 | 64 | 68)
}

fn forwardable(message: &Message) -> bool {
    let sort = matches!(message.kind, 0 | 19 | 20 | 23 | 35);
    sort && message.poll.is_none() && message.call.is_none() && message.activity.is_none() && message.flags & !FORWARDABLE_FLAGS == 0
}

impl Waffle {
    // What `channel` lets you do to any message in it; `mine` and `saved` are the message's.
    pub(crate) fn channel_facts(&self, channel: &Channel) -> Facts {
        let can = |bit| self.can_in(&channel.id, bit);
        let in_dm = self.dms.iter().any(|c| c.id == channel.id);
        let guild = self.guilds.iter().find(|g| g.channel(&channel.id).is_some());
        let closed = channel.thread.as_ref().is_some_and(|t| t.archived && t.locked);
        Facts {
            mine: false,
            saved: false,
            manage: can(perm::MANAGE_MESSAGES),
            pin: can(perm::PIN_MESSAGES),
            in_dm,
            send: self.can_write_in(channel),
            react: in_dm || can(perm::ADD_REACTIONS),
            threads: self.new_thread_kinds(channel).0,
            developer: self.developer_mode,
            no_history: guild.is_some() && !can(perm::READ_MESSAGE_HISTORY),
            no_forwarding: guild.is_some_and(|g| g.has_feature(FORWARDING_DISABLED) || g.sells_channel(self.my_id(), channel)),
            voice_chat: channel.kind == ChannelKind::Voice,
            no_speech: !self.prefs.tts_command,
            configure: guild.is_some() && can(perm::MANAGE_GUILD),
            sealed: closed && !can(perm::MANAGE_THREADS),
        }
    }

    pub(crate) fn message_facts(&self, message: &Message) -> Facts {
        let place = self.place_of(None, &message.channel_id).map(|(_, channel)| self.channel_facts(&channel)).unwrap_or(Facts { developer: self.developer_mode, no_speech: !self.prefs.tts_command, ..Default::default() });
        Facts { mine: self.me.as_ref().is_some_and(|me| me.id == message.author.id), saved: self.saved_ids.contains(&message.id), ..place }
    }

    pub(super) fn action_item(&self, action: MessageAction, message: &Message) -> crate::menu::Item {
        let glyph = match action {
            MessageAction::Edit => Glyph::Pen,
            MessageAction::Reply => Glyph::Reply,
            MessageAction::Forward => Glyph::Forward,
            MessageAction::Thread => Glyph::Thread,
            MessageAction::React => Glyph::Emoji,
            MessageAction::CopyText => Glyph::Copy,
            MessageAction::Pin if message.pinned => Glyph::PinSlash,
            MessageAction::Pin => Glyph::Pin,
            MessageAction::MarkUnread => Glyph::Envelope,
            MessageAction::Save => Glyph::Bookmark,
            MessageAction::Speak if speech::speaking(&message.id) => Glyph::Stop,
            MessageAction::Speak => Glyph::VolumeHigh,
            MessageAction::Delete => Glyph::Trash,
            MessageAction::CopyId => Glyph::Id,
        };
        let label = match action {
            MessageAction::Pin if message.pinned => "Unpin Message",
            MessageAction::Thread if message.thread.is_some() => "View Thread",
            MessageAction::Save if self.saved_ids.contains(&message.id) => "Remove Bookmark",
            MessageAction::Speak if speech::speaking(&message.id) => "Stop Speaking Message",
            MessageAction::CopyText if crate::p2p::app::summary(message).is_some() => "Copy Waffle P2P Link",
            _ => action.label(),
        };
        let m = message.clone();
        let row = item(label, move |this, window, cx| {
            let quick = window.modifiers().shift;
            this.run_message_action(action, &m, quick, window, cx);
        })
        .icon(glyph)
        .shortcut(action.keys()[0]);
        if action == MessageAction::Delete { row.danger() } else { row }
    }

    // A double-click on your own message edits it. One on text selects the word instead.
    pub(crate) fn double_clicked(&mut self, message: &Message, window: &mut Window, cx: &mut Context<Self>) {
        let editing = self.editing.as_ref().is_some_and(|e| e.message.id == message.id);
        let word = !gpui_kit::base::TextSelection::selected_text(window, cx).is_empty();
        if !editing && !word && MessageAction::Edit.allowed(message, &self.message_facts(message)) {
            self.start_edit(message.clone(), window, cx);
        }
    }

    // `quick` is Shift held: it skips a confirm, and starts a reply that doesn't ping.
    pub(crate) fn run_message_action(&mut self, action: MessageAction, message: &Message, quick: bool, window: &mut Window, cx: &mut Context<Self>) {
        let m = message.clone();
        let quick = quick || window.modifiers().shift;
        match action {
            MessageAction::Edit => self.start_edit(m, window, cx),
            MessageAction::Reply => {
                self.start_reply(m, window, cx);
                if quick {
                    self.reply_ping = false;
                    self.redraw_main(cx);
                }
            }
            MessageAction::Forward => self.open_forward(m, window, cx),
            MessageAction::Thread => match m.thread.clone() {
                // Shift: in the channel's place.
                Some(thread) if quick => self.open_channel(thread, window, cx),
                Some(thread) => self.open_thread_panel(thread, window, cx),
                None => self.create_thread(m, window, cx),
            },
            MessageAction::React => self.open_emoji_picker(EmojiTarget::Reaction(Box::new(m)), window, cx),
            MessageAction::CopyText => self.copy_text(crate::p2p::app::share_link(&m).unwrap_or(m.content), cx),
            MessageAction::Pin if quick => self.toggle_pin(&m, cx),
            MessageAction::Pin => self.confirm_pin(&m, cx),
            MessageAction::Speak if speech::speaking(&m.id) => speech::stop(),
            MessageAction::Speak => {
                let text = crate::p2p::app::summary(&m).map_or_else(|| m.content.clone(), |summary| format!("shared {summary}"));
                speech::speak_message(&m.id, &text, self.prefs.tts_rate);
            }
            MessageAction::MarkUnread => self.mark_unread(&m, cx),
            MessageAction::Save => self.toggle_saved(&m, cx),
            MessageAction::Delete if quick || m.state == SendState::Failed => self.delete(m, cx),
            MessageAction::Delete => self.confirm_delete_message(m, cx),
            // Shift copies `channel-message`, as Discord's does.
            MessageAction::CopyId => {
                let held = window.modifiers();
                self.copy_text(message_id_text(&m, held.shift && !held.platform && !held.control), cx);
            },
        }
    }

    fn confirm_delete_message(&mut self, m: Message, cx: &mut Context<Self>) {
        let title = if crate::announcements::published(&m) { "Are you sure?" } else { "Delete Message" };
        let (target, reported) = (m.clone(), m.clone());
        self.confirm_delete(title, crate::announcements::delete_body(&m), "Delete", move |this, _, cx| this.delete(target.clone(), cx), cx);
        self.set_dialog_key(MessageAction::Delete.keys()[0]);
        if self.can_report(&m) {
            self.set_dialog_check("Report to Discord's Trust & Safety team.", move |this, cx| this.open_report(crate::report::ReportTarget::Message(Box::new(reported.clone())), cx));
        }
        self.set_dialog_preview(m, DELETE_TIP);
    }

    pub(super) fn can_report(&self, m: &Message) -> bool {
        m.author.id != self.my_id() && m.call.is_none() && m.kind != 67
    }
}

fn message_id_text(message: &Message, with_channel: bool) -> String {
    if with_channel { format!("{}-{}", message.channel_id, message.id) } else { message.id.clone() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sent(kind: u8) -> Message {
        Message { id: "2".into(), channel_id: "1".into(), kind, content: "hi".into(), state: SendState::Sent, ..Default::default() }
    }

    #[test]
    fn replies_need_a_type_that_takes_them_and_readable_history() {
        let facts = Facts { send: true, ..Default::default() };
        assert!(MessageAction::Reply.allowed(&sent(19), &facts));
        assert!(!MessageAction::Reply.allowed(&sent(6), &facts), "a pin notice");
        assert!(!MessageAction::Reply.allowed(&sent(0), &Facts { no_history: true, ..facts }));
    }

    #[test]
    fn forwards_only_what_can_travel() {
        let forward = |m: &Message, facts: &Facts| MessageAction::Forward.allowed(m, facts);
        let open = Facts::default();
        assert!(forward(&sent(0), &open));
        assert!(!forward(&sent(7), &open), "a join line");
        assert!(!forward(&Message { poll: Some(Default::default()), ..sent(0) }, &open));
        assert!(!forward(&Message { flags: message_flag::EPHEMERAL, ..sent(0) }, &open));
        assert!(forward(&Message { flags: message_flag::SUPPRESS_EMBEDS, ..sent(0) }, &open));
        assert!(!forward(&sent(0), &Facts { no_forwarding: true, ..open }));
        assert!(!forward(&sent(0), &Facts { no_history: true, ..open }));
    }

    #[test]
    fn pins_and_deletes_follow_the_place_and_type() {
        let moderator = Facts { manage: true, pin: true, ..Default::default() };
        assert!(MessageAction::Pin.allowed(&sent(0), &moderator));
        assert!(!MessageAction::Pin.allowed(&sent(7), &moderator), "a system message");
        assert!(!MessageAction::Pin.allowed(&sent(0), &Facts { voice_chat: true, ..moderator }));
        assert!(!MessageAction::Pin.allowed(&sent(0), &Facts { sealed: true, ..moderator }));
        assert!(MessageAction::Delete.allowed(&sent(7), &moderator));
        assert!(!MessageAction::Delete.allowed(&sent(3), &moderator), "a call record");
        assert!(!MessageAction::Delete.allowed(&sent(24), &Facts { mine: true, ..Default::default() }), "an AutoMod alert is a moderator's");
    }

    #[test]
    fn an_id_copies_with_its_channel_under_shift() {
        assert_eq!(message_id_text(&sent(0), false), "2");
        assert_eq!(message_id_text(&sent(0), true), "1-2");
    }
}
