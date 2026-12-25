// The Server Guide: welcome, Get Started to-dos and Resources, plus the to-do bar in a to-do's channel
// (design/explore-joining.html §5).
use std::collections::HashSet;

use gpui_kit::{
    AnyElement, Context, FontWeight, IntoElement, ScrollHandle, SharedString, Window, WindowControlArea,
    component::ActiveTheme,
    div, img, linear_color_stop, linear_gradient, prelude::*, px,
};

use super::{ActionKind, GuildPage, MemberAction, OptionEmoji, Welcome, api, features};
use crate::ui::Icon;
use crate::{
    Waffle,
    channel_settings::Load,
    discord::{Channel, ChannelKind, Guild, Message},
    icons::Glyph,
    mascot::Mood,
    palette::{self, Level},
    ui::{self, RADIUS_LG, RADIUS_MD, RADIUS_SM, Squircle},
};

const BANNER_HEIGHT: f32 = 140.;
// The widest the guide's column grows before it centres.
const PAGE_WIDTH: f32 = 720.;
// The banner's title size, between the type scale's 20 and 28.
const BANNER_TITLE: f32 = 24.;
// A to-do's state mark (a ring, or a tick on green), and the ring's width.
const STATE_MARK: f32 = 22.;
const STATE_RING: f32 = 1.5;
// A to-do row's minimum height.
const TODO_HEIGHT: f32 = 56.;
// The skeleton's welcome and to-do blocks.
const SKELETON_WELCOME: f32 = 88.;
const SKELETON_TODOS: f32 = 180.;

#[derive(Default)]
pub struct GuideView {
    scroll: ScrollHandle,
}

impl Waffle {
    pub(crate) fn render_guide(&mut self, guild: &Guild, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if !self.join.welcome.contains_key(&guild.id) {
            self.fetch_welcome(&guild.id, cx);
        }
        let body = match self.join.welcome.get(&guild.id) {
            Some(Load::Ready(welcome)) => self.guide_body(guild, welcome, cx).into_any_element(),
            Some(Load::Failed(error)) => guide_failed(guild.id.clone(), error.clone(), cx).into_any_element(),
            _ => guide_skeleton(cx).into_any_element(),
        };
        let scroll = self.join.guide.scroll.clone();
        let header = ui::row()
            .occlude()
            .h(px(crate::layout::HEADER_HEIGHT))
            .pl_4()
            .pr_3()
            .gap_2()
            .window_control_area(WindowControlArea::Drag)
            .text_size(ui::TEXT_MD)
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(palette::strong(cx))
            .child(Icon::new(Glyph::Signature).size(ui::ICON_XL).text_color(palette::faint(cx)))
            .child(ui::line(format!("{} Server Guide", guild.name)))
            .child(div().flex_1())
            .child(self.caption_clearance(true));
        let column = ui::col().w_full().items_center().child(ui::col().w_full().max_w(px(PAGE_WIDTH)).gap_6().child(banner(guild)).child(body));
        ui::col().min_h_0()
            .relative()
            .flex_1()
            .h_full()
            .bg(crate::material::sidebar_fill(cx))
            .text_color(palette::text(cx))
            .text_size(ui::TEXT_SM)
            .child(ui::hard_edge(move || ui::scrolled(&scroll), cx).child(header))
            .children(self.notice_bar(cx))
            .child(ui::SidebarInset::beside(ui::SidebarInset::new(cx).child(ui::ScrollArea::new(div().id("guide-page").pt_2().px_6().pb_8().child(column), &self.join.guide.scroll).flex_1().min_h_0()), None))
            .into_any_element()
    }

    fn guide_body(&self, guild: &Guild, welcome: &Welcome, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let todos = todos(guild, welcome);
        let done = self.join.done_actions.get(&guild.id).cloned().unwrap_or_default();
        let new_member = Self::is_new_member(guild) && !todos.is_empty();
        let all_set = !new_member && welcome.resources.is_empty();
        let get_started = new_member.then(|| {
            let rows = todos.iter().map(|todo| todo_row(guild, todo, done.contains(&todo.channel_id), cx)).collect::<Vec<_>>();
            section("Get Started", cx).child(ui::col().p_1p5().squircle(RADIUS_LG).bg(palette::surface(Level::Group, cx)).children(rows))
        });
        let resources = (!welcome.resources.is_empty()).then(|| {
            let cards = welcome.resources.iter().enumerate().filter_map(|(ix, r)| Some(resource_card(ix, find_channel(guild, &r.channel_id)?, &r.title, r.description.clone(), cx))).collect::<Vec<_>>();
            section("Resources", cx).child(div().grid().grid_cols(2).gap_2().children(cards))
        });
        let explore = all_set.then(|| self.all_set(guild, cx));
        ui::col().gap_6().children(self.welcome_card(guild, welcome, cx)).children(get_started).children(resources).children(explore)
    }

    fn welcome_card(&self, guild: &Guild, welcome: &Welcome, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let message = fill_name(welcome.message.as_deref()?, self.me.as_ref().map_or("", |me| me.name.as_str()));
        let author = welcome.author_ids.first()?;
        let (name, avatar) = self.guide_author(&guild.id, author, cx);
        // Not the chat's markdown: that renderer needs a message row's context. Mentions and formatting show raw.
        Some(
            ui::row().items_stretch()
                .gap_3()
                .p_4()
                .squircle(RADIUS_LG)
                .bg(palette::surface(Level::Group, cx))
                .child(ui::Avatar::new(avatar, 40.))
                .child(
                    ui::col().min_h_0()
                        .flex_1()
                        .gap_1()
                        .child(div().font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)).child(name))
                        .child(div().text_size(ui::TEXT_LEAD).line_height(ui::LINE_LEAD).text_color(palette::text(cx)).child(message)),
                ),
        )
    }

    // A welcome author's server name and avatar, as the member list or recent messages know them.
    fn guide_author(&self, guild_id: &str, user_id: &str, cx: &gpui_kit::App) -> (String, String) {
        let member = self.members.read(cx).by_guild.get(guild_id).and_then(|m| m.get(user_id)).cloned();
        match member.or_else(|| self.known_users(cx).into_iter().find(|u| u.id == user_id)) {
            Some(user) => (user.name, user.avatar),
            None => ("Unknown".into(), crate::discord::avatar_url(user_id, None)),
        }
    }

    fn all_set(&self, guild: &Guild, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let first = crate::sidebar::channel_groups(guild, self.my_id()).into_iter().flat_map(|(_, c)| c).find(|c| c.kind == ChannelKind::Text);
        ui::col()
            .items_center()
            .gap_3()
            .py_6()
            .child(div().text_size(ui::TEXT_LG).font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)).child("You're all set!"))
            .children(first.map(|channel| ui::Button::new("guide-explore").child("Explore the Server").on_click(cx.listener(move |this, _, window, cx| this.open_channel(channel.clone(), window, cx)))))
    }

    // Over the composer in a to-do's channel: its title and action, then what's next.
    pub(crate) fn guide_action_bar(&mut self, channel: &Channel, cx: &mut Context<Self>) -> Option<AnyElement> {
        let guild = self.guild_of(&channel.id)?;
        if !Self::is_new_member(guild) {
            return None;
        }
        let Some(Load::Ready(welcome)) = self.join.welcome.get(&guild.id) else { return None };
        let todos = todos(guild, welcome);
        let todo = todos.iter().find(|t| t.channel_id == channel.id)?;
        let empty = HashSet::new();
        let done = self.join.done_actions.get(&guild.id).unwrap_or(&empty);
        let ink = palette::accent_ink(cx);
        let bar = ui::Alert::strip(ui::StripFill::Accent, cx)
            .id("guide-action-bar")
            // lint-allow(raw-margin): insets the bar from the composer column it is returned into, which has no padding of its own
            .mx_4()
            .pl_3p5()
            .pr_1p5()
            .gap_2p5();
        if !done.contains(&todo.channel_id) {
            let send = (todo.kind == ActionKind::Chat).then(|| {
                ui::Button::new("guide-send").child("Send a message").on_click(cx.listener(|this, _, window, cx| this.composer.update(cx, |state, cx| state.focus(window, cx))))
            });
            return Some(
                bar.child(Icon::new(Glyph::ChatRound).size(ui::ICON_LG).text_color(ink))
                    .child(ui::line(todo.title.clone()).flex_1().font_weight(FontWeight::SEMIBOLD))
                    .children(send)
                    .into_any_element(),
            );
        }
        let next = next_todo(&todos, done)?;
        let target = find_channel(guild, &next.channel_id)?.clone();
        Some(
            bar.child(Icon::new(Glyph::CheckCircle).size(ui::ICON_LG).text_color(ink))
                .child(ui::row().items_stretch().flex_1().gap_1().child("Next:").child(ui::line(next.title.clone()).font_weight(FontWeight::SEMIBOLD)))
                .child(ui::Button::new("guide-go").variant(ui::ButtonVariant::Secondary).child("Go").on_click(cx.listener(move |this, _, window, cx| this.open_channel(target.clone(), window, cx))))
                .into_any_element(),
        )
    }

    // A VIEW to-do completes when its channel opens. Opening any channel of a guide server also fetches its
    // welcome, so the Get Started row has its progress.
    pub(crate) fn note_channel_viewed(&mut self, channel: &Channel, cx: &mut Context<Self>) {
        let Some(guild) = self.guild_of(&channel.id) else { return };
        if !Self::is_new_member(guild) {
            return;
        }
        let (guild_id, guide) = (guild.id.clone(), has_guide(guild));
        if guide {
            self.fetch_welcome(&guild_id, cx);
        }
        if self.todo_kind(&guild_id, &channel.id) == Some(ActionKind::View) {
            self.complete_todo(&guild_id, &channel.id, cx);
        }
    }

    // A CHAT to-do completes on your own message in its channel, or in a post of its forum.
    pub(crate) fn note_message_sent(&mut self, message: &Message, cx: &mut Context<Self>) {
        let Some(guild_id) = &message.guild_id else { return };
        if message.author.id != self.my_id() {
            return;
        }
        let Some(guild) = self.guilds.iter().find(|g| &g.id == guild_id) else { return };
        if !Self::is_new_member(guild) {
            return;
        }
        let forum = guild
            .threads
            .iter()
            .find(|t| t.id == message.channel_id)
            .and_then(|t| t.parent_id.as_ref())
            .and_then(|parent| guild.channels.iter().find(|c| &c.id == parent && c.kind == ChannelKind::Forum));
        let channel_id = forum.map_or_else(|| message.channel_id.clone(), |f| f.id.clone());
        let guild_id = guild_id.clone();
        if self.todo_kind(&guild_id, &channel_id) == Some(ActionKind::Chat) {
            self.complete_todo(&guild_id, &channel_id, cx);
        }
    }

    // (done, total) to-dos while you're a new member, for the Get Started row.
    pub(crate) fn guide_progress(&self, guild: &Guild) -> Option<(usize, usize)> {
        if !has_guide(guild) || !Self::is_new_member(guild) {
            return None;
        }
        let Some(Load::Ready(welcome)) = self.join.welcome.get(&guild.id) else { return None };
        let todos = todos(guild, welcome);
        if todos.is_empty() {
            return None;
        }
        let empty = HashSet::new();
        Some(progress(&todos, self.join.done_actions.get(&guild.id).unwrap_or(&empty)))
    }

    fn guild_of(&self, channel_id: &str) -> Option<&Guild> {
        self.guilds.iter().find(|g| g.channels.iter().any(|c| c.id == channel_id))
    }

    fn todo_kind(&self, guild_id: &str, channel_id: &str) -> Option<ActionKind> {
        let Some(Load::Ready(welcome)) = self.join.welcome.get(guild_id) else { return None };
        welcome.actions.iter().find(|a| a.channel_id == channel_id).map(|a| a.kind)
    }

    // Marked here first and kept if the call fails, as Discord's client does.
    fn complete_todo(&mut self, guild_id: &str, channel_id: &str, cx: &mut Context<Self>) {
        if !self.join.done_actions.entry(guild_id.to_owned()).or_default().insert(channel_id.to_owned()) {
            return;
        }
        self.server_call(api::complete_action(guild_id, channel_id), |_, _, _| {}, cx);
        cx.notify(); // lint-allow(global-notify): the nav's Get Started row, the guide page and the action bar over the composer all draw the to-do's progress
    }
}

// The welcome message with your name where its author left the placeholder.
fn fill_name(message: &str, name: &str) -> String {
    if name.is_empty() { message.to_owned() } else { message.replace("[@username]", &format!("@{name}")) }
}

pub(crate) fn has_guide(guild: &Guild) -> bool {
    [features::COMMUNITY, features::SERVER_GUIDE, features::ONBOARDING].iter().all(|f| guild.has_feature(f))
}

fn find_channel<'a>(guild: &'a Guild, id: &str) -> Option<&'a Channel> {
    guild.channels.iter().find(|c| c.id == id)
}

// The to-dos Discord shows: those whose channel we know.
fn todos<'a>(guild: &Guild, welcome: &'a Welcome) -> Vec<&'a MemberAction> {
    welcome.actions.iter().filter(|a| find_channel(guild, &a.channel_id).is_some()).collect()
}

fn progress(todos: &[&MemberAction], done: &HashSet<String>) -> (usize, usize) {
    (todos.iter().filter(|t| done.contains(&t.channel_id)).count(), todos.len())
}

fn next_todo<'a>(todos: &[&'a MemberAction], done: &HashSet<String>) -> Option<&'a MemberAction> {
    todos.iter().copied().find(|t| !done.contains(&t.channel_id))
}

// The guild's splash under a scrim, else a gradient from its name's hue (white reads on both ends).
fn banner(guild: &Guild) -> impl IntoElement + use<> {
    let hue = ui::name_hue(&guild.name);
    let cover = guild.splash.clone().map(|url| ui::media(url, ui::all(RADIUS_LG)).absolute().inset_0().size_full().object_fit(gpui_kit::ObjectFit::Cover));
    // gpui has no text shadow: the scrim alone keeps the title legible over a bright splash.
    let scrim = ui::edge(div().absolute().inset_0(), ui::all(RADIUS_LG)).bg(linear_gradient(180., linear_color_stop(gpui_kit::transparent_black(), 0.3), linear_color_stop(gpui_kit::black().opacity(0.55), 1.)));
    div()
        .relative()
        .h(px(BANNER_HEIGHT))
        .flex_none()
        .squircle(RADIUS_LG)
        .bg(linear_gradient(135., linear_color_stop(palette::oklch(0.53, 0.12, hue), 0.), linear_color_stop(palette::oklch(0.41, 0.13, hue + 35.), 1.)))
        .children(cover)
        .child(scrim)
        .child(
            ui::line(format!("Welcome to {}", guild.name))
                .absolute()
                .left_5()
                .right_5()
                .bottom_4()
                .text_size(px(BANNER_TITLE))
                .font_weight(FontWeight::BOLD)
                .text_color(gpui_kit::white())
                ,
        )
}

fn section(title: &'static str, cx: &mut Context<Waffle>) -> gpui_kit::Div {
    ui::col().gap_2().child(div().text_size(ui::TEXT_MD).font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)).child(title))
}

fn todo_row(guild: &Guild, todo: &MemberAction, done: bool, cx: &mut Context<Waffle>) -> impl IntoElement + use<> {
    let channel = find_channel(guild, &todo.channel_id).cloned();
    let name = channel.as_ref().map(|c| format!("#{}", c.name)).unwrap_or_default();
    let status = if done { "completed" } else { "not completed" };
    let title_ink = if done { palette::muted(cx) } else { palette::strong(cx) };
    let state = ui::row().size(px(STATE_MARK)).flex_none().rounded_full().justify_center();
    let state = match done {
        true => state.bg(cx.theme().success).text_color(gpui_kit::white()).child(Icon::new(Glyph::Checkmark).size(ui::ICON_SM)),
        false => state.border(px(STATE_RING)).border_color(palette::line_strong(cx)),
    };
    ui::DropdownMenuItem::new(SharedString::from(format!("guide-todo-{}", todo.channel_id)), cx)
        .min_h(px(TODO_HEIGHT))
        .px_3()
        .py_2()
        .gap_3()
        .squircle(RADIUS_MD)
        .aria_label(format!("{}, {status}", todo.title))
        .child(emoji_tile(todo.emoji.as_ref(), cx))
        .child(
            ui::col().min_h_0()
                .flex_1()
                .child(ui::line(todo.title.clone()).font_weight(FontWeight::SEMIBOLD).text_color(title_ink))
                .child(ui::line(name).text_size(ui::TEXT_DETAIL).text_color(palette::muted(cx))),
        )
        .child(state)
        .when_some(channel, |row, channel| row.on_click(cx.listener(move |this, _, window, cx| this.open_channel(channel.clone(), window, cx))))
}

// lint-allow(custom-component): ui::ItemMedia::icon only holds a glyph, not an emoji's image or text
fn emoji_tile(emoji: Option<&OptionEmoji>, cx: &mut Context<Waffle>) -> impl IntoElement + use<> {
    let tile = ui::row().size_9().flex_none().squircle(RADIUS_SM).bg(palette::surface(Level::Raised, cx)).justify_center();
    match (emoji.and_then(OptionEmoji::url), emoji.and_then(|e| e.name.clone())) {
        (Some(url), _) => tile.child(img(url).size_5()),
        (None, Some(name)) => tile.text_size(ui::TEXT_LG).child(name),
        (None, None) => tile.text_color(palette::faint(cx)).child(Icon::new(Glyph::Hashtag).size(ui::ICON_LG)),
    }
}

fn resource_card(ix: usize, channel: &Channel, title: &str, description: Option<String>, cx: &mut Context<Waffle>) -> impl IntoElement + use<> {
    let (group, channel) = (palette::surface(Level::Group, cx), channel.clone());
    let hover = ui::mix(group, palette::strong(cx), 0.04);
    ui::pressable(div().id(("guide-resource", ix)), 0.98)
        .p_3p5()
        .flex()
        .flex_col()
        .gap_1p5()
        .squircle(ui::RADIUS_LG)
        .bg(group)
        .hover(move |s| s.bg(hover))
        .cursor_pointer()
        .child(div().font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)).child(title.to_owned()))
        .children(description.map(|d| div().text_size(ui::TEXT_DETAIL).line_height(ui::LINE_DETAIL).text_color(palette::muted(cx)).child(d)))
        .on_click(cx.listener(move |this, _, window, cx| this.open_channel(channel.clone(), window, cx)))
}

fn guide_skeleton(_cx: &mut Context<Waffle>) -> impl IntoElement + use<> {
    ui::col()
        .gap_3()
        .child(ui::Skeleton::new("guide-skeleton-welcome").radius(RADIUS_LG).h(px(SKELETON_WELCOME)).w_full())
        .child(ui::Skeleton::new("guide-skeleton-todos").radius(RADIUS_LG).h(px(SKELETON_TODOS)).w_full())
}

fn guide_failed(guild_id: String, error: String, cx: &mut Context<Waffle>) -> impl IntoElement + use<> {
    ui::Empty::new("guide-failed", Mood::Idle, "Couldn't load the Server Guide", error, cx).child(ui::Button::new("guide-retry").variant(ui::ButtonVariant::Secondary).child("Try again").on_click(cx.listener(move |this, _, _, cx| {
        this.join.welcome.remove(&guild_id);
        this.fetch_welcome(&guild_id, cx);
        this.redraw(crate::part::Column::Main, cx);
    })))
}

// guide: the page with one to-do done. guide-done: every to-do done. guide-channel: #general with its CHAT
// to-do bar. guide-next: a done VIEW to-do's channel showing what's next.
pub fn demo(waffle: &mut Waffle, scene: &str, window: &mut Window, cx: &mut Context<Waffle>) {
    if let Some(guild) = waffle.guilds.iter_mut().find(|g| g.id == "1") {
        guild.me.pending = false;
    }
    let channel = |waffle: &Waffle, id: &str| waffle.guilds.iter().find(|g| g.id == "1").and_then(|g| find_channel(g, id)).cloned();
    match scene {
        "guide-done" => {
            waffle.join.done_actions.insert("1".into(), ["general", "media", "long"].map(str::to_owned).into());
            waffle.open_guild_page(GuildPage::Guide, cx);
        }
        "guide-channel" => {
            waffle.join.done_actions.insert("1".into(), HashSet::new());
            if let Some(general) = channel(waffle, "general") {
                waffle.open_channel(general, window, cx);
            }
        }
        "guide-next" => {
            waffle.join.done_actions.insert("1".into(), HashSet::new());
            waffle.feeds.insert("media".into(), crate::Feed { loaded: true, ..Default::default() });
            if let Some(media) = channel(waffle, "media") {
                waffle.open_channel(media, window, cx);
            }
        }
        _ => {
            waffle.join.done_actions.insert("1".into(), ["media".to_owned()].into());
            waffle.open_guild_page(GuildPage::Guide, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn action(channel_id: &str) -> MemberAction {
        MemberAction { channel_id: channel_id.into(), kind: ActionKind::View, title: channel_id.into(), description: None, emoji: None }
    }

    #[test]
    fn progress_counts_done_todos_and_next_is_the_first_undone() {
        let actions = [action("a"), action("b"), action("c")];
        let todos: Vec<&MemberAction> = actions.iter().collect();
        let done: HashSet<String> = ["b".to_owned(), "elsewhere".to_owned()].into();
        assert_eq!(progress(&todos, &done), (1, 3));
        assert_eq!(next_todo(&todos, &done).map(|t| t.channel_id.as_str()), Some("a"));
        let all: HashSet<String> = ["a", "b", "c"].map(str::to_owned).into();
        assert_eq!(progress(&todos, &all), (3, 3));
        assert!(next_todo(&todos, &all).is_none());
    }
}
