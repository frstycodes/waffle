// A message's header: who wrote it with the marks beside their name, and when.
use super::*;
use crate::ui::Icon;

#[derive(Clone)]
pub(crate) enum RoleIcon {
    Picture(String),
    Emoji(String),
}

// A role shown by its icon, which opens the role's card.
#[derive(Clone)]
pub(crate) struct RoleMark {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) icon: RoleIcon,
}

// What the server says about an author, drawn beside their name (tables.rs works it out).
#[derive(Clone, Default)]
pub(crate) struct AuthorMarks {
    // Their highest role that has an icon.
    pub(crate) role_icon: Option<RoleMark>,
    // Their name's colours when the role that colours it is a gradient.
    pub(crate) gradient: Rc<[Hsla]>,
    // Their highest linked role this channel names.
    pub(crate) linked: Option<crate::discord::Role>,
    pub(crate) newcomer: bool,
    // Only for someone who can time people out.
    pub(crate) timed_out: bool,
}

// The author, the time, and a pin when pinned.
pub(crate) fn message_head(message: &Message, ctx: &Rc<RowContext>, cx: &App) -> impl IntoElement + use<> {
    // GAP: gpui text reports no baseline to taffy, so `items_baseline` would line up box bottoms and
    // lift the name. One line box, centred, with the smaller time nudged 1px, shares a baseline.
    ui::row()
        .gap_2()
        .line_height(px(ctx.name_line()))
        .child(author(message, ctx, cx))
        .when(message.silent(), |h| h.child(silent_mark(&message.id, cx)))
        .child(stamp(&message.id, &message.timestamp, cx).relative().top_px())
        .children(game_mark(message, ctx, cx))
        .when(message.pinned, |h| h.child(div().flex_none().self_center().text_color(palette::muted(cx)).child(Icon::new(Glyph::Pin).size(ui::ICON_SM))))
}

// A message someone sent from inside a game: a controller, and which game on hover.
pub(super) fn game_mark(message: &Message, ctx: &RowContext, cx: &App) -> Option<Stateful<Div>> {
    let name = message.sent_by_game().then(|| ctx.games.get(message.application_id.as_deref()?))?;
    let tip = name.map_or_else(|| "This message was sent from a game.".to_owned(), |name| format!("This message was sent from the game {name}."));
    Some(mark("from-game", &message.id, Icon::new(Glyph::Game).size(ui::ICON_SM).text_color(palette::faint(cx)), tip))
}

// Called as the message is drawn: the game's name, when nothing has said it yet.
pub(super) fn ask_game(message: &Message, ctx: &RowContext, cx: &mut App) {
    let Some(app_id) = message.application_id.clone().filter(|id| message.sent_by_game() && !ctx.games.contains_key(id)) else { return };
    let this = ctx.this.clone();
    cx.defer(move |cx| _ = this.update(cx, |this, cx| this.fetch_app(&app_id, cx)));
}

// A header's time, its full date on hover.
pub(super) fn stamp(id: &str, timestamp: &str, cx: &App) -> Stateful<Div> {
    let time = div().id(SharedString::from(format!("stamp-{id}"))).flex_none().whitespace_nowrap().text_size(ui::TEXT_XS).text_color(palette::faint(cx));
    times::dated(time, timestamp).child(format_stamp(timestamp))
}

// A crosspost's author is its source server, whose card opens instead of the webhook's profile.
pub(super) fn author_trigger(id: String, message: &Message, ctx: &Rc<RowContext>) -> Stateful<Div> {
    crate::announcements::source_trigger(id.clone(), message, ctx.this.clone()).unwrap_or_else(|| profile_trigger(id, &message.author, ctx))
}

// The name in its display-name style (unless those are off) and its role colour or dot, per Role colors,
// then the marks and tags beside it.
pub(super) fn author(message: &Message, ctx: &Rc<RowContext>, cx: &App) -> Div {
    let (ink, dot) = ctx.role_marks(&message.author.id);
    let name = ctx.name_of(&message.author);
    let style = message.author.name_style.as_ref().filter(|_| ctx.name_styles);
    let styled = ctx.style_ground.zip(style).map(|(ground, style)| {
        // Plain until the message is hovered, as Discord's feed is.
        let show = if ctx.hovers(message) { crate::profile::NameShow::Playing(format!("name-effect-{}", message.id).into()) } else { crate::profile::NameShow::Plain };
        crate::profile::styled_name(&name, Some(style), ground, show)
    });
    let plain = styled.is_none();
    let marks = ctx.author_marks.get(&message.author.id);
    let stops = marks.map(|m| m.gradient.clone()).filter(|stops| !stops.is_empty());
    let ink = ink.unwrap_or(palette::strong(cx));
    let words = match (styled, stops.clone().filter(|_| ctx.role_style == RoleStyle::InNames)) {
        (Some(styled), _) => styled.into_any_element(),
        (None, Some(stops)) => gradient_name(SharedString::from(format!("name-sheen-{}", message.id)), name.into(), stops, ctx.hovers(message), cx),
        (None, None) => name.into_any_element(),
    };
    ui::row()
        .gap_2()
        .when(marks.is_some_and(|m| m.timed_out), |h| {
            h.child(mark("timed-out", &message.id, Icon::new(Glyph::Timer).size(ui::ICON_MD).text_color(palette::danger_ink(cx)), "This is only visible to moderators and indicates this user is timed out."))
        })
        .child(
            crate::name_fonts::styled(author_trigger(format!("name-{}", message.id), message, ctx).min_w_0().when(plain, |n| n.truncate()).text_size(px(ctx.font_size)).font_weight(FontWeight::MEDIUM), style)
                .text_color(ink)
                .hover(|s| s.underline())
                .child(words),
        )
        .children(dot.map(|dot| role_dot(stops.as_deref().unwrap_or(&[dot]))))
        .children(marks.and_then(|m| m.role_icon.as_ref()).map(|role| role_badge(&message.id, role, ctx.this.clone())))
        .when(marks.is_some_and(|m| m.newcomer) && !message.author.bot, |h| {
            h.child(newcomer_mark(message, ctx, cx))
        })
        .children(message.author.tag.as_ref().map(|tag| crate::profile::tag_chip(tag, &message.id, ctx.this.clone())))
        .children(author_tag(message, ctx, cx))
        .children(marks.and_then(|m| m.linked.as_ref()).map(|role| linked_role::chip(role, &message.author, &message.id, ctx.this.clone(), cx)))
}

pub(super) fn role_face(icon: RoleIcon) -> AnyElement {
    match icon {
        RoleIcon::Picture(url) => img(url).size_5().into_any_element(),
        RoleIcon::Emoji(emoji) => emoji_face(&Emoji::unicode(&emoji), ROLE_EMOJI, ROLE_EMOJI),
    }
}

// A role icon's emoji, beside the 20px pictures.
const ROLE_EMOJI: f32 = 16.;

// A newcomer's leaf: what it means on hover, a card to say hi from on click.
fn newcomer_mark(message: &Message, ctx: &RowContext, cx: &App) -> Stateful<Div> {
    let (this, user) = (ctx.this.clone(), message.author.clone());
    let bounds = Rc::new(Cell::new(None));
    let measured = bounds.clone();
    mark("newcomer", &message.id, Icon::new(Glyph::Leaf).size(ui::ICON_MD).text_color(palette::positive_ink(cx)), "I'm new here, say hi!")
        .relative()
        .cursor_pointer()
        .child(gpui_kit::canvas(move |b, _, _| measured.set(Some(b)), |_, _, _, _| {}).absolute().size_full())
        .on_click(move |event, _, cx| {
            cx.stop_propagation();
            let at = bounds.get().map_or(event.position(), crate::role_popout::beside);
            this.update(cx, |this, cx| this.open_newcomer(user.clone(), at, cx)).ok();
        })
}

fn mark(kind: &'static str, id: &str, face: impl IntoElement, tip: impl Into<SharedString>) -> Stateful<Div> {
    div().id(SharedString::from(format!("{kind}-{id}"))).flex_none().self_center().tooltip(ui::Tooltip::text(tip)).child(face)
}

// What kind of account this is, where it isn't a person's: beside a message's author and in the member list.
pub(crate) fn account_tag(user: &crate::discord::User, key: &str) -> Option<AnyElement> {
    let tag = |label: &'static str| ui::Badge::new(label).variant(ui::BadgeVariant::Accent);
    match () {
        _ if user.official => Some(mark("official", key, tag("OFFICIAL").icon(Glyph::Checkmark), "Official Discord Message").into_any_element()),
        _ if user.verified_bot => Some(mark("verified", key, tag("APP").icon(Glyph::Checkmark), "Verified App").into_any_element()),
        _ if user.bot => Some(tag("APP").into_any_element()),
        _ => None,
    }
}

// What kind of author this is, where it isn't a plain member.
fn author_tag(message: &Message, ctx: &RowContext, cx: &App) -> Option<AnyElement> {
    let tag = |label: &'static str| ui::Badge::new(label).variant(ui::BadgeVariant::Accent);
    let tipped = |kind: &'static str, badge: ui::Badge, tip: &'static str| mark(kind, &message.id, badge, tip).into_any_element();
    let author = &message.author;
    match () {
        _ if crate::announcements::is_crosspost(message) => Some(crate::announcements::server_tag(message, cx).into_any_element()),
        _ if author.official || author.bot => account_tag(author, &message.id),
        _ if ctx.original_poster.as_ref() == Some(&author.id) => Some(tipped("op", tag("OP"), "Original Poster")),
        _ => None,
    }
}

// @silent's sleeping bell beside the name.
pub(super) fn silent_mark(id: &str, cx: &App) -> impl IntoElement + use<> {
    div()
        .id(SharedString::from(format!("silent-{id}")))
        .flex_none()
        .self_center()
        .text_color(palette::faint(cx))
        .tooltip(ui::Tooltip::text("This is a @silent message."))
        .child(Icon::new(Glyph::BellZ).size(ui::ICON_MD))
}

// Clicking an avatar or name opens their profile popout at the pointer, as in Discord;
// Shift+click puts their @name in the message box.
pub(crate) fn profile_trigger(id: String, user: &User, ctx: &Rc<RowContext>) -> Stateful<Div> {
    let (this, user) = (ctx.this.clone(), user.clone());
    let (menu_this, menu_user) = (this.clone(), user.clone());
    // lint-allow(unreachable-click): ui::pressable would put two more Tab stops on every message, ahead of the controls that act on it
    div()
        .id(SharedString::from(id))
        .cursor_pointer()
        .on_click(move |event, window, cx| {
            cx.stop_propagation();
            let at = event.position();
            this.update(cx, |this, cx| match event.modifiers().shift {
                true => this.mention_user(&user, window, cx),
                false => this.open_profile(user.clone(), at, cx),
            })
            .ok();
        })
        // The author's menu, not the message's: Discord stops the click here.
        .on_mouse_down(gpui_kit::MouseButton::Right, move |event, _, cx| {
            cx.stop_propagation();
            let at = event.position;
            menu_this.update(cx, |this, cx| this.open_author_menu(menu_user.clone(), at, cx)).ok();
        })
}
