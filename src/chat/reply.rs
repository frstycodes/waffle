// The reference above a reply: the spine from the avatar, whose message it answers and what that said.
use super::*;
use crate::ui::Icon;

// Discord's reply spine: from the preview's middle it runs left to over the avatar's centre, rounds
// the corner and drops to just above the avatar, so the preview lines up with the name below it.
pub(crate) fn reply_spine(cx: &App) -> Div {
    // lint-allow(custom-mark): ui::badged marks a face's corner; this is a connector line drawn from the preview to the avatar
    div()
        .absolute()
        .left(px(AVATAR / 2. - 1.))
        .top(px(REPLY_HEIGHT / 2.))
        .w(px(CONTENT_INSET - AVATAR / 2. - 4.))
        .h(px(REPLY_HEIGHT / 2. + 4.))
        .border_t_2()
        .border_l_2()
        .rounded_tl_md()
        .border_color(palette::line_strong(cx))
}

// Discord's quote bar: whose message it answers (with an "@" when the reply pinged them), which opens their profile,
// and what it said, which jumps to it.
pub(super) fn reply_preview(reply: &Message, message: &Message, ctx: &Rc<RowContext>, cx: &App) -> AnyElement {
    let (faint, text) = (palette::faint(cx), palette::text(cx));
    let hidden = ctx.hidden_replies.get(&reply.id).copied();
    let who = hidden.is_none().then(|| {
        let id = &message.id;
        let pinged = message.mentions.iter().any(|u| u.id == reply.author.id);
        let name = ctx.name_of(&reply.author);
        let ink = ctx.role_marks(&reply.author.id).0.unwrap_or(palette::muted(cx));
        ui::row()
            .flex_none()
            .max_w(gpui_kit::relative(0.4))
            .gap_1p5()
            .child(profile_trigger(format!("reply-avatar-{id}"), &reply.author, ctx).flex_none().child(ui::Avatar::new(reply.author.avatar.clone(), ui::AVATAR_XS)))
            .child(
                profile_trigger(format!("reply-name-{id}"), &reply.author, ctx)
                    .min_w_0()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(ink)
                    .hover(|s| s.underline())
                    .child(ui::line(if pinged { format!("@{name}") } else { name })),
            )
            .children(super::author::account_tag(&reply.author, &format!("reply-{id}")).map(|tag| div().flex_none().child(tag)))
    });
    let quote = match hidden {
        Some(Hidden::Blocked) => ui::line("Blocked message").into_any_element(),
        Some(Hidden::Ignored) => ui::line("Ignored message").into_any_element(),
        None => reply_snippet(reply, ctx),
    };
    let (this, target, name, channel_id) = (ctx.this.clone(), message.reply_to.clone(), ctx.name_of(&reply.author), message.channel_id.clone());
    let author = reply.author.clone();
    let quote = ui::pressable(ui::row().id(SharedString::from(format!("reply-{}", message.id))), 1.)
        .h_full()
        .cursor_pointer()
        .hover(move |s| s.text_color(text))
        .child(quote)
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            let Some(id) = target.clone() else { return };
            let channel_id = channel_id.clone();
            this.update(cx, |this, cx| {
                let trusted = this.dms.iter().any(|c| c.id == channel_id) || this.can_in(&channel_id, crate::discord::perm::MODERATE_MEMBERS);
                this.guarded_jump(&author, &name, trusted, move |this, window, cx| this.jump_from(&channel_id, id.clone(), window, cx), window, cx);
            })
            .ok();
        });
    let preview = ui::row()
        .relative()
        .h(px(REPLY_HEIGHT))
        // Compact draws it in the text column, with no avatar for the spine to reach.
        .when(!ctx.compact, |r| r.pl(px(CONTENT_INSET)).child(reply_spine(cx)))
        .gap_1p5()
        .text_size(ui::TEXT_SM)
        .text_color(faint)
        .children(who)
        .child(quote);
    div().pb(px(ACCESSORY_GAP)).child(preview).into_any_element()
}

// The original in one line; what it is, in italics with its kind's icon, when it has no text.
pub(super) fn reply_snippet(reply: &Message, ctx: &Rc<RowContext>) -> AnyElement {
    if let Some(summary) = crate::p2p::app::summary(reply) {
        return ui::row().gap_1().child(Icon::new(Glyph::P2p).size(ui::ICON_MD)).child(ui::line(summary)).into_any_element();
    }
    if !reply.content.is_empty() {
        // What was a line break reads as a space, so one row holds it.
        return ui::line(plain_text(&reply.content, ctx)).into_any_element();
    }
    if let Some(poll) = &reply.poll {
        return ui::line(poll.question.clone()).into_any_element();
    }
    if reply.kind == JOINED {
        let (before, after) = crate::system_message::join_copy(&reply.id);
        return ui::line(format!("{before}{}{after}", ctx.name_of(&reply.author))).into_any_element();
    }
    let icon = has_files(reply).then(|| Icon::new(attachment_glyph(reply)).size(ui::ICON_MD));
    ui::row().flex_none().gap_1().child(div().italic().child(reply_placeholder(reply))).children(icon).into_any_element()
}

// The message type of someone joining the server.
const JOINED: u8 = 7;

fn has_files(message: &Message) -> bool {
    !message.media.is_empty() || !message.files.is_empty() || !message.stickers.is_empty()
}

pub(super) fn reply_placeholder(reply: &Message) -> &'static str {
    match () {
        _ if reply.pin_notice => "Message pinned.",
        _ if reply.media.is_empty() && reply.files.is_empty() && !reply.stickers.is_empty() => "Click to see sticker",
        _ if reply.is_voice() => "Click to see voice message",
        _ if has_files(reply) => "Click to see attachment",
        _ if reply.interaction.as_ref().is_some_and(|i| i.command.is_some()) => "Click to see command",
        _ => "Click to see message",
    }
}

// A reply with no original to show: the reply badge and why in italics, with nothing to jump to. Discord sends
// `referenced_message: null` for one that was deleted, and leaves it out when it couldn't load it.
pub(super) fn lost_reply_preview(message: &Message, ctx: &Rc<RowContext>, cx: &App) -> AnyElement {
    let words = if message.reply_deleted { "Original message was deleted" } else { "Message could not be loaded" };
    let badge = ui::row()
        .size(px(ui::AVATAR_XS))
        .flex_none()
        .rounded_full()
        .justify_center()
        .bg(palette::surface(Level::Sidebar, cx))
        .child(Icon::new(Glyph::Reply).size(ui::ICON_XS));
    let preview = ui::row()
        .relative()
        .h(px(REPLY_HEIGHT))
        .when(!ctx.compact, |r| r.pl(px(CONTENT_INSET)).child(reply_spine(cx)))
        .gap_1()
        .text_size(ui::TEXT_SM)
        .text_color(palette::faint(cx))
        .child(badge)
        .child(div().italic().child(words));
    div().pb(px(ACCESSORY_GAP)).child(preview).into_any_element()
}

