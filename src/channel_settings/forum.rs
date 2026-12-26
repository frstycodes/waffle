// What forum and media channels add to Overview: the tags a post can carry and whether one is required, the default
// sort order, layout and tag matching, and the default reaction. They edit the draft like every other field and go
// out with the save bar; a tag is made or changed in a dialog over the page.
use gpui_kit::{InteractiveElement, MouseButton, prelude::FluentBuilder as _};

use super::{visibility::SAVING_OFF, *};
use crate::ui::Icon;
use crate::{
    EmojiTarget,
    discord::{Emoji, ForumTag},
    drag::{Look, RowDrag},
    sortable::{Board, Finished, Place},
};

// Discord's limits on a forum's tags.
const TAG_LIMIT: usize = 20;
const TAG_NAME_LIMIT: usize = 20;
// A tag added here has no id until Discord assigns one.
const NEW_TAG: &str = "new:";
const FORUM: u8 = 15;
// The channel flag that makes a post carry a tag (REQUIRE_TAG).
const REQUIRE_TAG: u64 = 1 << 4;
// A channel for finding people to play with (IS_GAME_INVITES_CHANNEL), whose own tag can only be moved.
const GAME_INVITES: u64 = 1 << 22;
const OWN_TAG: &str = "No Mic";
const TAG_LIST: &str = "forum-tags";
// The size a tag row has before its first measure, for the drag ghost.
const TAG_ROW: (f32, f32) = (480., 56.);

#[derive(Clone)]
struct TagDrag;

fn tag_board(waffle: &mut Waffle) -> &mut Board {
    &mut waffle.tag_board
}

// The Create Tag / Edit Tag dialog; `id` is none for a new tag.
struct TagDialog {
    id: Option<String>,
    name: Entity<InputState>,
    emoji: Option<Emoji>,
    moderated: bool,
}

#[derive(Default)]
pub struct ForumUi {
    dialog: Option<TagDialog>,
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
    if new.require_tag != old.require_tag {
        body.insert("flags".into(), json!(new.flags ^ REQUIRE_TAG));
    }
    if new.match_all != old.match_all {
        body.insert("default_tag_setting".into(), json!(if new.match_all { "match_all" } else { "match_some" }));
    }
    if new.thread_slowmode != old.thread_slowmode {
        body.insert("default_thread_rate_limit_per_user".into(), json!(new.thread_slowmode));
    }
    if new.default_reaction != old.default_reaction {
        let (emoji_id, emoji_name) = emoji_wire(new.default_reaction.as_ref());
        body.insert("default_reaction_emoji".into(), if new.default_reaction.is_some() { json!({ "emoji_id": emoji_id, "emoji_name": emoji_name }) } else { Value::Null });
    }
}

fn fixed_tag(flags: u64, name: &str) -> bool {
    flags & GAME_INVITES != 0 && name == OWN_TAG
}

// Whether posting may require a tag: some tag anyone can apply has to exist.
fn can_require_tag(tags: &[ForumTag]) -> bool {
    tags.iter().any(|t| !t.moderated)
}

// `tags` with `id` moved beside `target`.
fn reordered(mut tags: Vec<ForumTag>, id: &str, target: &str, place: Place) -> Vec<ForumTag> {
    let Some(from) = tags.iter().position(|t| t.id == id).filter(|_| id != target) else { return tags };
    let moved = tags.remove(from);
    let to = tags.iter().position(|t| t.id == target).map_or(from, |i| i + usize::from(place == Place::After));
    tags.insert(to.min(tags.len()), moved);
    tags
}

impl Waffle {
    pub(super) fn forum_settings(&self, channel: &Channel, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(view) = self.channel_settings.as_ref() else { return Vec::new() };
        let props = &view.draft.props;
        let sortable = self.tag_board.list(TAG_LIST, props.tags.iter().map(|t| t.id.clone()).collect(), window, cx);
        let rows: Vec<AnyElement> = props.tags.iter().enumerate().map(|(i, tag)| sortable.item(&tag.id, self.tag_row_setting(i, tag, fixed_tag(props.flags, &tag.name), cx))).collect();
        let full = props.tags.len() >= TAG_LIMIT;
        let add = ui::Button::new("cs-tag-add")
            .variant(ui::ButtonVariant::Secondary)
            .disabled(full)
            .child(Icon::new(Glyph::Plus).size(ui::ICON_MD))
            .child("Create Tag")
            .when(full, |b| b.tooltip(ui::Tooltip::text("You've reached the maximum of 20 tags")))
            .on_click(cx.listener(|this, _, window, cx| this.open_tag_dialog(None, window, cx)));
        let can_require = can_require_tag(&props.tags);
        let require_row = ui::Item::setting("cs-require-tag", false, cx)
            .child(ui::settings_text("Require people to select tags when posting", (!can_require).then_some("Add a tag that anyone can apply first."), cx))
            .child(ui::Switch::new("cs-require-tag-switch").checked(props.require_tag && can_require));
        let require = match can_require {
            true => ui::settings_choice(require_row, cx).on_click(cx.listener(|this, _, _, cx| this.edit_draft(cx, |d| d.props.require_tag = !d.props.require_tag))),
            false => require_row.opacity(0.5),
        };
        let tags = ui::settings_group("Tags", cx)
            .children((!rows.is_empty()).then(|| ui::Card::new(cx).id("cs-tags").children(rows)))
            .child(ui::row().items_stretch().justify_start().child(add))
            .child(ui::settings_caption("Tags will be displayed in the order you select them", cx))
            .child(ui::Card::new(cx).child(require));

        let choice = |id: &'static str, labels: &[&'static str], on: bool, change: fn(&mut ChannelProps, bool), cx: &mut Context<Self>| {
            let this = cx.entity();
            ui::Tabs::new(id).labels(labels).value(on as usize).on_value_change(move |i, _, cx| this.update(cx, |this, cx| this.edit_draft(cx, |d| change(&mut d.props, i == 1))))
        };
        let sort = ui::Item::setting("cs-sort", false, cx)
            .child(ui::settings_text("Sort Order", Some("Set the default sort order for new posts. Members will still be able to toggle between these options."), cx))
            .child(choice("cs-sort-seg", &["Recent Activity", "Creation Time"], props.sort_by_creation, |p, on| p.sort_by_creation = on, cx));
        let layout = (channel.raw_type == FORUM).then(|| {
            ui::Item::setting("cs-layout", true, cx)
                .child(ui::settings_text("Default layout", Some("Set the default layout view to a media-focused gallery or a text-focused list. Members will still be able to toggle between these options."), cx))
                .child(choice("cs-layout-seg", &["List View", "Gallery View"], props.gallery, |p, on| p.gallery = on, cx))
        });
        let matching = ui::Item::setting("cs-matching", true, cx)
            .child(ui::settings_text("Tag Matching", Some("Set the default tag matching for this channel. Members will still be able to toggle between these options."), cx))
            .child(choice("cs-matching-seg", &["Match Some", "Match All"], props.match_all, |p, on| p.match_all = on, cx));
        let picked = props.default_reaction.is_some();
        let pick = ui::Button::new("cs-reaction-pick")
            .variant(ui::ButtonVariant::Secondary)
            .child(tag_emoji(props.default_reaction.as_ref(), Glyph::Emoji, cx))
            .child(if picked { "Change" } else { "Select Emoji" })
            .on_click(cx.listener(|this, _, window, cx| this.open_settings_emoji(EmojiTarget::ForumReaction, window, cx)));
        let clear = picked.then(|| ui::Button::new("cs-reaction-clear").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconSm).icon(Glyph::X).tooltip_text("Clear").on_click(cx.listener(|this, _, _, cx| this.edit_draft(cx, |d| d.props.default_reaction = None))));
        let reaction = ui::Item::setting("cs-reaction", true, cx)
            .child(ui::settings_text("Default Reaction", Some("Pick a default emoji that your members will use to react to a post from this channel."), cx))
            .child(ui::row().flex_none().gap_1().children(clear).child(pick));
        let saving = (channel.raw_type != FORUM).then(|| {
            let on = props.flags & SAVING_OFF == 0;
            let detail = "Allows members to save, copy, and share media attachments uploaded to this channel. However, files that cannot be embedded can still be downloaded.";
            let row = ui::settings_switch("cs-media-saving", "Show Option to Save and Copy Embedded Media", detail, on, false, window, cx).on_click(cx.listener(|this, _, _, cx| this.edit_draft(cx, |d| d.props.flags ^= SAVING_OFF)));
            ui::settings_group("Media", cx).child(ui::Card::new(cx).child(row)).into_any_element()
        });
        let mut out = vec![
            tags.into_any_element(),
            ui::settings_group("Defaults", cx).child(ui::Card::new(cx).child(sort).children(layout).child(matching).child(reaction)).into_any_element(),
        ];
        out.extend(saving);
        out
    }

    // How long members wait between messages in a new post; the channel's own slowmode covers making posts.
    pub(super) fn post_slowmode_setting(&self, props: &ChannelProps, cx: &mut Context<Self>) -> AnyElement {
        let options: Vec<(String, String)> = SLOWMODE.iter().map(|(s, l)| (s.to_string(), (*l).to_owned())).collect();
        let name = SLOWMODE.iter().find(|(s, _)| *s == props.thread_slowmode).map_or(format!("{} seconds", props.thread_slowmode), |(_, l)| (*l).to_owned());
        ui::Item::setting("cs-thread-slowmode", true, cx)
            .child(ui::settings_text("Message slowmode", Some("Members will be limited to one message per this interval for any new posts, unless they have Bypass Slowmode."), cx))
            .child(div().w(px(SELECT_WIDTH)).flex_none().child(self.cs_select(Select::ThreadSlowmode, &options, &props.thread_slowmode.to_string(), name, cx)))
            .into_any_element()
    }

    fn tag_row_setting(&self, index: usize, tag: &ForumTag, fixed: bool, cx: &mut Context<Self>) -> gpui_kit::Stateful<Div> {
        let id = tag.id.clone();
        let remove_id = id.clone();
        let remove = ui::Button::new(SharedString::from(format!("cs-tag-remove-{id}"))).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconSm).icon(Glyph::Trash).tooltip_text("Remove Tag").on_click(cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            this.remove_forum_tag(&remove_id, cx);
        }));
        let key = format!("cs-tag-{id}");
        let carried = self.drag_motion.row(&key) != RowDrag::Rest;
        let grip = ui::row().w_4().flex_none().justify_center().cursor_grab().text_color(palette::faint(cx)).child(Icon::new(Glyph::Grip).size(ui::ICON_MD));
        let row = ui::Item::setting(SharedString::from(key.clone()), index > 0, cx)
            .child(grip)
            .child(tag_emoji(tag.emoji.as_ref(), Glyph::Tag, cx))
            .child(ui::settings_text(tag.name.clone(), tag.moderated.then_some("Only moderators can apply it"), cx))
            .children((!fixed).then_some(remove));
        let size = self.tag_board.slot(&id).map_or(gpui_kit::point(px(TAG_ROW.0), px(TAG_ROW.1)), |b| gpui_kit::point(b.size.width, b.size.height));
        let spot = self.drag_motion.spot(&key);
        let ghost = crate::drag::pick_up(cx.weak_entity(), key.into(), Look::Label { dot: palette::accent_mark(), text: tag.name.clone().into() }, size, 1.03, 0., true);
        let open = tag.clone();
        let row = match fixed {
            true => row.tooltip(ui::Tooltip::text("This tag can be reordered but not edited.")),
            false => ui::settings_choice(row, cx).on_click(cx.listener(move |this, _, window, cx| this.open_tag_dialog(Some(open.clone()), window, cx))),
        };
        let row = row
            .children(spot)
            .when(carried, |r| r.opacity(0.))
            .on_drag(TagDrag, Board::lift(cx.weak_entity(), tag_board, id.clone(), ghost));
        Board::target(row, tag_board, TAG_LIST, id, |_: &TagDrag| false, cx)
    }

    pub(crate) fn finish_tag_sort(&mut self, done: Finished, cx: &mut Context<Self>) {
        let Some(hint) = done.hint.filter(|h| h.list == TAG_LIST) else { return };
        let Some(target) = hint.target else { return };
        self.edit_draft(cx, |d| d.props.tags = reordered(std::mem::take(&mut d.props.tags), &done.dragged, &target, hint.place));
    }

    fn remove_forum_tag(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(view) = self.channel_settings.as_mut() {
            view.forum.dialog = None;
        }
        self.edit_draft(cx, |d| d.props.tags.retain(|t| t.id != id));
    }

    pub(crate) fn open_tag_dialog(&mut self, tag: Option<ForumTag>, window: &mut Window, cx: &mut Context<Self>) {
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("Relationships, Advice, Art, Gear, Health, Recipes").validate(|text, _| text.chars().count() <= TAG_NAME_LIMIT));
        let (id, text, emoji, moderated) = tag.map_or((None, String::new(), None, false), |t| (Some(t.id), t.name, t.emoji, t.moderated));
        name.update(cx, |s, cx| {
            s.set_value(text, window, cx);
            s.focus(window, cx);
        });
        cx.subscribe(&name, |this, _, event: &InputEvent, cx| match event {
            InputEvent::PressEnter { .. } => this.save_forum_tag(cx),
            InputEvent::Change => cx.notify(), // lint-allow(global-notify): the dialog is drawn by the root's dialogs, which follow the app
            _ => {}
        })
        .detach(); // lint-allow(detached-task): the subscription ends with the input entity it watches
        let Some(view) = self.channel_settings.as_mut() else { return };
        view.forum.dialog = Some(TagDialog { id, name, emoji, moderated });
        cx.notify(); // lint-allow(global-notify): the dialog is drawn by the root's dialogs, which follow the app
    }

    // The emoji picker for this window: drawn over it, so the root redraws rather than the overlays view.
    fn open_settings_emoji(&mut self, target: EmojiTarget, window: &mut Window, cx: &mut Context<Self>) {
        self.open_emoji_picker(target, window, cx);
        cx.notify(); // lint-allow(global-notify): the picker over a settings window is drawn by the root
    }

    pub(crate) fn set_forum_tag_emoji(&mut self, emoji: Emoji) {
        if let Some(dialog) = self.channel_settings.as_mut().and_then(|v| v.forum.dialog.as_mut()) {
            dialog.emoji = Some(emoji);
        }
    }

    pub(crate) fn set_forum_reaction(&mut self, emoji: Emoji, cx: &mut Context<Self>) {
        self.edit_draft(cx, |d| d.props.default_reaction = Some(emoji));
    }

    pub(crate) fn tag_dialog_open(&self) -> bool {
        self.channel_settings.as_ref().is_some_and(|v| v.forum.dialog.is_some())
    }

    pub(crate) fn close_tag_dialog(&mut self, cx: &mut Context<Self>) -> bool {
        let closed = self.channel_settings.as_mut().is_some_and(|v| v.forum.dialog.take().is_some());
        if closed {
            cx.notify(); // lint-allow(global-notify): the dialog is drawn by the root's dialogs, which follow the app
        }
        closed
    }

    // The dialog's tag into the draft; the save bar sends it.
    fn save_forum_tag(&mut self, cx: &mut Context<Self>) {
        let Some(dialog) = self.channel_settings.as_mut().and_then(|v| v.forum.dialog.take()) else { return };
        let name = dialog.name.read(cx).value().trim().to_owned();
        if name.is_empty() {
            if let Some(view) = self.channel_settings.as_mut() {
                view.forum.dialog = Some(dialog);
            }
            return;
        }
        self.edit_draft(cx, |d| {
            let tags = &mut d.props.tags;
            match dialog.id.as_ref().and_then(|id| tags.iter().position(|t| &t.id == id)) {
                Some(at) => (tags[at].name, tags[at].emoji, tags[at].moderated) = (name, dialog.emoji, dialog.moderated),
                None if tags.len() < TAG_LIMIT => {
                    let next = tags.iter().filter_map(|t| t.id.strip_prefix(NEW_TAG)?.parse::<usize>().ok()).max().map_or(0, |n| n + 1);
                    tags.push(ForumTag { id: format!("{NEW_TAG}{next}"), name, emoji: dialog.emoji, moderated: dialog.moderated });
                }
                None => {}
            }
        });
    }

    pub(crate) fn render_tag_dialog(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let dialog = self.channel_settings.as_ref()?.forum.dialog.as_ref()?;
        let title = if dialog.id.is_some() { "Edit Tag" } else { "Create Tag" };
        let value = dialog.name.read(cx).value();
        let count = value.chars().count();
        let focus = dialog.name.read(cx).focus_handle(cx);
        let face = dialog.emoji.as_ref().map(|e| crate::menu::emoji_face(e, 20.));
        let emoji = ui::Button::new("tag-dialog-emoji")
            .variant(ui::ButtonVariant::Ghost)
            .size(ui::ButtonSize::IconSm)
            .map(|b| match face {
                Some(face) => b.child(face),
                None => b.icon(Glyph::Emoji),
            })
            .tooltip_text("Select Emoji")
            .on_click(cx.listener(|this, _, window, cx| this.open_settings_emoji(EmojiTarget::ForumTag, window, cx)));
        let clear = dialog.emoji.is_some().then(|| {
            ui::Button::new("tag-dialog-emoji-clear").variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconXs).icon(Glyph::X).tooltip_text("Clear").on_click(cx.listener(|this, _, _, cx| {
                if let Some(d) = this.channel_settings.as_mut().and_then(|v| v.forum.dialog.as_mut()) {
                    d.emoji = None;
                }
                cx.notify(); // lint-allow(global-notify): the dialog is drawn by the root's dialogs, which follow the app
            }))
        });
        let field = ui::Field::new("Tag Name", cx)
            .child(ui::Input::new("tag-dialog-name", Input::new(&dialog.name).appearance(false), &focus).trailing(ui::row().gap_0p5().children(clear).child(emoji)))
            .child(ui::FieldDescription::new("", Some(format!("{count} / {TAG_NAME_LIMIT}").into()), cx));
        let mark = ui::Checkbox::mark(if dialog.moderated { ui::Check::On } else { ui::Check::Off });
        let moderated = ui::pick_row("tag-dialog-moderated", mark, "Only allow moderators to apply tag", None, cx).on_click(cx.listener(|this, _, _, cx| {
            if let Some(d) = this.channel_settings.as_mut().and_then(|v| v.forum.dialog.as_mut()) {
                d.moderated = !d.moderated;
            }
            cx.notify(); // lint-allow(global-notify): the dialog is drawn by the root's dialogs, which follow the app
        }));
        let remove = dialog.id.clone().map(|id| {
            ui::Button::new("tag-dialog-remove").variant(ui::ButtonVariant::Destructive).child("Remove Tag").on_click(cx.listener(move |this, _, _, cx| this.remove_forum_tag(&id, cx)))
        });
        let foot = ui::row()
            .gap_2()
            .children(remove)
            .child(div().flex_1())
            .child(ui::Button::new("tag-dialog-cancel").variant(ui::ButtonVariant::Secondary).child("Cancel").on_click(cx.listener(|this, _, _, cx| _ = this.close_tag_dialog(cx))))
            .child(ui::Button::new("tag-dialog-save").disabled(value.trim().is_empty()).child("Save").on_click(cx.listener(|this, _, _, cx| this.save_forum_tag(cx))));
        let head = ui::col()
            .gap_0p5()
            .child(div().text_size(ui::TEXT_LG).line_height(ui::LINE_LG).font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)).child(title))
            .child(div().text_size(ui::TEXT_SM).line_height(ui::LINE_SM).text_color(palette::muted(cx)).child("Create a tag to help people organize their posts into subcategories. Maximum 20 characters."));
        let body = ui::DialogContent::new().child(head).child(field).child(moderated).child(foot);
        let backdrop = div().id("tag-dialog-backdrop").absolute().inset_0().occlude().on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| _ = this.close_tag_dialog(cx)));
        Some(ui::Dialog::modal(backdrop, ui::Dialog::new("tag-dialog", ui::DIALOG_SM, body, window, cx), cx))
    }

    #[cfg(debug_assertions)]
    pub(crate) fn demo_tag_dialog(&mut self, edit: bool, window: &mut Window, cx: &mut Context<Self>) {
        let tag = self.channel_settings.as_ref().and_then(|v| v.draft.props.tags.first().cloned()).filter(|_| edit);
        self.open_tag_dialog(tag, window, cx);
    }
}

// A tag's emoji as its row leads with it: the image of a server's own, the character of a standard one, else `none`.
fn tag_emoji(emoji: Option<&Emoji>, none: Glyph, cx: &App) -> AnyElement {
    let tile = ui::row().size_6().flex_none().justify_center();
    match emoji {
        Some(e) => tile.child(crate::menu::emoji_face(e, 20.)),
        None => tile.text_color(palette::faint(cx)).child(Icon::new(none).size(ui::ICON_LG)),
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
    fn a_dragged_tag_lands_beside_its_target() {
        let tags = || vec![tag("1", "a"), tag("2", "b"), tag("3", "c")];
        let ids = |t: Vec<ForumTag>| t.into_iter().map(|t| t.id).collect::<Vec<_>>();
        assert_eq!(ids(reordered(tags(), "1", "3", Place::After)), ["2", "3", "1"]);
        assert_eq!(ids(reordered(tags(), "3", "1", Place::Before)), ["3", "1", "2"]);
        assert_eq!(ids(reordered(tags(), "2", "2", Place::After)), ["1", "2", "3"]);
    }

    #[test]
    fn requiring_a_tag_flips_only_its_flag_and_needs_an_open_tag() {
        let old = ChannelProps { flags: 0b10_0010, thread_slowmode: 0, ..Default::default() };
        let new = ChannelProps { require_tag: true, match_all: true, thread_slowmode: 30, ..old.clone() };
        let mut body = Map::new();
        patch(FORUM, &old, &new, &mut body);
        assert_eq!(body["flags"], 0b11_0010);
        assert_eq!((body["default_tag_setting"].as_str(), body["default_thread_rate_limit_per_user"].as_u64()), (Some("match_all"), Some(30)));
        assert!(!can_require_tag(&[ForumTag { moderated: true, ..tag("1", "a") }]));
        assert!(can_require_tag(&[tag("1", "a")]));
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

    #[test]
    fn a_game_channels_own_tag_stays() {
        assert!(fixed_tag(GAME_INVITES, OWN_TAG));
        assert!(!fixed_tag(0, OWN_TAG) && !fixed_tag(GAME_INVITES, "Looking for group"));
    }
}
