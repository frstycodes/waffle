// The emoji picker: where it opens and what a pick does. Its sections are in emoji/sections.rs, its body in emoji/grid.rs.
use super::*;

mod folds;
mod grid;
mod keys;
mod lines;
mod sections;
mod skin_tone;

pub(crate) use sections::SectionLead;

// How far in from a message row's right edge a reaction's picker sits: under Discord's hover bar.
const REACTION_PICKER_INSET: f32 = 16.;

impl Waffle {
    pub(crate) fn on_emoji_search(&mut self, _: &Entity<SearchState>, _: &InputEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.redraw_emoji_picker(cx);
    }

    // The picker drew something new: a search, or another cell picked.
    fn redraw_emoji_picker(&mut self, cx: &mut Context<Self>) {
        if self.emoji_picker.as_ref().is_some_and(EmojiTarget::over_settings) {
            return cx.notify(); // lint-allow(global-notify): the picker over a settings window is drawn by the root
        }
        self.redraw_overlays(cx);
    }

    pub(crate) fn open_emoji_picker(&mut self, target: EmojiTarget, window: &mut Window, cx: &mut Context<Self>) {
        let composer = matches!(target, EmojiTarget::Composer);
        self.load_favorites(cx);
        self.emoji_picker = Some(target);
        self.popover_at = self.emoji_picker_at(window);
        self.emoji_search.update(cx, |state, cx| {
            state.set_value("", window, cx);
            state.set_placeholder("Find the perfect emoji", window, cx);
            state.focus(window, cx);
        });
        self.redraw_overlays(cx);
        // The composer's emoji button shows the picker as open.
        if composer {
            self.redraw(Column::Main, cx);
        }
    }

    pub(super) fn close_emoji_picker(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(target) = self.emoji_picker.take() else { return false };
        // The message it was reacting to lets go of its hover bar.
        if matches!(target, EmojiTarget::Reaction(_)) {
            self.redraw_hover(Column::Main, cx);
            self.redraw_hover(Column::Panel, cx);
        }
        true
    }

    // Where the picker's top-right corner goes. A reaction's opens on its message, inset from the row's right
    // edge, where Discord's hover bar button sits; anything else opens with its bottom-right at the pointer.
    fn emoji_picker_at(&self, window: &Window) -> gpui_kit::Point<gpui_kit::Pixels> {
        let row = match &self.emoji_picker {
            Some(EmojiTarget::Reaction(message)) => self.message_row_bounds(&message.id),
            _ => None,
        };
        match row {
            Some(row) => gpui_kit::point(row.right() - px(REACTION_PICKER_INSET), row.top().max(self.list.viewport_bounds().top())),
            None => window.mouse_position() - gpui_kit::point(gpui_kit::Pixels::ZERO, px(PICKER_SIZE.1)),
        }
    }

    // The open channel's feed row for `message_id`, in window coordinates, when it is laid out.
    fn message_row_bounds(&self, message_id: &str) -> Option<gpui_kit::Bounds<gpui_kit::Pixels>> {
        let feed = self.feeds.get(&self.channel.as_ref()?.id)?;
        let ix = feed.messages.iter().position(|m| m.id == message_id)?;
        self.list.bounds_for_item(ix)
    }

    pub(super) fn pick_emoji(&mut self, emoji: Emoji, window: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = self.emoji_picker.take() else { return };
        match target {
            EmojiTarget::Reaction(message) => self.toggle_reaction(&message, emoji, cx),
            EmojiTarget::ForumTag => self.set_forum_tag_emoji(emoji),
            EmojiTarget::ForumReaction => self.set_forum_reaction(emoji, cx),
            EmojiTarget::ServerAsset => self.set_asset_emoji(emoji, cx),
            EmojiTarget::RoleIcon => self.set_role_emoji(emoji, cx),
            EmojiTarget::ServerTrait => self.set_trait_emoji(emoji, cx),
            EmojiTarget::ChannelName => self.add_channel_name_emoji(&emoji, window, cx),
            EmojiTarget::PollAnswer(ix) => self.set_poll_emoji(ix, emoji),
            EmojiTarget::ProfileReaction => self.send_profile_reaction(emoji, cx),
            EmojiTarget::CustomStatus => {
                if let Some(editor) = self.status_editor.as_mut() {
                    editor.emoji = Some(emoji);
                }
            }
            EmojiTarget::VoiceStatus => {
                let shown = self.shown_emoji(&emoji);
                self.insert_voice_status_emoji(shown, window, cx);
            }
            EmojiTarget::ForwardNote => {
                let shown = self.shown_emoji(&emoji);
                if let Some(dialog) = &self.forward_dialog {
                    dialog.note.update(cx, |state, cx| {
                        state.insert(shown, window, cx);
                        state.focus(window, cx);
                    });
                }
            }
            EmojiTarget::Bio(bio) => {
                // Discord keeps an emoji in a bio as its `<:name:id>`, and the preview draws it.
                let text = wire_tag(&emoji);
                bio.update(cx, |state, cx| {
                    state.insert(text, window, cx);
                    state.focus(window, cx);
                });
            }
            EmojiTarget::ProfileMessage(field) => {
                let shown = self.shown_emoji(&emoji);
                field.update(cx, |state, cx| {
                    state.insert(shown, window, cx);
                    state.focus(window, cx);
                });
            }
            EmojiTarget::Edit => {
                if window.modifiers().shift {
                    self.emoji_picker = Some(EmojiTarget::Edit);
                }
                self.edit_emoji(&emoji, window, cx);
            }
            EmojiTarget::Composer => {
                // Shift keeps the picker open for another.
                if window.modifiers().shift {
                    self.emoji_picker = Some(EmojiTarget::Composer);
                }
                self.compose_emoji(&emoji, window, cx);
            }
        }
        cx.notify(); // lint-allow(global-notify): a pick closes the picker and changes the chat's reactions, draft or poll
    }

    // An emoji as a field shows it: itself, or `:name:` for a server's own, which `to_wire` turns back into
    // its `<:name:id>` when sent.
    pub(super) fn shown_emoji(&mut self, emoji: &Emoji) -> String {
        if emoji.id.is_none() {
            return emoji.name.clone();
        }
        let wire = wire_tag(emoji);
        let taken = |shown: &String| self.mention_wire.get(shown).is_some_and(|w| *w != wire);
        let shown = shown_name(&emoji.name, taken);
        self.mention_wire.insert(shown.clone(), wire);
        shown
    }

    // The emoji picker (messages.css `.picker`): search on top, categories down the left, the grid in
    // the middle and the hovered emoji named at the foot. Your most used first, then the server's own, then Unicode.
    // For a reaction it opens beside its message, kept in the window; from the composer it's the
    // composer picker's Emoji tab.
    pub(super) fn emoji_overlay(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if matches!(self.emoji_picker.as_ref()?, EmojiTarget::Composer) || self.emoji_picker.as_ref()?.over_settings() {
            return None;
        }
        self.emoji_float(window, cx)
    }

    // The picker for a field in a settings window, drawn by the root over that window and its dialogs.
    pub(crate) fn emoji_over_settings(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.emoji_picker.as_ref()?.over_settings().then(|| self.emoji_float(window, cx)).flatten()
    }

    fn emoji_float(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let picker = picker_frame("emoji-picker", PICKER_SIZE.1, cx).children(self.emoji_content(window, cx));
        Some(backdrop("emoji-backdrop", cx).child(ui::Popover::floating_at("emoji-float", self.popover_at, gpui_kit::Anchor::TopRight, ui::rise(picker.transform_origin(ui::corner(true, false)), "emoji-picker", Duration::ZERO))).into_any_element())
    }
}

// An emoji as a message carries it: itself, or a server's own as `<:name:id>`.
fn wire_tag(emoji: &Emoji) -> String {
    emoji.id.as_ref().map_or_else(|| emoji.name.clone(), |id| format!("<{}:{}:{id}>", if emoji.animated { "a" } else { "" }, emoji.name))
}

// `:name:`, or `:name~1:` and so on once another server's emoji of that name is in use, as Discord writes them.
fn shown_name(name: &str, taken: impl Fn(&String) -> bool) -> String {
    let plain = format!(":{name}:");
    if !taken(&plain) {
        return plain;
    }
    (1..).map(|n| format!(":{name}~{n}:")).find(|shown| !taken(shown)).unwrap_or(plain)
}

#[cfg(test)]
mod tests {
    use super::{Emoji, shown_name, wire_tag};

    #[test]
    fn an_emojis_tag_says_whether_it_moves() {
        let own = |animated| Emoji { id: Some("42".into()), name: "blob".into(), animated };
        assert_eq!(wire_tag(&own(true)), "<a:blob:42>");
        assert_eq!(wire_tag(&own(false)), "<:blob:42>");
        assert_eq!(wire_tag(&Emoji::unicode("👍")), "👍");
    }

    #[test]
    fn same_named_emoji_keep_apart_in_a_draft() {
        assert_eq!(shown_name("wave", |_| false), ":wave:");
        assert_eq!(shown_name("wave", |s| s == ":wave:"), ":wave~1:");
        assert_eq!(shown_name("wave", |s| s == ":wave:" || s == ":wave~1:"), ":wave~2:");
    }
}
