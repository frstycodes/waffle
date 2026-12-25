//! Commands apps add to a message's or a person's menu, and running one.
use gpui_kit::component::input::{InputEvent, InputState};

use super::*;
use crate::menu::{Entry, item, label, submenu};

// The most commands a search in the menu lists.
const MENU_MATCHES: usize = 10;

/// What a menu command is run on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MenuTarget<'a> {
    User(&'a str),
    Message(&'a str),
}

impl MenuTarget<'_> {
    fn kind(self) -> CommandKind {
        match self {
            MenuTarget::User(_) => CommandKind::User,
            MenuTarget::Message(_) => CommandKind::Message,
        }
    }

    fn id(&self) -> &str {
        match self {
            MenuTarget::User(id) | MenuTarget::Message(id) => id,
        }
    }
}

// The commands of `kind` under the app each belongs to, both in the index's order.
fn by_app(index: &CommandIndex, kind: CommandKind, adult: bool) -> Vec<(app_commands::App, Vec<AppCommand>)> {
    let of = |app: &app_commands::App| index.menus.iter().filter(|(k, c)| *k == kind && (adult || !super::adult::is_adult(c)) && c.application_id == app.id).map(|(_, c)| c.clone()).collect::<Vec<_>>();
    index.apps.iter().map(|app| (app.clone(), of(app))).filter(|(_, commands)| !commands.is_empty()).collect()
}

fn shown_name(command: &AppCommand) -> String {
    command.path_localized.first().cloned().flatten().unwrap_or_else(|| command.name())
}

// The rows of `apps` whose command or app name holds `query`, names that start with it first.
fn found<'a>(apps: &'a [(app_commands::App, Vec<AppCommand>)], query: &str) -> Vec<(&'a app_commands::App, &'a AppCommand)> {
    let query = query.trim().to_lowercase();
    let mut hits: Vec<_> = apps
        .iter()
        .flat_map(|(app, commands)| commands.iter().map(move |c| (app, c)))
        .filter_map(|(app, c)| {
            let name = shown_name(c).to_lowercase();
            let tier = if name.starts_with(&query) { 0 } else if name.contains(&query) { 1 } else if app.name.to_lowercase().contains(&query) { 2 } else { return None };
            Some((tier, name, app, c))
        })
        .collect();
    hits.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    hits.into_iter().take(MENU_MATCHES).map(|(_, _, app, c)| (app, c)).collect()
}

impl Waffle {
    /// Asks for the open place's commands when they aren't here yet: call it as a menu that lists them opens.
    pub(crate) fn want_menu_commands(&mut self, cx: &mut Context<Self>) {
        self.ensure_command_index(cx);
        self.command_picker.menu_query.clear();
        let Some(search) = self.command_picker.menu_search.clone().filter(|s| !s.read(cx).value().is_empty()) else { return };
        // The field is emptied where there is a window to do it in.
        cx.defer(move |cx| {
            let Some(window) = cx.active_window() else { return };
            _ = window.update(cx, |_, window, cx| search.update(cx, |state, cx| state.set_value("", window, cx)));
        });
    }

    /// Makes the search field of the menus' "Apps", once, with the window.
    pub(crate) fn make_menu_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search commands"));
        cx.subscribe(&search, |this: &mut Self, search, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.command_picker.menu_query = search.read(cx).value().trim().to_owned();
                this.redraw_overlays(cx);
            }
        })
        .detach(); // lint-allow(detached-task): the subscription ends with the search field it watches
        self.command_picker.menu_search = Some(search);
    }

    /// "Apps" in a person's or a message's menu: a search, the commands you run often, then each app's own.
    pub(crate) fn apps_submenu(&self, target: MenuTarget, channel_id: &str) -> Entry {
        let quiet = |text: &'static str| item(text, |_, _, _| {}).disabled().entry();
        let Some(index) = self.ready_index() else {
            let text = if matches!(self.command_index(), Some(IndexState::Failed(_))) { "No Commands Available" } else { "Loading commands" };
            return submenu("Apps", vec![quiet(text)]).icon(Glyph::Apps).entry();
        };
        let apps = by_app(&index, target.kind(), self.takes_adult_commands());
        let row = |app: &app_commands::App, command: &AppCommand, lead: bool| {
            let (kind, id, channel_id) = (target.kind(), target.id().to_owned(), channel_id.to_owned());
            let (run_app, run) = (app.clone(), command.clone());
            let row = item(shown_name(command), move |this, _, cx| {
                let target = if kind == CommandKind::User { MenuTarget::User(&id) } else { MenuTarget::Message(&id) };
                this.run_menu_command(run_app.clone(), &run, target, &channel_id, cx);
            });
            if lead { row.server(app.icon.clone(), app.name.clone()).entry() } else { row.entry() }
        };
        if apps.is_empty() {
            return submenu("Apps", vec![quiet("No Commands Available")]).icon(Glyph::Apps).entry();
        }
        let mut rows: Vec<Entry> = self.command_picker.menu_search.clone().map(Entry::Search).into_iter().collect();
        if !self.command_picker.menu_query.is_empty() {
            let hits = found(&apps, &self.command_picker.menu_query);
            rows.push(Entry::Separator);
            match hits.is_empty() {
                true => rows.push(quiet("No Commands Available")),
                false => rows.extend(hits.into_iter().map(|(app, c)| row(app, c, true))),
            }
            return submenu("Apps", rows).icon(Glyph::Apps).entry();
        }
        let all: Vec<_> = apps.iter().flat_map(|(app, commands)| commands.iter().map(move |c| (app, c))).collect();
        let commands: Vec<&AppCommand> = all.iter().map(|(_, c)| *c).collect();
        let often = self.command_picker.recent.frequent(&commands, self.guild_id.as_deref(), now_ms());
        if !often.is_empty() {
            rows.push(label("Frequently Used Commands"));
            rows.extend(often.into_iter().map(|i| row(all[i].0, all[i].1, true)));
        }
        rows.push(label("Apps"));
        rows.extend(apps.iter().map(|(app, commands)| submenu(app.name.clone(), commands.iter().map(|c| row(app, c, false)).collect()).server(app.icon.clone(), app.name.clone()).entry()));
        submenu("Apps", rows).icon(Glyph::Apps).entry()
    }

    /// Runs `command` on `target` in `channel_id`. What comes of it shows there, as a slash command's does.
    pub(crate) fn run_menu_command(&mut self, app: app_commands::App, command: &AppCommand, target: MenuTarget, channel_id: &str, cx: &mut Context<Self>) {
        let nonce = crate::nonce();
        let session = self.gateway_session.clone();
        let guild_id = self.guild_id.clone();
        self.command_picker.recent.record(command, guild_id.as_deref(), now_ms());
        let origin = Origin { channel_id, guild_id: guild_id.as_deref(), session_id: &session, nonce: &nonce };
        let body = app_commands::menu_body(command, target.kind(), target.id(), &origin);
        self.interact(nonce, app, InteractionKind::Command, body, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_search_puts_names_that_start_with_it_first() {
        let app = |name: &str| app_commands::App { id: name.into(), name: name.into(), icon: None };
        let command = |name: &str| AppCommand { id: name.into(), path: vec![name.into()], ..Default::default() };
        let apps = vec![(app("Quotes"), vec![command("Make it a Quote"), command("Star")]), (app("Notes"), vec![command("Quote this")])];
        let names = |query: &str| found(&apps, query).into_iter().map(|(_, c)| c.name()).collect::<Vec<_>>();
        assert_eq!(names("quote"), ["Quote this", "Make it a Quote", "Star"]);
        assert!(names("zzz").is_empty());
    }

    #[test]
    fn menu_commands_sit_under_their_app() {
        let app = |id: &str| app_commands::App { id: id.into(), name: id.into(), icon: None };
        let command = |id: &str, app: &str| AppCommand { id: id.into(), application_id: app.into(), path: vec![id.into()], ..Default::default() };
        let menus = vec![(CommandKind::Message, command("1", "b")), (CommandKind::User, command("2", "a")), (CommandKind::Message, command("3", "b"))];
        let index = CommandIndex { apps: vec![app("a"), app("b")], menus, ..Default::default() };
        let ids = |kind| by_app(&index, kind, true).into_iter().map(|(a, c)| (a.id, c.into_iter().map(|c| c.id).collect::<Vec<_>>())).collect::<Vec<_>>();
        assert_eq!(ids(CommandKind::Message), [("b".to_owned(), vec!["1".to_owned(), "3".to_owned()])]);
        assert_eq!(ids(CommandKind::User), [("a".to_owned(), vec!["2".to_owned()])]);
    }
}
