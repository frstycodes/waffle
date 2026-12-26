// What forum and media channels add to Overview: the tags a post can carry, the default sort order and layout, and
// the default reaction. They edit the draft like every other field and go out with the save bar.
use gpui_kit::InteractiveElement;

use super::*;
use crate::ui::Icon;
use crate::discord::{Emoji, ForumTag};

// Discord's limits on a forum's tags.
const TAG_LIMIT: usize = 20;
const TAG_NAME_LIMIT: usize = 20;
// A tag added here has no id until Discord assigns one.
const NEW_TAG: &str = "new:";
const FORUM: u8 = 15;

// The tag being edited, with inputs made fresh for it so another tag's text never lands on this one.
pub struct TagEdit {
    id: String,
    name: Entity<InputState>,
    emoji: Entity<InputState>,
}

pub struct ForumUi {
    editing: Option<TagEdit>,
    reaction: Entity<InputState>,
}

impl ForumUi {
    pub fn new(props: &ChannelProps, window: &mut Window, cx: &mut Context<Waffle>) -> Self {
        let reaction = cx.new(|cx| InputState::new(window, cx).placeholder("Paste an emoji"));
        reaction.update(cx, |s, cx| s.set_value(emoji_text(props.default_reaction.as_ref()), window, cx));
        cx.subscribe(&reaction, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.sync_forum_reaction(cx);
            }
        })
        .detach(); // lint-allow(detached-task): the subscription ends with the input entity it watches
        ForumUi { editing: None, reaction }
    }
}

// An emoji as the field shows it: the character, or `:name:` for a server's own.
fn emoji_text(emoji: Option<&Emoji>) -> String {
    match emoji {
        Some(e) if e.id.is_some() => format!(":{}:", e.name),
        Some(e) => e.name.clone(),
        None => String::new(),
    }
}

// The longest emoji at the start of what was typed or pasted, so a skin tone or a flag isn't cut short.
fn emoji_from_text(text: &str) -> Option<Emoji> {
    let text = text.trim();
    let end = (1..=text.len()).rev().filter(|i| text.is_char_boundary(*i)).find(|i| emojis::get(&text[..*i]).is_some())?;
    Some(Emoji::unicode(&text[..end]))
}

fn emoji_wire(emoji: Option<&Emoji>) -> (Value, Value) {
    match emoji {
        Some(e) if e.id.is_some() => (json!(e.id), Value::Null),
        Some(e) => (Value::Null, json!(e.name)),
        None => (Value::Null, Value::Null),
    }
}

fn tag_wire(tag: &ForumTag) -> Value {
    let (emoji_id, emoji_name) = emoji_wire(tag.emoji.as_ref());
    let mut out = json!({ "name": tag.name.trim(), "moderated": tag.moderated, "emoji_id": emoji_id, "emoji_name": emoji_name });
    if !tag.id.starts_with(NEW_TAG) {
        out["id"] = json!(tag.id);
    }
    out
}

// The forum fields of Modify Channel that changed. Tags with no name are left out.
pub fn patch(raw_type: u8, old: &ChannelProps, new: &ChannelProps, body: &mut Map<String, Value>) {
    if new.tags != old.tags {
        let tags: Vec<Value> = new.tags.iter().filter(|t| !t.name.trim().is_empty()).map(tag_wire).collect();
        body.insert("available_tags".into(), json!(tags));
    }
    if new.sort_by_creation != old.sort_by_creation {
        body.insert("default_sort_order".into(), json!(u8::from(new.sort_by_creation)));
    }
    if raw_type == FORUM && new.gallery != old.gallery {
        body.insert("default_forum_layout".into(), json!(if new.gallery { 2 } else { 1 }));
    }
    if new.default_reaction != old.default_reaction {
        let (emoji_id, emoji_name) = emoji_wire(new.default_reaction.as_ref());
        body.insert("default_reaction_emoji".into(), if new.default_reaction.is_some() { json!({ "emoji_id": emoji_id, "emoji_name": emoji_name }) } else { Value::Null });
    }
}

impl Waffle {
    pub(super) fn forum_settings(&self, channel: &Channel, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let view = self.channel_settings.as_ref().expect("channel settings are open");
        let props = &view.draft.props;
        let editing = view.forum.editing.as_ref().map(|e| e.id.as_str());
        let rows: Vec<AnyElement> = props.tags.iter().enumerate().flat_map(|(i, tag)| self.tag_rows(i, tag, editing == Some(tag.id.as_str()), window, cx)).collect();
        let add = ui::Button::new("cs-tag-add")
            .variant(ui::ButtonVariant::Secondary)
            .size(ui::ButtonSize::Sm)
            .disabled(props.tags.len() >= TAG_LIMIT)
            .child(Icon::new(Glyph::Plus).size(ui::ICON_MD))
            .child("Add Tag")
            .on_click(cx.listener(|this, _, window, cx| this.add_forum_tag(window, cx)));
        let tags = ui::settings_group("Tags", cx)
            .children((!rows.is_empty()).then(|| ui::Card::new(cx).id("cs-tags").children(rows)))
            .child(ui::row().items_stretch().justify_start().child(add))
            .child(ui::settings_caption("Tags will be displayed in the order you select them", cx));

        let sort = ui::Item::setting("cs-sort", false, cx)
            .child(ui::settings_text("Default sort order", Some("Set the default sort order for new posts. Members will still be able to toggle between these options."), cx))
            .child(ui::Tabs::new("cs-sort-seg").labels(&["Recently Active", "Date Posted"]).value(props.sort_by_creation as usize).on_value_change({
                let this = cx.entity();
                move |i, _, cx| this.update(cx, |this, cx| this.edit_draft(cx, |d| d.props.sort_by_creation = i == 1))
            }));
        let layout = (channel.raw_type == FORUM).then(|| {
            ui::Item::setting("cs-layout", true, cx)
                .child(ui::settings_text("Default layout", Some("Set the default layout view to a media-focused gallery or a text-focused list. Members will still be able to toggle between these options."), cx))
                .child(ui::Tabs::new("cs-layout-seg").labels(&["List View", "Gallery View"]).value(props.gallery as usize).on_value_change({
                    let this = cx.entity();
                    move |i, _, cx| this.update(cx, |this, cx| this.edit_draft(cx, |d| d.props.gallery = i == 1))
                }))
        });
        let focus = view.forum.reaction.read(cx).focus_handle(cx);
        let reaction = ui::Field::new("Default reaction", cx)
            .child(ui::Input::new("cs-reaction", Input::new(&view.forum.reaction).appearance(false), &focus))
            .child(ui::FieldDescription::new("Pick a default emoji that your members will use to react to a post from this channel.", None, cx));
        vec![
            tags.into_any_element(),
            ui::settings_group("Defaults", cx).child(ui::Card::new(cx).child(sort).children(layout)).into_any_element(),
            ui::Card::new(cx).p_4().child(reaction).into_any_element(),
        ]
    }

    fn tag_rows(&self, index: usize, tag: &ForumTag, open: bool, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let id = tag.id.clone();
        let (edit_id, remove_id) = (id.clone(), id.clone());
        let name = if tag.name.trim().is_empty() { "Untitled tag".to_owned() } else { tag.name.clone() };
        let detail = tag.moderated.then_some("Only moderators can apply it");
        let edit = ui::Button::new(SharedString::from(format!("cs-tag-edit-{id}"))).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconSm).icon(Glyph::Pen).tooltip_text("Edit tag").on_click(cx.listener(move |this, _, window, cx| this.toggle_tag_editor(&edit_id, window, cx)));
        let remove = ui::Button::new(SharedString::from(format!("cs-tag-remove-{id}"))).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconSm).icon(Glyph::Trash).tooltip_text("Remove tag").on_click(cx.listener(move |this, _, _, cx| {
            let id = remove_id.clone();
            if let Some(v) = this.channel_settings.as_mut()
                && v.forum.editing.as_ref().is_some_and(|e| e.id == id)
            {
                v.forum.editing = None;
            }
            this.edit_draft(cx, |d| d.props.tags.retain(|t| t.id != id));
        }));
        let row = ui::Item::setting(SharedString::from(format!("cs-tag-{id}")), index > 0, cx).child(tag_emoji(tag.emoji.as_ref(), cx)).child(ui::settings_text(name, detail, cx)).child(edit).child(remove).into_any_element();
        let mut out = vec![row];
        if open {
            out.extend(self.tag_editor(tag, window, cx));
        }
        out
    }

    fn tag_editor(&self, tag: &ForumTag, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let edit = self.channel_settings.as_ref()?.forum.editing.as_ref()?;
        let (name_focus, emoji_focus) = (edit.name.read(cx).focus_handle(cx), edit.emoji.read(cx).focus_handle(cx));
        let name = ui::Field::new("Tag name", cx).child(ui::Input::new("cs-tag-name", Input::new(&edit.name).appearance(false), &name_focus));
        let emoji = ui::Field::new("Emoji", cx).child(ui::Input::new("cs-tag-emoji", Input::new(&edit.emoji).appearance(false), &emoji_focus));
        let id = tag.id.clone();
        let moderated = ui::settings_switch("cs-tag-moderated", "Moderator only", "Only people with Manage Threads can apply this tag", tag.moderated, false, window, cx).on_click(cx.listener(move |this, _, _, cx| {
            let id = id.clone();
            this.edit_draft(cx, |d| d.props.tags.iter_mut().filter(|t| t.id == id).for_each(|t| t.moderated = !t.moderated));
        }));
        let done = ui::Button::new("cs-tag-done").size(ui::ButtonSize::Sm).child("Done").on_click(cx.listener(|this, _, _, cx| {
            if let Some(v) = this.channel_settings.as_mut() {
                v.forum.editing = None;
            }
            cx.notify(); // lint-allow(global-notify): the dialog is built by render_root, not by a column
        }));
        Some(ui::col().p_4().gap_4().child(name).child(emoji).child(ui::Card::new(cx).child(moderated)).child(ui::row().items_stretch().justify_end().child(done)).into_any_element())
    }

    fn toggle_tag_editor(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = &mut self.channel_settings else { return };
        if view.forum.editing.as_ref().is_some_and(|e| e.id == id) {
            view.forum.editing = None;
            return cx.notify(); // lint-allow(global-notify): the dialog is built by render_root, not by a column
        }
        let Some(tag) = view.draft.props.tags.iter().find(|t| t.id == id).cloned() else { return };
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("Tag name"));
        let emoji = cx.new(|cx| InputState::new(window, cx).placeholder("Paste an emoji (optional)"));
        name.update(cx, |s, cx| s.set_value(tag.name.clone(), window, cx));
        emoji.update(cx, |s, cx| s.set_value(emoji_text(tag.emoji.as_ref()), window, cx));
        for input in [&name, &emoji] {
            cx.subscribe(input, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.sync_forum_tag(cx);
                }
            })
            .detach(); // lint-allow(detached-task): the subscription ends with the input entity it watches
        }
        name.update(cx, |s, cx| s.focus(window, cx));
        if let Some(view) = &mut self.channel_settings {
            view.forum.editing = Some(TagEdit { id: id.to_owned(), name, emoji });
        }
        cx.notify(); // lint-allow(global-notify): the dialog is built by render_root, not by a column
    }

    fn add_forum_tag(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = &self.channel_settings else { return };
        let next = view.draft.props.tags.iter().filter_map(|t| t.id.strip_prefix(NEW_TAG)?.parse::<usize>().ok()).max().map_or(0, |n| n + 1);
        let id = format!("{NEW_TAG}{next}");
        self.edit_draft(cx, |d| d.props.tags.push(ForumTag { id: id.clone(), ..Default::default() }));
        self.toggle_tag_editor(&id, window, cx);
    }

    // The open tag's inputs into the draft. An emoji field that still shows the tag's own emoji leaves it alone.
    fn sync_forum_tag(&mut self, cx: &mut Context<Self>) {
        let Some(view) = &self.channel_settings else { return };
        let Some(edit) = &view.forum.editing else { return };
        let Some(tag) = view.draft.props.tags.iter().find(|t| t.id == edit.id) else { return };
        let name: String = edit.name.read(cx).value().chars().take(TAG_NAME_LIMIT).collect();
        let typed = edit.emoji.read(cx).value().to_string();
        let emoji = if typed.trim() == emoji_text(tag.emoji.as_ref()) { tag.emoji.clone() } else { emoji_from_text(&typed) };
        if tag.name == name && tag.emoji == emoji {
            return;
        }
        let id = edit.id.clone();
        self.edit_draft(cx, |d| d.props.tags.iter_mut().filter(|t| t.id == id).for_each(|t| (t.name, t.emoji) = (name.clone(), emoji.clone())));
    }

    fn sync_forum_reaction(&mut self, cx: &mut Context<Self>) {
        let Some(view) = &self.channel_settings else { return };
        let typed = view.forum.reaction.read(cx).value().to_string();
        let current = view.draft.props.default_reaction.clone();
        let reaction = if typed.trim() == emoji_text(current.as_ref()) { current.clone() } else { emoji_from_text(&typed) };
        if reaction != current {
            self.edit_draft(cx, |d| d.props.default_reaction = reaction);
        }
    }
}

// A tag's emoji as its row leads with it: the image of a server's own, the character of a standard one.
fn tag_emoji(emoji: Option<&Emoji>, cx: &App) -> AnyElement {
    let tile = ui::row().size_9().flex_none().justify_center();
    match emoji {
        Some(Emoji { id: Some(id), animated, .. }) => tile.child(gpui_kit::img(format!("{}/emojis/{id}.{}?size=48", crate::discord::CDN, if *animated { "gif" } else { "png" })).size_5()),
        Some(e) => tile.text_size(ui::TEXT_LG).child(e.name.clone()),
        None => tile.text_color(palette::faint(cx)).child(Icon::new(Glyph::Tag).size(ui::ICON_LG)),
    }
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tag(id: &str, name: &str) -> ForumTag {
        ForumTag { id: id.into(), name: name.into(), emoji: None, moderated: false }
    }

    #[test]
    fn finds_the_emoji_in_what_was_pasted() {
        assert_eq!(emoji_from_text(" 👍 ").map(|e| e.name), Some("👍".into()));
        assert_eq!(emoji_from_text("👍🏽 nice").map(|e| e.name), Some("👍🏽".into()));
        assert_eq!(emoji_from_text("🇳🇱").map(|e| e.name), Some("🇳🇱".into()));
        assert!(emoji_from_text("nope").is_none());
        assert!(emoji_from_text("").is_none());
    }

    #[test]
    fn only_changed_fields_are_sent() {
        let old = ChannelProps { tags: vec![tag("1", "Bug")], ..Default::default() };
        let mut body = Map::new();
        patch(FORUM, &old, &old.clone(), &mut body);
        assert!(body.is_empty());

        let mut new = old.clone();
        new.tags.push(tag("new:0", "Idea"));
        new.tags.push(tag("new:1", "  "));
        new.tags[0].moderated = true;
        new.sort_by_creation = true;
        new.gallery = true;
        new.default_reaction = Some(Emoji::unicode("👍"));
        patch(FORUM, &old, &new, &mut body);
        let tags = body["available_tags"].as_array().unwrap();
        assert_eq!(tags.len(), 2, "a tag with no name is dropped");
        assert_eq!((tags[0]["id"].as_str(), tags[0]["moderated"].as_bool()), (Some("1"), Some(true)));
        assert!(tags[1].get("id").is_none(), "new tags are created without an id");
        assert_eq!((body["default_sort_order"].as_u64(), body["default_forum_layout"].as_u64()), (Some(1), Some(2)));
        assert_eq!(body["default_reaction_emoji"]["emoji_name"], "👍");
    }

    #[test]
    fn media_channels_have_no_layout_and_clearing_sends_null() {
        let old = ChannelProps { default_reaction: Some(Emoji::unicode("👍")), ..Default::default() };
        let new = ChannelProps { default_reaction: None, gallery: true, ..Default::default() };
        let mut body = Map::new();
        patch(16, &old, &new, &mut body);
        assert!(body["default_reaction_emoji"].is_null());
        assert!(!body.contains_key("default_forum_layout"));
    }
}
