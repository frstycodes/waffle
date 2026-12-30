// Discord's message context menu (navId "message"), item-for-item from its menu code
// (docs/discord-menus-user-message.md §5), laid out Waffle's way (layout.rs). Items for features Waffle doesn't have yet (apps, report to mods) are
// left out, and Translate: Discord offers it to its staff only. Report is hidden on your own messages and call records;
// GAP: Discord also hides it on system-user messages and type 67 (friend request accepted), which `Message` doesn't carry.
use gpui_kit::{App, Context, Pixels, Point};
use crate::discord::Method;

use crate::{
    EmojiTarget, Waffle,
    discord::{Emoji, Message, SendState, message_flag},
    icons::Glyph,
    menu::{Entry, item, submenu},
};

mod action;
mod apps;
mod filter;
mod installer;
mod layout;
mod pins;
mod pointed;
mod remove;
mod request;
mod speech;
mod target;
mod under;
pub(crate) use pointed::{Pointed, point_at_file};
pub(crate) use under::open_selection_menu;
pub(crate) use {
    action::{Facts, MessageAction},
    filter::{JOIN, Rules},
    remove::{can_lose_attachment, react},
    speech::{available as can_speak, speak},
    target::{GALLERY, MenuTarget, file_name},
    under::Under,
};

// Discord's padding for the frequent-emoji rows when there's no history yet.
pub const QUICK_PAD: [&str; 12] = ["👍", "❤️", "😂", "💯", "😆", "💖", "🔥", "😭", "🙏", "👀", "😮", "🎉"];

use layout::Parts;

impl Waffle {
    pub(crate) fn open_message_menu(&mut self, message: Message, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.open_message_menu_on(message, None, at, cx);
    }

    // The menu with Discord's items for the image or link that was right-clicked.
    pub(crate) fn open_message_menu_on(&mut self, message: Message, target: Option<MenuTarget>, at: Point<Pixels>, cx: &mut Context<Self>) {
        // A reply only you can see has no menu of its own; what is in it still does.
        if target.is_none() && crate::components::is_ephemeral(&message) {
            return;
        }
        let message = self.menu_message(&message);
        let channel_id = message.channel_id.clone();
        self.want_menu_commands(cx);
        self.clear_action_search(cx);
        self.open_live_menu(at, move |this, cx| this.message_menu(&message, target.as_ref(), cx), cx);
        self.read_under_menu(channel_id, at, cx);
    }

    pub(crate) fn message_menu(&self, message: &Message, target: Option<&MenuTarget>, cx: &App) -> Vec<Entry> {
        if message.state == SendState::Failed {
            let (retry, delete) = (message.clone(), message.clone());
            return vec![
                item("Resend message", move |this, _, cx| this.retry(retry.clone(), cx)).icon(Glyph::Retry).entry(),
                self.action_item(MessageAction::Delete, &delete).entry(),
            ];
        }
        if message.state != SendState::Sent {
            return Vec::new();
        }
        let facts = self.message_facts(message);
        let react = |emoji: Emoji, m: &Message| {
            let m = m.clone();
            move |this: &mut Waffle, _: &mut gpui_kit::Window, cx: &mut Context<Waffle>| this.toggle_reaction(&m, emoji.clone(), cx)
        };
        let picker = message.clone();
        let open_picker = move |this: &mut Waffle, window: &mut gpui_kit::Window, cx: &mut Context<Waffle>| this.open_emoji_picker(EmojiTarget::Reaction(Box::new(picker.clone())), window, cx);
        let (strip, add_reaction) = MessageAction::React
            .allowed(message, &facts)
            .then(|| {
                let quick: Vec<_> = self.prefs.frequent_emojis(4, &QUICK_PAD).into_iter().map(|e| (e.clone(), std::rc::Rc::new(react(e, message)) as crate::menu::Act)).collect();
                let mut more: Vec<Entry> = self.prefs.frequent_emojis(12, &QUICK_PAD).into_iter().map(|e| item(shortcode(&e), react(e.clone(), message)).emoji(e).entry()).collect();
                more.push(Entry::Separator);
                more.push(item("View More", open_picker.clone()).icon(Glyph::Search).entry());
                (Entry::Emojis { quick, more: std::rc::Rc::new(open_picker) }, submenu("Add Reaction", more).icon(Glyph::Emoji).entry())
            })
            .unzip();
        let view_reactions = crate::reactions::rail_order(&message.reactions).first().map(|first| {
            let (m, emoji) = (message.clone(), first.emoji.clone());
            item("View Reactions", move |this, _, cx| this.open_reactions(&m, emoji.clone(), cx)).icon(Glyph::Users).entry()
        });

        let action = |a: MessageAction| a.allowed(message, &facts).then(|| self.action_item(a, message));
        let row = |a: MessageAction| action(a).map(crate::menu::Item::entry);
        let part = target.and_then(MenuTarget::media_url).and_then(|url| crate::forward::Only::item(message, url));
        let forward = MessageAction::Forward.allowed(message, &facts).then(|| match part {
            // On one of its pictures, Forward sends that picture alone.
            Some(only) => {
                let m = message.clone();
                item("Forward", move |this, window, cx| this.open_forward_only(m.clone(), Some(only.clone()), window, cx)).icon(Glyph::Forward)
            }
            None => self.action_item(MessageAction::Forward, message),
        });

        let reminded = self.reminders.has(&message.id);
        let save = row(MessageAction::Save).filter(|_| !reminded);
        let m = message.clone();
        let copy_message_link = item("Copy Message Link", move |this, _, cx| {
            let link = this.message_link(&m);
            this.copy_link(link, cx)
        });
        let (save_file, copy_file_link) = self
            .menu_file(message)
            .map(|file| {
                let (url, name, link) = (file.url.clone(), file.name.clone(), file.url.clone());
                let save = item("Save File", move |this, _, cx| {
                    let name = name.clone();
                    this.save_download(url.clone(), move |_| name.clone(), cx)
                });
                let copy = item("Copy Media Link", move |this, _, cx| this.copy_link(link.clone(), cx));
                (save.icon(Glyph::Download).entry(), copy.icon(Glyph::Link).entry())
            })
            .unzip();
        let end_poll = message.poll.as_ref().is_some_and(|p| p.can_end(facts.mine, chrono::Utc::now())).then(|| {
            let (channel_id, id) = (message.channel_id.clone(), message.id.clone());
            item("End Poll Now", move |this, _, cx| {
                let (channel_id, id) = (channel_id.clone(), id.clone());
                this.confirm("End Poll Now?", "This will close the poll immediately and reveal the results.", "Okay", move |this, _, cx| this.end_poll(channel_id.clone(), id.clone(), cx), cx);
            })
            .icon(Glyph::Clock)
            .entry()
        });

        let mut remove_reactions = Vec::new();
        if facts.manage && !facts.sealed && !message.reactions.is_empty() {
            let per_emoji: Vec<Entry> = message
                .reactions
                .iter()
                .map(|r| {
                    let (m, emoji) = (message.clone(), r.emoji.clone());
                    item(shortcode(&r.emoji), move |this, window, cx| this.confirm_remove_reactions(&m, Some(emoji.clone()), window.modifiers().shift, cx)).emoji(r.emoji.clone()).entry()
                })
                .collect();
            remove_reactions.push(submenu("Remove Reactions", per_emoji).danger().icon(Glyph::SmileyXEyes).entry());
            let m = message.clone();
            remove_reactions.push(item("Remove All Reactions", move |this, window, cx| this.confirm_remove_reactions(&m, None, window.modifiers().shift, cx)).danger().icon(Glyph::SmileyXEyes).entry());
        }
        let report = self.can_report(message).then(|| {
            let m = message.clone();
            item("Report Message", move |this, _, cx| this.open_report(crate::report::ReportTarget::Message(Box::new(m.clone())), cx)).danger().icon(Glyph::Flag).entry()
        });
        // The image or link under the pointer.
        let link = self.menu_under.link().cloned().map(MenuTarget::Link);

        let parts = Parts {
            selected: self.selection_entries(),
            strip,
            add_reaction,
            view_reactions,
            edit: action(MessageAction::Edit),
            reply: action(MessageAction::Reply),
            forward,
            thread: action(MessageAction::Thread),
            publish: self.publish_entry(message),
            copy_text: action(MessageAction::CopyText),
            pin: row(MessageAction::Pin),
            mark_unread: row(MessageAction::MarkUnread),
            later: save.into_iter().chain(self.reminder_entries(message)).collect(),
            apps: self.apps_entry(message),
            copy_message_link: copy_message_link.icon(Glyph::Link).entry(),
            save_file,
            copy_file_link,
            end_poll,
            interaction: self.interaction_entry(message),
            filter: self.filter_entry(message),
            configure: self.configure_entry(message),
            speak: row(MessageAction::Speak),
            remove_reactions,
            delete: row(MessageAction::Delete),
            report,
            favorite: self.favorite_pointed(),
            target: target.or(link.as_ref()).map(|target| self.target_parts(message, target)).unwrap_or_default(),
            developer: MessageAction::CopyId.allowed(message, &facts).then(|| self.developer_entry(message)),
        };
        parts.arrange(self.menu_under.find.as_ref().map(|find| (find.clone(), find.read(cx).value().trim().to_lowercase())))
    }
}

impl Waffle {
    // Discord's Save for later: PUT saves, DELETE removes, shown at once and undone if refused.
    pub(crate) fn toggle_saved(&mut self, m: &Message, cx: &mut Context<Self>) {
        let saved = !self.saved_ids.contains(&m.id);
        if saved && self.saved_is_full(false, cx) {
            return;
        }
        let method = if saved { Method::PUT } else { Method::DELETE };
        let path = format!("/users/@me/saved-messages/{}/{}", m.channel_id, m.id);
        // Not verified: Discord's own client sends `source`; the endpoint is read from its bundle.
        let body = saved.then(|| serde_json::json!({ "due_at": null }));
        let before = match &self.saved {
            Some(Some(Ok(list))) => list.iter().position(|s| s.id == m.id).map(|ix| (ix, list[ix].clone())),
            _ => None,
        };
        let (id1, id2, message) = (m.id.clone(), m.id.clone(), m.clone());
        self.rest_optimistic(
            method,
            path,
            body,
            move |this, _| {
                match saved {
                    true => {
                        std::rc::Rc::make_mut(&mut this.saved_ids).insert(id1.clone());
                        if let Some(Some(Ok(list))) = &mut this.saved {
                            list.insert(0, message.clone());
                        }
                    }
                    false => {
                        std::rc::Rc::make_mut(&mut this.saved_ids).remove(&id1);
                        if let Some(Some(Ok(list))) = &mut this.saved {
                            list.retain(|s| s.id != id1);
                        }
                    }
                }
            },
            move |this, _| {
                let ids = std::rc::Rc::make_mut(&mut this.saved_ids);
                if saved { ids.remove(&id2) } else { ids.insert(id2.clone()) };
                if let Some(Some(Ok(list))) = &mut this.saved {
                    match before {
                        // An unsave goes back where it was; the list may have reloaded meanwhile.
                        Some((ix, entry)) if !saved && !list.iter().any(|s| s.id == id2) => list.insert(ix.min(list.len()), entry),
                        _ if saved => list.retain(|s| s.id != id2),
                        _ => {}
                    }
                }
            },
            cx,
        );
        self.show_toast(if saved { "Bookmark added. For your eyes only." } else { "Bookmark removed." }, cx);
    }
}

impl Waffle {
    // Discord's ✕ on an embed card: asks first unless Shift is held. Not optimistic, as in Discord: the
    // embeds go when Discord's MESSAGE_UPDATE carries the flag.
    pub(crate) fn remove_embeds(&mut self, message: &Message, quick: bool, cx: &mut Context<Self>) {
        let (path, flags) = (format!("/channels/{}/messages/{}", message.channel_id, message.id), message.flags | message_flag::SUPPRESS_EMBEDS);
        let channel_id = message.channel_id.clone();
        let send = move |this: &mut Waffle, cx: &mut Context<Waffle>| this.rest_in_thread(&channel_id, Method::PATCH, path.clone(), Some(serde_json::json!({ "flags": flags })), cx);
        if quick {
            return send(self, cx);
        }
        self.confirm("Are you sure?", "This will remove all embeds on this message for everyone.", "Remove All Embeds", move |this, _, cx| send(this, cx), cx);
        self.set_dialog_note("Hold shift when clearing embeds to skip this modal.");
    }

    // Every reaction, or one emoji's.
    fn confirm_remove_reactions(&mut self, message: &Message, emoji: Option<Emoji>, quick: bool, cx: &mut Context<Self>) {
        let (title, body) = match emoji {
            Some(_) => ("Remove Reactions for Emoji", "Are you sure you want to remove all of the reactions for this emoji from this message?"),
            None => ("Remove All Reactions", "Are you sure you want to remove all reactions from this message?"),
        };
        let m = message.clone();
        let run = move |this: &mut Waffle, cx: &mut Context<Waffle>| {
            let all = format!("/channels/{}/messages/{}/reactions", m.channel_id, m.id);
            match emoji.clone() {
                Some(emoji) => this.reactions_optimistic(&m, format!("{all}/{}", emoji.path()), move |r| r.emoji != emoji, cx),
                None => this.reactions_optimistic(&m, all, |_| false, cx),
            }
        };
        if quick {
            return run(self, cx);
        }
        self.confirm(title, body, "Yes", move |this, _, cx| run(this, cx), cx);
        self.set_dialog_cancel("No");
    }

    // Who ran the command a bot answered.
    fn interaction_entry(&self, message: &Message) -> Option<Entry> {
        let user = message.interaction.as_ref().map(|i| i.user.clone()).filter(|u| !u.id.is_empty())?;
        let name = user.name.clone();
        let person = item(name, move |this, window, cx| {
            let at = window.mouse_position();
            this.open_profile(user.clone(), at, cx)
        });
        let rows = std::iter::once(person.hint("Triggered this message")).chain(self.installer_item(message)).map(crate::menu::Item::entry).collect();
        Some(submenu("View Interaction Info", rows).icon(Glyph::Info).entry())
    }

    // Removing reactions shows at once (`keep` decides which stay); they come back if refused.
    fn reactions_optimistic(&mut self, message: &Message, path: String, keep: impl Fn(&crate::discord::Reaction) -> bool + 'static, cx: &mut Context<Self>) {
        let before = self.message_mut(&message.channel_id, &message.id).map(|m| m.reactions.clone()).unwrap_or_default();
        self.reactors.retain(|(id, _), _| *id != message.id);
        let (c1, i1, c2, i2) = (message.channel_id.clone(), message.id.clone(), message.channel_id.clone(), message.id.clone());
        self.rest_optimistic(
            Method::DELETE,
            path,
            None,
            move |this, _| {
                if let Some(m) = this.message_mut(&c1, &i1) {
                    m.reactions.retain(|r| keep(r));
                }
            },
            move |this, _| {
                if let Some(m) = this.message_mut(&c2, &i2) {
                    m.reactions = before;
                }
            },
            cx,
        );
    }
}

// How a reaction reads in a menu row: `:fire:` for Unicode, `:name:` for a server's own.
pub(crate) fn shortcode(emoji: &Emoji) -> String {
    let name = emojis::get(&emoji.name).and_then(|e| e.shortcode()).unwrap_or(&emoji.name);
    format!(":{name}:")
}
