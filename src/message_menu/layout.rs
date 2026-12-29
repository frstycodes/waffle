// How a message's menu is laid out: the four most used actions as tiles, the everyday rest as rows, and what is
// rarely used under More, whose field finds any of them by name.
use gpui_kit::{
    AppContext, Context, Entity, Window,
    component::input::{InputEvent, InputState},
};

use super::target::TargetParts;
use crate::{
    Waffle,
    icons::Glyph,
    menu::{Entry, Item, item, submenu, tile},
};

const TILES: usize = 4;
// Fewer than this reads as a stray button, and they're rows instead.
const FEWEST_TILES: usize = 2;
// More is worth its click only for more rows than this; fewer sit in the menu itself.
const FEW: usize = 2;

// Everything a message's menu can hold; what doesn't apply to the message is empty.
#[derive(Clone)]
pub(super) struct Parts {
    // What selected text offers, over everything else.
    pub selected: Vec<Entry>,
    pub strip: Option<Entry>,
    // By name what the strip has as faces.
    pub add_reaction: Option<Entry>,
    pub view_reactions: Option<Entry>,
    pub edit: Option<Item>,
    pub reply: Option<Item>,
    pub forward: Option<Item>,
    pub thread: Option<Item>,
    pub publish: Option<Entry>,
    pub copy_text: Option<Item>,
    pub pin: Option<Entry>,
    pub mark_unread: Option<Entry>,
    pub later: Vec<Entry>,
    pub apps: Option<Entry>,
    pub copy_message_link: Entry,
    pub save_file: Option<Entry>,
    pub copy_file_link: Option<Entry>,
    pub end_poll: Option<Entry>,
    pub interaction: Option<Entry>,
    pub filter: Option<Entry>,
    pub configure: Option<Entry>,
    pub speak: Option<Entry>,
    pub remove_reactions: Vec<Entry>,
    pub delete: Option<Entry>,
    pub report: Option<Entry>,
    pub favorite: Option<Entry>,
    pub target: TargetParts,
    pub developer: Option<Entry>,
}

fn entries<const N: usize>(items: [Option<Item>; N]) -> impl Iterator<Item = Entry> {
    items.into_iter().flatten().map(Item::entry)
}

impl Parts {
    // Every action as a row, for the search. Naming each field keeps a new one from being left out.
    fn all(self) -> Vec<Entry> {
        let Parts {
            selected, strip: _, add_reaction, view_reactions, edit, reply, forward, thread, publish, copy_text, pin, mark_unread, later, apps, copy_message_link, save_file, copy_file_link, end_poll, interaction,
            filter, configure, speak, remove_reactions, delete, report, favorite, target, developer,
        } = self;
        let mut out = selected;
        out.extend(entries([edit, reply, forward, thread, target.copy, copy_text]));
        out.extend([target.save, target.open_link, save_file, copy_file_link, Some(copy_message_link), add_reaction, view_reactions, pin, mark_unread].into_iter().flatten());
        out.extend(later);
        out.extend([apps, publish, end_poll, interaction, filter, configure, speak, favorite, developer].into_iter().flatten());
        out.extend(target.rest);
        out.extend(remove_reactions);
        out.extend([delete, report].into_iter().flatten());
        out
    }

    /// The menu's rows. `find` is the field atop More and what is typed in it, lowercase.
    pub fn arrange(self, find: Option<(Entity<InputState>, String)>) -> Vec<Entry> {
        let (field, query) = find.unzip();
        let matches = query.filter(|q| !q.is_empty()).map(|q| matching(self.clone().all(), &q));
        let Parts {
            selected, strip, add_reaction, view_reactions, edit, reply, forward, thread, publish, copy_text, pin, mark_unread, later, apps, copy_message_link, save_file, copy_file_link, end_poll, interaction,
            filter, configure, speak, remove_reactions, delete, report, favorite, target, developer,
        } = self;
        let selecting = !selected.is_empty();
        // With text selected, Copy atop the menu is the selection's.
        let (copy, copy_text) = match (target.copy, copy_text) {
            (copy, text) if selecting => (None, [copy, text]),
            (Some(copy), text) => (Some(copy), [None, text]),
            (None, text) => (text, [None, None]),
        };
        let mut tiles: Vec<_> = [("Edit", edit), ("Reply", reply), ("Forward", forward), ("Thread", thread)].into_iter().filter_map(|(name, item)| Some((name, item?))).collect();
        let mut here = tiles.split_off(tiles.len().min(TILES - usize::from(copy.is_some())));
        tiles.extend(copy.map(|copy| ("Copy", copy)));
        if tiles.len() < FEWEST_TILES {
            here.splice(0..0, std::mem::take(&mut tiles));
        }

        let mut out = selected;
        if !selecting {
            out.extend(strip);
        }
        if !tiles.is_empty() {
            out.push(Entry::Tiles(tiles.into_iter().map(|(name, item)| tile(name, item)).collect()));
        }
        out.push(Entry::Separator);
        out.extend(here.into_iter().map(|(_, item)| item.entry()));
        out.extend([target.save, save_file, target.open_link, favorite, filter, Some(copy_message_link)].into_iter().flatten());
        out.push(Entry::Separator);
        out.extend([pin, mark_unread].into_iter().flatten());
        out.extend(match later.len() {
            0 | 1 => later,
            _ => vec![submenu("Save for Later", later).icon(Glyph::Bookmark).entry()],
        });
        out.extend(apps);

        let (end, report) = if delete.is_some() { (delete, report) } else { (report, None) };
        let groups: [Vec<Entry>; 4] = [
            [add_reaction.filter(|_| selecting), view_reactions, publish, end_poll, configure, interaction].into_iter().flatten().collect(),
            entries(copy_text).chain(copy_file_link).chain(target.rest).collect(),
            [speak, developer].into_iter().flatten().collect(),
            remove_reactions.into_iter().chain(report).collect(),
        ];
        if groups.iter().map(Vec::len).sum::<usize>() <= FEW {
            let [first, copies, other, danger] = groups;
            out.extend(first.into_iter().chain(copies).chain(other));
            out.push(Entry::Separator);
            out.extend(danger);
        } else {
            let mut rows: Vec<Entry> = field.map(Entry::Search).into_iter().collect();
            rows.extend(matches.unwrap_or_else(|| groups.into_iter().filter(|g| !g.is_empty()).collect::<Vec<_>>().join(&Entry::Separator)));
            out.push(Entry::Separator);
            out.push(submenu("More", rows).icon(Glyph::More).entry());
        }
        out.extend(end);
        out
    }
}

fn matching(all: Vec<Entry>, query: &str) -> Vec<Entry> {
    let hits: Vec<Entry> = all.into_iter().filter(|entry| entry.says(query)).collect();
    if hits.is_empty() { vec![item("No actions found", |_, _, _| {}).disabled().entry()] } else { hits }
}

impl Waffle {
    /// Makes the search field of a message menu's More, once, with the window.
    pub(crate) fn make_action_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let find = cx.new(|cx| InputState::new(window, cx).placeholder("Find an action"));
        cx.subscribe(&find, |this: &mut Self, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.menu_typed(cx);
            }
        })
        .detach(); // lint-allow(detached-task): the subscription ends with the search field it watches
        self.menu_under.find = Some(find);
    }

    pub(super) fn clear_action_search(&mut self, cx: &mut Context<Self>) {
        let Some(find) = self.menu_under.find.clone().filter(|f| !f.read(cx).value().is_empty()) else { return };
        // The field is emptied where there is a window to do it in.
        cx.defer(move |cx| {
            let Some(window) = cx.active_window() else { return };
            _ = window.update(cx, |_, window, cx| find.update(cx, |state, cx| state.set_value("", window, cx)));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(label: &'static str) -> Item {
        item(label, |_, _, _| {}).icon(Glyph::Copy)
    }

    fn some(label: &'static str) -> Option<Entry> {
        Some(row(label).entry())
    }

    // Someone else's text message.
    fn text() -> Parts {
        Parts {
            selected: Vec::new(),
            strip: None,
            add_reaction: some("Add Reaction"),
            view_reactions: None,
            edit: None,
            reply: Some(row("Reply")),
            forward: Some(row("Forward")),
            thread: Some(row("Create Thread")),
            publish: None,
            copy_text: Some(row("Copy Text")),
            pin: some("Pin Message"),
            mark_unread: some("Mark Unread"),
            later: vec![row("Bookmark Message").entry(), row("Create Reminder").entry()],
            apps: some("Apps"),
            copy_message_link: row("Copy Message Link").entry(),
            save_file: None,
            copy_file_link: None,
            end_poll: None,
            interaction: None,
            filter: None,
            configure: None,
            speak: some("Speak Message"),
            remove_reactions: Vec::new(),
            delete: None,
            report: some("Report Message"),
            favorite: None,
            target: TargetParts::default(),
            developer: None,
        }
    }

    // A moderator on a picture that has reactions.
    fn picture() -> Parts {
        Parts {
            view_reactions: some("View Reactions"),
            remove_reactions: vec![row("Remove Reactions").entry(), row("Remove All Reactions").entry()],
            delete: some("Delete Message"),
            target: TargetParts { copy: Some(row("Copy Image")), save: some("Save Image"), open_link: None, rest: vec![row("Copy Media Link").entry(), row("Open Media Link").entry()] },
            ..text()
        }
    }

    // The menu as written: tiles in brackets, a submenu's rows in braces, a line between groups.
    fn shown(entries: &[Entry]) -> String {
        entries.iter().map(Entry::outline).collect::<Vec<_>>().join(", ")
    }

    #[test]
    fn a_plain_message_has_no_more() {
        assert_eq!(
            shown(&text().arrange(None)),
            "[Reply Forward Thread Copy], -, Copy Message Link, -, Pin Message, Mark Unread, Save for Later {Bookmark Message, Create Reminder}, Apps, Speak Message, -, Report Message"
        );
    }

    #[test]
    fn your_own_message_leads_with_edit() {
        let own = Parts { edit: Some(row("Edit Message")), report: None, delete: some("Delete Message"), ..text() };
        assert!(shown(&own.arrange(None)).starts_with("[Edit Reply Forward Copy], -, Create Thread, Copy Message Link"));
    }

    #[test]
    fn a_picture_is_what_copy_copies_and_the_rare_rest_is_under_more() {
        assert_eq!(
            shown(&picture().arrange(None)),
            "[Reply Forward Thread Copy], -, Save Image, Copy Message Link, -, Pin Message, Mark Unread, Save for Later {Bookmark Message, Create Reminder}, Apps, -, \
             More {View Reactions, -, Copy Text, Copy Media Link, Open Media Link, -, Speak Message, -, Remove Reactions, Remove All Reactions, Report Message}, Delete Message"
        );
    }

    #[test]
    fn selected_text_keeps_copy_for_itself() {
        let menu = shown(&Parts { selected: vec![row("Copy").entry()], ..picture() }.arrange(None));
        assert!(menu.starts_with("Copy, [Reply Forward Thread], -"));
        assert!(menu.contains("Copy Image, Copy Text") && menu.contains("Add Reaction"));
    }

    #[test]
    fn one_lone_action_is_a_row() {
        let only = Parts { reply: None, forward: None, thread: None, ..text() };
        assert!(shown(&only.arrange(None)).starts_with("-, Copy Text, Copy Message Link"));
    }

    #[test]
    fn the_search_finds_actions_wherever_they_sit() {
        assert_eq!(shown(&matching(picture().all(), "rea")), "Create Thread, Add Reaction, View Reactions, Mark Unread, Create Reminder, Remove Reactions, Remove All Reactions");
        assert_eq!(shown(&matching(text().all(), "zzz")), "No actions found");
    }
}
