// Permissions › Add a member: search the members Waffle knows (and ask Discord for more as you type), then pick
// one to give them an overwrite of their own.
use std::time::Duration;

use super::*;
use crate::ui::Icon;
use crate::discord::User;

const SEARCH_DEBOUNCE: Duration = Duration::from_millis(300);
// How long after asking Discord its answer is given to land before the list is drawn again.
const ANSWER_WAIT: Duration = Duration::from_millis(700);
const SHOWN: usize = 8;
const ASK: u32 = 25;
const AVATAR: f32 = 24.;

pub struct MemberPicker {
    open: bool,
    search: Entity<InputState>,
    // Bumped by every keystroke, so only the last one asks Discord.
    typed: u64,
}

impl MemberPicker {
    pub fn new(window: &mut Window, cx: &mut Context<Waffle>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search members"));
        cx.subscribe(&search, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.debounce_overwrite_member_search(cx);
            }
        })
        .detach(); // lint-allow(detached-task): the subscription ends with the input entity it watches
        MemberPicker { open: false, search, typed: 0 }
    }
}

// Members matching `query`, by name, leaving out `skip`.
fn matches<'a>(users: impl Iterator<Item = &'a User>, query: &str, skip: impl Fn(&str) -> bool) -> Vec<&'a User> {
    let query = query.trim().to_lowercase();
    let mut found: Vec<&User> = users.filter(|u| !u.bot && !skip(&u.id) && (query.is_empty() || u.name.to_lowercase().contains(&query))).collect();
    found.sort_by_cached_key(|u| u.name.to_lowercase());
    found.truncate(SHOWN);
    found
}

impl Waffle {
    pub(super) fn member_adder(&self, guild_id: &str, overwrites: &[Overwrite], cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(view) = self.channel_settings.as_ref() else { return Vec::new() };
        let picker = &view.members;
        let toggle = ui::Button::new("cs-add-member")
            .variant(ui::ButtonVariant::Secondary)
            .size(ui::ButtonSize::Sm)
            .child(Icon::new(Glyph::Plus).size(ui::ICON_MD))
            .child("Add a member")
            .on_click(cx.listener(|this, _, window, cx| this.toggle_member_adder(window, cx)));
        let mut out = vec![div().pt_2().child(toggle).into_any_element()];
        if !picker.open {
            return out;
        }
        let query = picker.search.read(cx).value().to_string();
        let store = self.members.read(cx);
        let users = store.by_guild.get(guild_id).into_iter().flat_map(|m| m.values());
        let found = matches(users, &query, |id| overwrites.iter().any(|o| o.id == id));
        let rows: Vec<AnyElement> = match found.is_empty() {
            true => vec![div().px_2().py_1().text_color(palette::muted(cx)).child("No members match.").into_any_element()],
            false => found
                .into_iter()
                .map(|u| {
                    let id = u.id.clone();
                    ui::DropdownMenuItem::new(SharedString::from(format!("cs-member-{id}")), cx)
                        .child(ui::Avatar::new(u.avatar.clone(), AVATAR).flex_none())
                        .child(ui::line(u.name.clone()).flex_1())
                        .on_click(cx.listener(move |this, _, _, cx| this.add_member_overwrite(id.clone(), cx)))
                        .into_any_element()
                })
                .collect(),
        };
        out.push(ui::col().gap_0p5().pt_1().child(ui::InputGroup::search("cs-member-search", &picker.search, cx)).children(rows).into_any_element());
        out
    }

    fn toggle_member_adder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = &mut self.channel_settings else { return };
        view.members.open = !view.members.open;
        if view.members.open {
            view.members.search.update(cx, |s, cx| s.focus(window, cx));
        }
        cx.notify(); // lint-allow(global-notify): the dialog is built by render_root, not by a column
    }

    fn add_member_overwrite(&mut self, id: String, cx: &mut Context<Self>) {
        self.edit_draft(cx, |d| {
            if !d.overwrites.iter().any(|o| o.id == id) {
                d.overwrites.push(Overwrite { id: id.clone(), member: true, ..Default::default() });
            }
        });
        let Some(view) = &mut self.channel_settings else { return };
        view.target = Some(id);
        view.members.open = false;
        cx.notify(); // lint-allow(global-notify): the dialog is built by render_root, not by a column
    }

    // The members Waffle hasn't seen come from Discord, a moment after the typing stops.
    fn debounce_overwrite_member_search(&mut self, cx: &mut Context<Self>) {
        let Some(view) = &mut self.channel_settings else { return };
        view.members.typed += 1;
        let typed = view.members.typed;
        cx.notify(); // lint-allow(global-notify): the dialog is built by render_root, not by a column
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SEARCH_DEBOUNCE).await;
            this.update(cx, |this, cx| this.ask_for_overwrite_members(typed, cx)).ok();
            cx.background_executor().timer(ANSWER_WAIT).await;
            this.update(cx, |_, cx| cx.notify()).ok(); // lint-allow(global-notify): the dialog is built by render_root, not by a column
        })
        .detach(); // lint-allow(detached-task): two timers that end on their own, holding only a WeakEntity
    }

    fn ask_for_overwrite_members(&self, typed: u64, cx: &App) {
        let (Some(client), Some(view)) = (&self.client, &self.channel_settings) else { return };
        let query = view.members.search.read(cx).value().trim().to_owned();
        if view.members.typed == typed && !query.is_empty() {
            client.search_members(&view.guild_id, &query, ASK);
        }
    }
}

#[cfg(debug_assertions)]
impl Waffle {
    // Demo scene: the picker open on the Permissions page.
    pub(crate) fn demo_channel_member_adder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_member_adder(window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user(id: &str, name: &str, bot: bool) -> User {
        User { id: id.into(), name: name.into(), bot, ..Default::default() }
    }

    #[test]
    fn matches_by_name_and_skips_taken() {
        let users = [user("1", "Wren", false), user("2", "Bran", false), user("3", "Cron bot", true), user("4", "wrenna", false)];
        let ids = |q: &str, skip: &str| matches(users.iter(), q, |id| id == skip).into_iter().map(|u| u.id.as_str()).collect::<Vec<_>>();
        assert_eq!(ids("wren", ""), ["1", "4"]);
        assert_eq!(ids("wren", "1"), ["4"]);
        assert_eq!(ids("", ""), ["2", "1", "4"], "empty query lists members by name, without apps");
    }
}
