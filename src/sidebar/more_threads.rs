// What a channel's row says of its threads and posts beyond the ones listed under it: a forum's new posts, the
// active threads you haven't joined (on hover), and the kind of channel its icon stands for.
use gpui_kit::{Entity, WeakEntity};

use super::*;

const CARD_WIDTH: f32 = 280.;
const THREADS_SHOWN: usize = 3;
const POSTS_SHOWN: usize = 5;

// How a channel is told apart from others of its kind, the first that applies.
#[derive(Clone, Copy, Default)]
struct Traits {
    rules: bool,
    // A voice channel you may not join.
    locked: bool,
    active_threads: bool,
    // Someone in it has a camera on or a stream up.
    video: bool,
}

fn type_glyph(channel: &Channel, traits: Traits) -> Glyph {
    match (channel.kind, channel.raw_type) {
        _ if traits.rules => Glyph::BookOpen,
        (_, STAGE) if traits.locked => Glyph::StageLocked,
        (ChannelKind::Voice, _) if traits.locked => Glyph::VoiceLocked,
        (ChannelKind::Voice, kind) if traits.video && kind != STAGE => Glyph::VoiceVideo,
        (ChannelKind::Text, 0) if traits.active_threads => Glyph::TextThreads,
        _ => super::channels::channel_mark(channel),
    }
}

fn type_label(channel: &Channel, traits: Traits) -> String {
    if traits.rules {
        return "Rules".into();
    }
    let base = match (channel.kind, channel.raw_type) {
        (_, 5) => "Announcements",
        (_, STAGE) => "Stage",
        (_, 16) => "Media Channel",
        (ChannelKind::Voice, _) => "Voice",
        (ChannelKind::Forum, _) => "Forum",
        _ => "Text",
    };
    let voice = channel.kind == ChannelKind::Voice;
    let suffix = match () {
        () if voice && traits.locked => " (Locked)",
        () if channel.kind == ChannelKind::Text && traits.active_threads => " (Active Threads)",
        () if channel.props.nsfw && channel.raw_type != STAGE => " (Age-Restricted)",
        () if crate::age_gate::is_spoiler(channel) && channel.raw_type != STAGE => " (Spoiler)",
        () if channel.private => " (Limited)",
        () => "",
    };
    format!("{base}{suffix}")
}

#[derive(Clone)]
struct ThreadLine {
    thread: Channel,
    avatar: String,
    ago: String,
}

// "More Active Threads" beside a channel's row: the newest it isn't already listing, and the way to all of them.
struct MoreThreads {
    app: WeakEntity<Waffle>,
    parent: Channel,
    lines: Vec<ThreadLine>,
}

impl Render for MoreThreads {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("MoreThreads");
        let forum = self.parent.kind == ChannelKind::Forum;
        let (strong, muted) = (palette::strong(cx), palette::muted(cx));
        let rows = self.lines.iter().map(|line| {
            let (app, open) = (self.app.clone(), line.thread.clone());
            ui::Item::new(SharedString::from(format!("more-thread-{}", line.thread.id)), line.thread.name.clone(), cx)
                .lead(ui::Avatar::new(line.avatar.clone(), ui::AVATAR_SM))
                .trailing(div().flex_none().text_size(ui::TEXT_XS).text_color(muted).child(format!("• {}", line.ago)))
                .on_click(move |_, window, cx| _ = app.update(cx, |this, cx| this.open_channel(open.clone(), window, cx)))
        });
        let (app, parent) = (self.app.clone(), self.parent.clone());
        let all = ui::Button::new("more-threads-all").variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::Sm).w_full().child("See All").on_click(move |_, window, cx| {
            app.update(cx, |this, cx| {
                if this.channel.as_ref().is_none_or(|c| c.id != parent.id) {
                    this.open_channel(parent.clone(), window, cx);
                }
                if !forum {
                    this.open_threads_panel(cx);
                }
            })
            .ok();
        });
        // Flush to the row; the gap to it is this card's own padding, so the pointer can cross it.
        div().id("more-threads").occlude().pl_3().child(
            ui::PopoverContent::new(cx)
                .w(px(CARD_WIDTH))
                .p_2()
                .gap_0p5()
                .child(ui::line(if forum { "More Active Posts" } else { "More Active Threads" }).px_2().py_1().text_size(ui::TEXT_SM).font_weight(FontWeight::SEMIBOLD).text_color(strong))
                .children(rows)
                .child(all),
        )
    }
}

impl Waffle {
    // The channel's icon, saying what kind it is when pointed at.
    pub(super) fn typed_glyph(&self, channel: &Channel, guild: &Guild, ink: Hsla) -> AnyElement {
        let traits = Traits {
            rules: guild.rules_channel_id.as_ref() == Some(&channel.id),
            locked: channel.kind == ChannelKind::Voice && !self.can_in(&channel.id, crate::discord::perm::CONNECT),
            video: guild.voice_states.iter().any(|v| v.channel_id.as_ref() == Some(&channel.id) && (v.camera || v.streaming)),
            active_threads: channel.kind == ChannelKind::Text && guild.threads.iter().any(|t| t.parent_id.as_ref() == Some(&channel.id) && t.thread.as_ref().is_some_and(|m| !m.archived)),
        };
        div()
            .id(SharedString::from(format!("ch-type-{}", channel.id)))
            .flex_none()
            .child(Icon::new(type_glyph(channel, traits)).size(ui::ICON_LG).text_color(ink))
            .tooltip(ui::Tooltip::text(type_label(channel, traits)))
            .into_any_element()
    }

    // A forum's "3 New", or how many of its posts are unread; muted, only that.
    pub(super) fn forum_tally(&self, channel: &Channel, guild: &Guild, muted: bool, cx: &App) -> Option<AnyElement> {
        if channel.kind != ChannelKind::Forum {
            return None;
        }
        let (new, unread) = self.forum_counts(channel, guild);
        let all = !muted && self.guild_settings.get(&guild.id).is_none_or(|s| crate::thread_state::marks_all_unreads(s, channel));
        let (text, ink) = match (new > 0 && all, unread) {
            (true, _) => (crate::thread_state::forum_new_label(new), palette::accent_ink(cx)),
            (false, 0) => return None,
            (false, unread) => (unread.to_string().into(), palette::faint(cx)),
        };
        Some(div().flex_none().text_size(ui::TEXT_XS).font_weight(FontWeight::MEDIUM).text_color(ink).child(text).into_any_element())
    }

    // Active threads the row doesn't list, newest message first.
    fn unjoined_threads<'a>(&self, channel: &'a Channel, guild: &'a Guild) -> impl Iterator<Item = &'a Channel> {
        guild.threads.iter().filter(|t| t.parent_id.as_ref() == Some(&channel.id) && t.thread.as_ref().is_some_and(|m| !m.joined && !m.archived))
    }

    pub(super) fn more_threads_on_hover(&self, row: Stateful<Div>, channel: &Channel, guild: &Guild, cx: &mut Context<Self>) -> Stateful<Div> {
        if self.unjoined_threads(channel, guild).next().is_none() {
            return row;
        }
        let (app, channel) = (cx.entity(), channel.clone());
        row.hoverable_tooltip(move |_, cx| more_threads(&app, &channel, cx).into()).tooltip_placement(TooltipPlacement::Side)
    }
}

fn more_threads(app: &Entity<Waffle>, parent: &Channel, cx: &mut App) -> Entity<MoreThreads> {
    let this = app.read(cx);
    let cap = if parent.kind == ChannelKind::Forum { POSTS_SHOWN } else { THREADS_SHOWN };
    let now = crate::thread_state::now_ms();
    let guild = this.guild();
    let sent = |t: &Channel| crate::system_message::snowflake_ms(t.last_message_id.as_deref().unwrap_or(&t.id)) as i64;
    let mut threads: Vec<&Channel> = guild.into_iter().flat_map(|g| this.unjoined_threads(parent, g)).collect();
    threads.sort_by_key(|t| std::cmp::Reverse(sent(t)));
    let lines = threads
        .into_iter()
        .take(cap)
        .map(|t| ThreadLine { thread: t.clone(), avatar: this.user_avatar(t.thread.as_ref().and_then(|m| m.owner_id.as_deref()).unwrap_or_default(), cx), ago: ui::ago_within_month(now - sent(t)) })
        .collect();
    let (app, parent) = (app.downgrade(), parent.clone());
    cx.new(|_| MoreThreads { app, parent, lines })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn channel(raw: serde_json::Value) -> Channel {
        crate::discord::parse_channel(&raw, "g").expect("a channel")
    }

    #[test]
    fn an_icon_shows_what_sets_the_channel_apart() {
        let glyph = |raw: serde_json::Value, traits| type_glyph(&channel(raw), traits);
        let voice = json!({ "id": "1", "type": 2, "name": "a", "nsfw": true });
        assert_eq!(glyph(voice.clone(), Traits { locked: true, video: true, ..Default::default() }), Glyph::VoiceLocked);
        assert_eq!(glyph(voice.clone(), Traits { video: true, ..Default::default() }), Glyph::VoiceVideo);
        assert_eq!(glyph(voice, Traits::default()), Glyph::VoiceAlert);
        let text = json!({ "id": "1", "type": 0, "name": "a" });
        assert_eq!(glyph(text.clone(), Traits { rules: true, active_threads: true, ..Default::default() }), Glyph::BookOpen);
        assert_eq!(glyph(text.clone(), Traits { active_threads: true, ..Default::default() }), Glyph::TextThreads);
        assert_eq!(glyph(text, Traits::default()), Glyph::Hashtag);
        assert_eq!(glyph(json!({ "id": "1", "type": 15, "name": "a", "nsfw": true }), Traits::default()), Glyph::ForumAlert);
        assert_eq!(glyph(json!({ "id": "1", "type": 16, "name": "a", "flags": 1 << 21 }), Traits::default()), Glyph::MediaSpoiler);
    }

    #[test]
    fn a_type_names_the_first_thing_that_sets_it_apart() {
        let text = channel(json!({ "id": "1", "type": 0, "name": "a", "nsfw": true }));
        assert_eq!(type_label(&text, Traits::default()), "Text (Age-Restricted)");
        assert_eq!(type_label(&text, Traits { active_threads: true, ..Default::default() }), "Text (Active Threads)");
        assert_eq!(type_label(&text, Traits { rules: true, active_threads: true, ..Default::default() }), "Rules");
        let mut media = channel(json!({ "id": "1", "type": 16, "name": "a" }));
        media.private = true;
        assert_eq!(type_label(&media, Traits::default()), "Media Channel (Limited)");
        media.props.flags = 1 << 21;
        assert_eq!(type_label(&media, Traits::default()), "Media Channel (Spoiler)");
        assert_eq!(type_label(&channel(json!({ "id": "1", "type": 2, "name": "a" })), Traits { locked: true, ..Default::default() }), "Voice (Locked)");
        assert_eq!(type_label(&channel(json!({ "id": "1", "type": 15, "name": "a" })), Traits::default()), "Forum");
    }
}
