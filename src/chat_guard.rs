// What the composer becomes when you can't send (design/explore-chat-guard.html): a locked card in place of
// the input row, and slowmode's chip, countdown and queued send. The draft is never touched, so it comes
// back when the guard lifts.
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use chrono::{DateTime, Local, Utc};
use gpui_kit::{AnyElement, Context, Div, FontWeight, HighlightStyle, Hsla, SharedString, Stateful, StyledText, Task, Window, component::{ActiveTheme, tooltip::Tooltip}, div, prelude::*, px};

use crate::ui::Icon;
use crate::{
    Waffle,
    discord::{Channel, ChannelKind, Guild, Relation, Relationship, is_unmade, perm, unmade_id},
    icons::Glyph,
    palette,
    ui::{self},
};

mod verification;
use verification::Gate;

// The locked card's vertical padding and its detail line's height.
const LOCKED_PAD_Y: f32 = 9.;
const LOCKED_DETAIL_LINE: f32 = 17.;

// Why you can't send in the open channel, in precedence order.
#[derive(Clone, Debug, PartialEq)]
pub enum Guard {
    Blocked { user_id: String, name: String },
    TimedOut(DateTime<Utc>),
    // `roles`: (name, colour) of up to every role that may post, highest first.
    NoPermission { channel: String, roles: Vec<(String, u32)> },
    // A server you're only looking around in.
    Preview,
    // The server's verification level.
    Unverified(Gate),
    // A thread only moderators can write in, or reopen.
    Locked(&'static str),
}

pub fn guard(channel: &Channel, guild: Option<&Guild>, me: &str, relationships: &[Relationship], now: DateTime<Utc>) -> Option<Guard> {
    let Some(guild) = guild else {
        let user = channel.recipient.as_ref()?;
        let blocked = relationships.iter().any(|r| r.kind == Relation::Blocked && r.user.id == user.id);
        return blocked.then(|| Guard::Blocked { user_id: user.id.clone(), name: user.name.clone() });
    };
    if guild.previewing {
        return Some(Guard::Preview);
    }
    if let Some(until) = guild.timed_out_until.filter(|until| *until > now) {
        return Some(Guard::TimedOut(until));
    }
    if guild.can_send(me, channel) {
        return None;
    }
    if channel.thread.as_ref().is_some_and(|t| t.locked) {
        return Some(Guard::NoPermission { channel: channel.name.clone(), roles: Vec::new() });
    }
    let roles = guild.posting_roles(channel).into_iter().map(|r| (r.name.clone(), r.color)).collect();
    Some(Guard::NoPermission { channel: channel.name.clone(), roles })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Slowmode {
    Interval(u32),
    Immune(u32),
    Counting { interval: u32, left: Duration },
}

// `ready_at`: when our last send here lets us send again.
pub fn slowmode(channel: &Channel, guild: &Guild, me: &str, ready_at: Option<Instant>, now: Instant) -> Option<Slowmode> {
    let interval = channel.props.slowmode;
    if interval == 0 || !matches!(channel.kind, ChannelKind::Text | ChannelKind::Thread | ChannelKind::Forum) {
        return None;
    }
    if guild.channel_permissions(me, channel) & perm::BYPASS_SLOWMODE != 0 {
        return Some(Slowmode::Immune(interval));
    }
    match ready_at.map(|at| at.saturating_duration_since(now)).filter(|left| !left.is_zero()) {
        Some(left) => Some(Slowmode::Counting { interval, left }),
        None => Some(Slowmode::Interval(interval)),
    }
}

// A draft waiting in its channel, and the `ready_at` it waits on.
#[derive(Clone, Debug)]
struct Queued {
    channel_id: String,
    clock: String,
}

// What a channel's countdown is kept under: threads started in a channel count together, under a key that is no
// channel's own.
fn clock_key(channel: &Channel) -> std::borrow::Cow<'_, str> {
    match channel.parent_id.as_deref().filter(|_| is_unmade(&channel.id)) {
        Some(parent) => unmade_id(parent).into(),
        None => channel.id.as_str().into(),
    }
}

// Slowmode countdowns and the one queued send, with the tasks that move them along.
#[derive(Default)]
pub struct GuardClock {
    ready_at: HashMap<String, Instant>,
    // The draft that sends itself when its countdown ends.
    queued: Option<Queued>,
    ticking: bool,
    timeout_wake: Option<(DateTime<Utc>, Task<()>)>,
}

impl Waffle {
    pub(crate) fn composer_guard(&self) -> Option<Guard> {
        let (channel, me) = (self.compose_channel()?, self.me.as_ref()?);
        match guard(channel, self.guild(), &me.id, &self.relationships, Utc::now()) {
            // Another copy of the thread may not know of the lock yet: that never opens the box.
            Some(denied @ Guard::NoPermission { .. }) if channel.thread.as_ref().is_some_and(|t| t.locked) => Some(self.thread_notice(channel).map_or(denied, |n| Guard::Locked(n.text))),
            None => self.verification_gate().map(Guard::Unverified),
            guard => guard,
        }
    }

    // The open composer's slowmode and when it lets you send. A thread that isn't made yet waits on its channel's:
    // Discord counts starting threads apart from sending messages.
    fn open_slowmode(&self) -> Option<(Slowmode, Option<Instant>)> {
        let (channel, me, guild) = (self.compose_channel()?, self.me.as_ref()?, self.guild()?);
        let ready_at = self.guard.ready_at.get(clock_key(channel).as_ref()).copied();
        let channel = match is_unmade(&channel.id) {
            true => guild.channel(channel.parent_id.as_deref()?)?,
            false => channel,
        };
        Some((slowmode(channel, guild, &me.id, ready_at, Instant::now())?, ready_at))
    }

    pub(crate) fn counting_down(&self) -> bool {
        matches!(self.open_slowmode(), Some((Slowmode::Counting { .. }, _)))
    }

    pub(crate) fn slowmode_sent(&mut self, channel_id: &str, cx: &mut Context<Self>) {
        if let Some(wait) = self.slowmode_wait(channel_id) {
            self.start_countdown(channel_id, wait, cx);
        }
    }

    /// A thread was started in `parent_id`: the next one there waits as long as a message would.
    pub(crate) fn slowmode_thread_started(&mut self, parent_id: &str, cx: &mut Context<Self>) {
        if let Some(wait) = self.slowmode_wait(parent_id) {
            self.start_countdown(&unmade_id(parent_id), wait, cx);
        }
    }

    fn slowmode_wait(&self, channel_id: &str) -> Option<Duration> {
        let me = self.me.as_ref()?;
        let (guild, channel) = self.guilds.iter().find_map(|g| Some((g, g.channel(channel_id)?)))?;
        match slowmode(channel, guild, &me.id, None, Instant::now())? {
            Slowmode::Interval(interval) => Some(Duration::from_secs(interval.into())),
            Slowmode::Immune(_) | Slowmode::Counting { .. } => None,
        }
    }

    pub(crate) fn start_countdown(&mut self, channel_id: &str, left: Duration, cx: &mut Context<Self>) {
        self.guard.ready_at.insert(channel_id.to_owned(), Instant::now() + left);
        self.start_slowmode_ticker(cx);
    }

    // Enter while the countdown runs: the draft stays and sends itself when it ends.
    pub(crate) fn hold_for_slowmode(&mut self, channel_id: &str, cx: &mut Context<Self>) -> bool {
        if !self.counting_down() {
            return false;
        }
        let clock = self.compose_channel().map_or_else(|| channel_id.to_owned(), |c| clock_key(c).into_owned());
        self.guard.queued = Some(Queued { channel_id: channel_id.to_owned(), clock });
        self.redraw_main(cx);
        true
    }

    fn start_slowmode_ticker(&mut self, cx: &mut Context<Self>) {
        if self.guard.ticking {
            return;
        }
        self.guard.ticking = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                if !this.update(cx, |this, cx| this.tick_slowmode(cx)).unwrap_or(false) {
                    break;
                }
            }
        })
        // lint-allow(detached-task): the loop ends itself when tick_slowmode says the countdowns are done, or when the app is gone
        .detach();
    }

    // One second on: ended countdowns go, a queued draft whose countdown ended sends. False stops the ticker.
    fn tick_slowmode(&mut self, cx: &mut Context<Self>) -> bool {
        let now = Instant::now();
        self.guard.ready_at.retain(|_, at| *at > now);
        let due = self.guard.queued.take_if(|q| !self.guard.ready_at.contains_key(&q.clock));
        if let Some(queued) = due {
            let id = queued.channel_id.clone();
            let on_screen = [self.channel.as_ref(), self.thread_in_pane()].into_iter().flatten().any(|c| c.id == id);
            if on_screen {
                let (this, main) = (cx.weak_entity(), self.main_window);
                // The main window's root is this view, so it can only be borrowed once this update ends.
                cx.defer(move |cx| {
                    main.update(cx, |_, window, cx| this.update(cx, |this, cx| this.submit_queued(&id, window, cx))).ok();
                });
            } else {
                // Its channel isn't open: the draft waits there, and sends once you're back.
                self.guard.queued = Some(queued);
            }
        }
        // The chip and the queued bar sit in the composer, the main column's.
        self.redraw_main(cx);
        self.guard.ticking = !self.guard.ready_at.is_empty();
        self.guard.ticking
    }

    // Sends the draft queued in `channel_id`, then puts back whichever composer was in use.
    fn submit_queued(&mut self, channel_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let was = self.compose_thread.is_some();
        self.use_compose(self.channel.as_ref().is_none_or(|c| c.id != channel_id), cx);
        if self.compose_channel().is_some_and(|c| c.id == channel_id) {
            self.submit(false, window, cx);
        }
        self.use_compose(was, cx);
    }

    // A queued draft whose countdown ended while another channel was open goes now.
    pub(crate) fn release_queued(&mut self, cx: &mut Context<Self>) {
        if self.guard.queued.is_some() {
            self.start_slowmode_ticker(cx);
        }
    }

    fn cancel_queued(&mut self, cx: &mut Context<Self>) {
        self.guard.queued = None;
        self.redraw_main(cx);
    }

    // Redraws as the minutes left change, and once more when the timeout ends, which lifts the guard.
    fn wake_for_timeout(&mut self, until: DateTime<Utc>, cx: &mut Context<Self>) {
        if self.guard.timeout_wake.as_ref().is_some_and(|(at, _)| *at == until) {
            return;
        }
        let task = cx.spawn(async move |this, cx| {
            loop {
                let left = (until - Utc::now()).to_std().unwrap_or_default();
                let step = match left.as_millis() % 60_000 {
                    0 => Duration::from_secs(60),
                    ms => Duration::from_millis(ms as u64),
                };
                cx.background_executor().timer(step.min(left)).await;
                if this.update(cx, |this, cx| this.redraw_main(cx)).is_err() || left <= step {
                    break;
                }
            }
        });
        self.guard.timeout_wake = Some((until, task));
    }

    // The locked card's row, in place of the input row; None while you can send.
    pub(crate) fn locked_row(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let guard = self.composer_guard()?;
        let (strong, muted) = (palette::strong(cx), palette::muted(cx));
        let (glyph, title, detail, action): (Glyph, String, StyledText, Option<AnyElement>) = match guard {
            Guard::Blocked { user_id, name } => {
                let unblock = ui::Button::new("guard-unblock").variant(ui::ButtonVariant::Secondary).child("Unblock").on_click(cx.listener(move |this, _, _, cx| this.drop_relation(&user_id, cx)));
                (Glyph::Prohibit, format!("You blocked {name}"), StyledText::new("Neither of you can message the other."), Some(unblock.into_any_element()))
            }
            Guard::TimedOut(until) => {
                self.wake_for_timeout(until, cx);
                let left = (until - Utc::now()).to_std().unwrap_or_default();
                let detail = format!("{}. You can still read along, and your draft is kept.", time_left(left));
                (Glyph::Timer, format!("You're timed out until {}", until_label(until.with_timezone(&Local), Local::now())), StyledText::new(detail), None)
            }
            Guard::Unverified(gate) => {
                let left = gate.until().map(|until| {
                    self.wake_for_timeout(until, cx);
                    time_left((until - Utc::now()).to_std().unwrap_or_default())
                });
                (Glyph::Shield, gate.says(), StyledText::new(left.unwrap_or_else(|| "Your draft is kept.".into())), self.gate_button(gate, cx))
            }
            Guard::Preview => {
                let join = self.join_previewed_button("guard-join", cx);
                (Glyph::Eye, "You are in preview mode.".to_owned(), StyledText::new("Join this server to talk."), Some(join.into_any_element()))
            }
            Guard::Locked(why) => (Glyph::HashtagLock, why.to_owned(), StyledText::new("You can still read along."), None),
            Guard::NoPermission { channel, roles } => {
                let dark = cx.theme().is_dark();
                let parts = posting_parts(&roles);
                (Glyph::HashtagLock, format!("You can't send messages in #{channel}"), role_line(&parts, |color| role_color(color, strong, dark)), None)
            }
        };
        let row = ui::row()
            .min_h_12()
            .pl_3p5()
            .pr_2()
            .gap_2p5()
            .text_color(muted)
            .child(div().flex_none().child(Icon::new(glyph).size(ui::ICON_XL)))
            .child(
                ui::col().min_h_0()
                    .flex_1()
                    .py(px(LOCKED_PAD_Y))
                    .gap_0p5()
                    .child(div().text_size(ui::TEXT_SM).font_weight(FontWeight::SEMIBOLD).text_color(strong).child(title))
                    .child(div().text_size(ui::TEXT_XS).line_height(px(LOCKED_DETAIL_LINE)).child(detail)),
            )
            .children(action);
        Some(row.into_any_element())
    }

    // The faint chip before the pickers: the interval, the countdown after a send, or Immune.
    pub(crate) fn slowmode_timer(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let (state, ready_at) = self.open_slowmode()?;
        let (ink, label): (Hsla, SharedString) = match state {
            Slowmode::Interval(interval) => (palette::faint(cx), interval_label(interval).into()),
            Slowmode::Immune(_) => (palette::faint(cx), "Immune".into()),
            Slowmode::Counting { left, .. } => (palette::muted(cx), crate::call::clock(ceil_secs(left)).into()),
        };
        let chip = ui::row()
            .id("slowmode")
            .flex_none()
            .h_8()
            .px_1p5()
            .gap_1()
            .whitespace_nowrap()
            .text_size(ui::TEXT_XS)
            .font_weight(FontWeight::SEMIBOLD)
            .font_features(crate::call::tabular())
            .text_color(ink)
            .child(Icon::new(Glyph::Timer).size(ui::ICON_MD))
            .child(label)
            .tooltip(move |window, cx| {
                Tooltip::element(move |_, cx| {
                    let left = ready_at.map(|at| at.saturating_duration_since(Instant::now()));
                    let (title, detail) = slowmode_tip(state, left);
                    ui::col().child(title).child(div().text_size(ui::TEXT_XS).text_color(palette::muted(cx)).child(detail))
                })
                .build(window, cx)
            });
        Some(chip)
    }

    // "Sends when slowmode ends, in 1:58", in the reply bar's slot; X cancels and keeps the draft.
    pub(crate) fn queued_bar(&self, cx: &mut Context<Self>) -> Option<Div> {
        let channel = self.compose_channel()?;
        if self.guard.queued.as_ref().is_none_or(|q| q.channel_id != channel.id) {
            return None;
        }
        let Some((Slowmode::Counting { left, .. }, _)) = self.open_slowmode() else { return None };
        let accent = palette::accent_ink(cx);
        let clock = crate::call::clock(ceil_secs(left));
        let label = StyledText::new(format!("Sends when slowmode ends, in {clock}")).with_highlights([(
            "Sends when slowmode ends, in ".len().."Sends when slowmode ends, in ".len() + clock.len(),
            HighlightStyle { color: Some(palette::strong(cx)), font_weight: Some(FontWeight::SEMIBOLD), ..Default::default() },
        )]);
        let bar = crate::chat::bar_row(cx)
            .child(div().flex_none().text_color(accent).child(Icon::new(Glyph::Clock).size(ui::ICON_MD)))
            .child(crate::chat::bar_label(label).font_features(crate::call::tabular()))
            .child(ui::Button::new("cancel-queued").variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconXs).icon(Glyph::X).tooltip_text("Cancel").on_click(cx.listener(|this, _, _, cx| this.cancel_queued(cx))));
        Some(bar)
    }
}

fn ceil_secs(left: Duration) -> u64 {
    left.as_millis().div_ceil(1000) as u64
}

fn plural(n: u64, unit: &str) -> String {
    match n {
        1 => format!("1 {unit}"),
        n => format!("{n} {unit}s"),
    }
}

// The chip's interval: "30s", "2m", "1h", "1h 30m".
pub fn interval_label(secs: u32) -> String {
    let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    let parts = [(h, "h"), (m, "m"), (s, "s")];
    parts.iter().filter(|(n, _)| *n > 0).map(|(n, unit)| format!("{n}{unit}")).collect::<Vec<_>>().join(" ")
}

// "One message every 2 minutes", "every minute", "every 90 seconds".
pub fn interval_words(secs: u32) -> String {
    let (n, unit) = match secs {
        s if s % 3600 == 0 => (s / 3600, "hour"),
        s if s % 60 == 0 => (s / 60, "minute"),
        s => (s, "second"),
    };
    match n {
        1 => format!("One message every {unit}"),
        n => format!("One message every {n} {unit}s"),
    }
}

fn slowmode_tip(state: Slowmode, left: Option<Duration>) -> (String, String) {
    match state {
        Slowmode::Interval(interval) => ("Slowmode is on".into(), interval_words(interval)),
        Slowmode::Immune(interval) => ("Slowmode is on, but you're immune".into(), interval_words(interval)),
        Slowmode::Counting { interval, left: at_render } => {
            let left = ceil_secs(left.unwrap_or(at_render));
            (format!("You can send again in {}", crate::call::clock(left)), format!("Slowmode: {}", interval_words(interval).to_lowercase()))
        }
    }
}

// "52 minutes left", rounded up so it never reads 0 while the timeout runs.
pub fn time_left(left: Duration) -> String {
    let minutes = left.as_secs().div_ceil(60).max(1);
    match minutes {
        m if m < 60 => format!("{} left", plural(m, "minute")),
        m if m < 48 * 60 => format!("{} left", plural(m.div_ceil(60), "hour")),
        m => format!("{} left", plural(m.div_ceil(24 * 60), "day")),
    }
}

// "10:41 PM" today, "Nov 24 at 10:41 PM" on another day.
fn until_label(until: DateTime<Local>, now: DateTime<Local>) -> String {
    let time = crate::chat::clock(&until.to_rfc3339());
    match until.date_naive() == now.date_naive() {
        true => time,
        false => format!("{} at {time}", until.format("%b %-d")),
    }
}

// The no-permission line as (text, role colour) runs: "Only " Moderators " and " Organisers " can post here.",
// up to two roles named, then "and N more".
pub fn posting_parts(roles: &[(String, u32)]) -> Vec<(String, Option<u32>)> {
    let text = |s: &str| (s.to_owned(), None);
    let role = |(name, color): &(String, u32)| (name.clone(), Some(*color));
    let mut parts = vec![text("Only ")];
    match roles {
        [] => return vec![text("Only some members can post here.")],
        [one] => parts.push(role(one)),
        [a, b] => parts.extend([role(a), text(" and "), role(b)]),
        [a, b, rest @ ..] => parts.extend([role(a), text(", "), role(b), text(&format!(" and {} more", rest.len()))]),
    }
    parts.push(text(" can post here."));
    parts
}

fn role_color(color: u32, plain: Hsla, dark: bool) -> Hsla {
    match color {
        0 => plain,
        c => palette::role_ink(c, dark),
    }
}

fn role_line(parts: &[(String, Option<u32>)], ink: impl Fn(u32) -> Hsla) -> StyledText {
    let mut text = String::new();
    let mut runs = Vec::new();
    for (part, color) in parts {
        let start = text.len();
        text.push_str(part);
        if let Some(color) = color {
            runs.push((start..text.len(), HighlightStyle { color: Some(ink(*color)), font_weight: Some(FontWeight::SEMIBOLD), ..Default::default() }));
        }
    }
    StyledText::new(text).with_highlights(runs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discord::{Overwrite, Role, User, VIEW_CHANNEL};

    fn role(id: &str, position: i64, permissions: u64) -> Role {
        Role { id: id.into(), name: id.into(), color: 0, position, permissions, managed: false, mentionable: false, icon: None, linked: false, second_color: None, third_color: None, unicode_emoji: None, subscription: None }
    }

    fn text_channel(slowmode: u32, overwrites: Vec<Overwrite>) -> Channel {
        let mut channel = crate::discord::parse_channel(&serde_json::json!({ "id": "c", "name": "general", "type": 0, "rate_limit_per_user": slowmode }), "g").unwrap();
        channel.overwrites = overwrites;
        channel
    }

    #[test]
    fn starting_threads_counts_apart_from_sending() {
        let parent = text_channel(30, Vec::new());
        let thread = |id: &str| Channel { id: unmade_id(id), parent_id: Some("c".into()), ..parent.clone() };
        assert_eq!(clock_key(&parent), "c");
        assert_ne!(clock_key(&thread("c")), "c");
        assert_eq!(clock_key(&thread("c")), clock_key(&thread("message")), "one from a message waits on the same clock");
    }

    fn guild(everyone: u64, roles: Vec<Role>, mine: &[&str], channel: Channel) -> Guild {
        let mut all = vec![role("g", 0, everyone)];
        all.extend(roles);
        Guild {
            id: "g".into(),
            name: "g".into(),
            channels: vec![channel],
            roles: all,
            owner_id: Some("owner".into()),
            my_roles: mine.iter().map(|r| r.to_string()).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn a_server_you_are_looking_around_in_is_read_only() {
        let channel = text_channel(0, Vec::new());
        let mut open = guild(crate::discord::VIEW_CHANNEL | perm::SEND_MESSAGES | perm::READ_MESSAGE_HISTORY, Vec::new(), &[], channel.clone());
        assert_eq!(guard(&channel, Some(&open), "me", &[], Utc::now()), None);
        open.previewing = true;
        assert_eq!(guard(&channel, Some(&open), "me", &[], Utc::now()), Some(Guard::Preview));
        assert!(open.can_view("me", &channel) && !open.can("me", perm::SEND_MESSAGES));
    }

    fn deny_everyone_send() -> Overwrite {
        Overwrite { id: "g".into(), allow: 0, deny: perm::SEND_MESSAGES, member: false }
    }

    #[test]
    fn guard_order_is_blocked_then_timeout_then_permission() {
        let now = Utc::now();
        let mira = User { id: "mira".into(), name: "Mira".into(), ..Default::default() };
        let mut dm = text_channel(0, Vec::new());
        dm.recipient = Some(mira.clone());
        let blocked = [Relationship { user: mira, kind: Relation::Blocked, since: None, ..Default::default() }];
        assert_eq!(guard(&dm, None, "me", &blocked, now), Some(Guard::Blocked { user_id: "mira".into(), name: "Mira".into() }));
        assert_eq!(guard(&dm, None, "me", &[], now), None);

        let channel = text_channel(0, vec![deny_everyone_send()]);
        let mut server = guild(VIEW_CHANNEL | perm::SEND_MESSAGES, vec![role("mods", 2, perm::MANAGE_MESSAGES)], &[], channel);
        server.channels[0].overwrites.push(Overwrite { id: "mods".into(), allow: perm::SEND_MESSAGES, deny: 0, member: false });
        let open = server.channels[0].clone();
        assert_eq!(guard(&open, Some(&server), "me", &[], now), Some(Guard::NoPermission { channel: "general".into(), roles: vec![("mods".into(), 0)] }));

        let until = now + chrono::Duration::minutes(52);
        server.timed_out_until = Some(until);
        assert_eq!(guard(&open, Some(&server), "me", &[], now), Some(Guard::TimedOut(until)), "a timeout outranks the missing permission");
        server.timed_out_until = Some(now - chrono::Duration::minutes(1));
        assert!(matches!(guard(&open, Some(&server), "me", &[], now), Some(Guard::NoPermission { .. })), "a past timeout no longer counts");

        let free = guild(VIEW_CHANNEL | perm::SEND_MESSAGES, Vec::new(), &[], text_channel(0, Vec::new()));
        assert_eq!(guard(&free.channels[0], Some(&free), "me", &[], now), None);
    }

    #[test]
    fn posting_roles_follow_overwrites_highest_first() {
        let mut bot = role("bot", 9, perm::SEND_MESSAGES);
        bot.managed = true;
        let roles = vec![role("helpers", 1, 0), role("admins", 5, perm::ADMINISTRATOR), role("mods", 3, 0), role("muted", 4, perm::SEND_MESSAGES), bot];
        let overwrites = vec![
            deny_everyone_send(),
            Overwrite { id: "mods".into(), allow: perm::SEND_MESSAGES, deny: 0, member: false },
            Overwrite { id: "helpers".into(), allow: perm::SEND_MESSAGES, deny: 0, member: false },
            Overwrite { id: "someone".into(), allow: perm::SEND_MESSAGES, deny: 0, member: true },
        ];
        let server = guild(VIEW_CHANNEL | perm::SEND_MESSAGES, roles, &[], text_channel(0, overwrites));
        let names: Vec<&str> = server.posting_roles(&server.channels[0]).iter().map(|r| r.id.as_str()).collect();
        assert_eq!(names, ["admins", "mods", "helpers"], "muted's own Send loses to the @everyone deny; bots are left out");
    }

    #[test]
    fn posting_line_names_two_roles_then_counts() {
        let roles = |n: usize| (0..n).map(|i| (format!("R{i}"), 0)).collect::<Vec<_>>();
        let line = |n: usize| posting_parts(&roles(n)).into_iter().map(|(t, _)| t).collect::<String>();
        assert_eq!(line(0), "Only some members can post here.");
        assert_eq!(line(1), "Only R0 can post here.");
        assert_eq!(line(2), "Only R0 and R1 can post here.");
        assert_eq!(line(5), "Only R0, R1 and 3 more can post here.");
    }

    #[test]
    fn slowmode_states() {
        let now = Instant::now();
        let channel = text_channel(120, Vec::new());
        let member = guild(VIEW_CHANNEL | perm::SEND_MESSAGES, vec![role("mods", 1, perm::MANAGE_MESSAGES), role("bypass", 1, perm::BYPASS_SLOWMODE)], &[], channel.clone());
        assert_eq!(slowmode(&channel, &member, "me", None, now), Some(Slowmode::Interval(120)));
        assert_eq!(slowmode(&channel, &member, "me", Some(now + Duration::from_secs(90)), now), Some(Slowmode::Counting { interval: 120, left: Duration::from_secs(90) }));
        assert_eq!(slowmode(&channel, &member, "me", Some(now), now), Some(Slowmode::Interval(120)), "an ended countdown is idle");
        let holding = |role: &str| Guild { my_roles: vec![role.into()], ..member.clone() };
        assert_eq!(slowmode(&channel, &holding("bypass"), "me", Some(now + Duration::from_secs(90)), now), Some(Slowmode::Immune(120)));
        assert_eq!(slowmode(&channel, &holding("mods"), "me", None, now), Some(Slowmode::Interval(120)), "managing messages doesn't bypass it");
        assert_eq!(slowmode(&text_channel(0, Vec::new()), &member, "me", None, now), None);
    }

    #[test]
    fn words_for_time() {
        assert_eq!(interval_label(30), "30s");
        assert_eq!(interval_label(120), "2m");
        assert_eq!(interval_label(3600), "1h");
        assert_eq!(interval_label(5400), "1h 30m");
        assert_eq!(interval_words(120), "One message every 2 minutes");
        assert_eq!(interval_words(60), "One message every minute");
        assert_eq!(interval_words(90), "One message every 90 seconds");
        assert_eq!(time_left(Duration::from_secs(52 * 60 - 20)), "52 minutes left");
        assert_eq!(time_left(Duration::from_secs(10)), "1 minute left");
        assert_eq!(time_left(Duration::from_secs(3 * 3600)), "3 hours left");
        assert_eq!(time_left(Duration::from_secs(7 * 86400)), "7 days left");
    }
}
