// The lines around an app's reply: who used which command, its status and failures, and the ephemeral footer.
use crate::ui::Icon;
use crate::ui;

use super::*;

// The line above an app's reply: "[avatar] Mira used /play", 14px with the command in link ink, joined to
// the avatar by the reply spine. A component's reply names no command.
pub(crate) fn used_command(message: &Message, ctx: &Rc<RowContext>, cx: &App) -> Option<AnyElement> {
    let meta = message.interaction.as_ref()?;
    let command = meta.command.as_ref()?;
    // Discord names whoever used it, you included.
    let name = ctx.name_of(&meta.user);
    let strong = palette::strong(cx);
    Some(
        ui::row()
            .relative()
            .pl(px(chat::CONTENT_INSET))
            .child(chat::reply_spine(cx))
            .h(px(CAPTION_HEIGHT))
            .gap_1p5()
            .mb(px(chat::ACCESSORY_GAP)) // lint-allow(raw-margin): Discord's gap under the command line, as under a reply; the row's children have no parent gap
            .text_size(ui::TEXT_SM)
            .text_color(palette::muted(cx))
            .child(ui::Avatar::new(meta.user.avatar.clone(), 16.))
            .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).text_color(strong).child(name))
            .child(div().flex_none().child("used"))
            .child(ui::line(format!("/{command}")).font_weight(FontWeight::MEDIUM).text_color(palette::accent_ink(cx)))
            .into_any_element(),
    )
}

// The line under a command's stand-in or a deferred reply: Discord's "Sending command...", "{app} is
// thinking...", or why it never answered.
pub(crate) fn interaction_status(message: &Message, ctx: &Rc<RowContext>, cx: &App) -> Option<AnyElement> {
    let waiting = |text: String| {
        ui::row()
            .gap_2()
            .italic()
            .text_color(palette::muted(cx))
            .child(ui::Spinner::new(SharedString::from(format!("thinking-{}", message.id)), palette::accent_ink(cx), 14.))
            .child(text)
            .into_any_element()
    };
    // Discord names the app by its bot's username.
    let app = Some(message.author.username.clone()).filter(|u| !u.is_empty()).unwrap_or_else(|| ctx.name_of(&message.author));
    Some(match interactions::command_status(message, interactions::now_ms())? {
        CommandStatus::Sending => waiting("Sending command...".into()),
        CommandStatus::Thinking => waiting(format!("{app} is thinking...")),
        CommandStatus::TimedOut => failure_line(interactions::DID_NOT_RESPOND.into(), cx),
        CommandStatus::Failed(why) => failure_line(why, cx),
    })
}

pub(crate) fn is_ephemeral(message: &Message) -> bool {
    message.flags & app_commands::EPHEMERAL != 0 || is_failed_stand_in(message)
}

// Our command's local stand-in, which the app never answered: only we ever saw it.
pub(crate) fn is_failed_stand_in(message: &Message) -> bool {
    message.state == SendState::Failed && interactions::is_stand_in(message)
}

// An ephemeral reply's tint: Discord's 5% wash of its brand, here the info ink.
pub(crate) fn ephemeral_tint(cx: &App) -> Hsla {
    palette::info_ink(cx).opacity(0.05)
}

// The replies only you can see that end at `ix`, which share one footer under the last of them; empty anywhere
// else. One with a reason keeps its own.
pub(crate) fn only_you_run(messages: &[Message], ix: usize) -> &[Message] {
    let shares = |m: &Message| is_ephemeral(m) && reason_of(m).is_none();
    let message = &messages[ix];
    if !is_ephemeral(message) || (shares(message) && messages.get(ix + 1).is_some_and(shares)) {
        return &[];
    }
    let start = if shares(message) { messages[..ix].iter().rposition(|m| !shares(m)).map_or(0, |last| last + 1) } else { ix };
    &messages[start..=ix]
}

fn reason_of(message: &Message) -> Option<u64> {
    message.interaction.as_ref().and_then(|m| m.ephemerality_reason)
}

// Discord's footer: "Only you can see this • Dismiss message", for several in a row "Only you can see 3 messages •
// Dismiss 3 messages", or with `ephemerality_reason` "Only you can see this message." over "{reason} • Dismiss".
// Dismissing drops them here, as Discord's does.
pub(crate) fn only_you(run: &[Message], ctx: &Rc<RowContext>, cx: &App) -> Option<AnyElement> {
    seen_only(run, "Only you can see this", ctx, cx)
}

// The same under a request to speak, which goes to the Stage's moderators.
pub(crate) fn stage_only(message: &Message, ctx: &Rc<RowContext>, cx: &App) -> Option<AnyElement> {
    is_ephemeral(message).then(|| seen_only(std::slice::from_ref(message), "Only Stage moderators can see this", ctx, cx)).flatten()
}

fn seen_only(run: &[Message], lead: &str, ctx: &Rc<RowContext>, cx: &App) -> Option<AnyElement> {
    let message = run.last()?;
    let this = ctx.this();
    let gone: Vec<(String, String)> = run.iter().map(|m| (m.channel_id.clone(), m.id.clone())).collect();
    let reason = reason_of(message).map(ephemerality_reason);
    let several = (run.len() > 1).then_some(run.len());
    let label = match (reason, several) {
        (Some(_), _) => "Dismiss".to_owned(),
        (None, Some(n)) => format!("Dismiss {n} messages"),
        (None, None) => "Dismiss message".to_owned(),
    };
    let dismiss = ui::Button::new(SharedString::from(format!("dismiss-{}", message.id))).variant(ui::ButtonVariant::Link)
        .text_size(ui::TEXT_XS)
        .child(label)
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            this.update(cx, |this, cx| {
                gone.iter().for_each(|(channel_id, id)| this.remove_message(channel_id, id));
                cx.notify();
            })
            .ok();
        });
    let line = |lead: &str| ui::row().flex_wrap().gap_1().child(lead.to_owned()).child("•").child(dismiss);
    let text = match reason {
        Some(reason) => ui::col().child("Only you can see this message.").child(line(reason)),
        None => line(&several.map_or_else(|| lead.to_owned(), |n| format!("Only you can see {n} messages"))),
    };
    let foot = ui::row()
        .mt(px(chat::ACCESSORY_GAP)) // lint-allow(raw-margin): optical gap under the component's body; the parent is a message row in another file
        .items_start()
        .gap_1p5()
        .text_size(ui::TEXT_XS)
        .text_color(palette::muted(cx))
        .child(ui::row().flex_none().h(px(SEEN_ICON_HEIGHT)).child(Icon::new(Glyph::Eye).size(ui::ICON_SM)))
        .child(text)
        .into_any_element();
    Some(foot)
}

// `interaction_metadata.ephemerality_reason` in Discord's words; an unknown one (0 included, as
// Discord's switch has no case for NONE) reads as its default.
pub(super) fn ephemerality_reason(reason: u64) -> &'static str {
    match reason {
        1 => "This feature is temporarily limited",
        2 => "This feature is temporarily limited for this server",
        3 => "This feature is temporarily limited for you",
        4 => "You are sending messages too quickly",
        5 => "You are being rate limited",
        6 => "You cannot message this user",
        7 => "You do not meet this server's verification level",
        8 => "You cannot unarchive this thread",
        9 => "You cannot join this thread",
        10 => "You cannot send messages in this channel",
        11 => "You cannot send attachments in this channel",
        12 => "You cannot send embeds in this channel",
        13 => "You cannot send stickers in this channel",
        14 => "This message was blocked by AutoMod. The message may also be viewed by the community owners.",
        15 => "This message contains a link blocked by Discord.",
        16 => "You cannot use this command in this channel",
        17 => "Only you can see this message during beta",
        18 => "You cannot use external apps in this channel",
        _ => "An unknown error occurred",
    }
}

// Discord's red failure line: an error icon and what went wrong. No retry.
pub(super) fn failure_line(text: String, cx: &App) -> AnyElement {
    ui::row()
        .mt(px(chat::ACCESSORY_GAP)) // lint-allow(raw-margin): optical gap under the component's body; the parent is a message row in another file
        .gap_1p5()
        .text_color(palette::danger_ink(cx))
        .child(Icon::new(Glyph::WarningCircle).size(ui::ICON_MD).flex_none())
        .child(div().min_w_0().child(text))
        .into_any_element()
}

// Under a row or section: the line for the failed interaction on one of its controls.
pub(super) fn failed_line<'a>(message: &Message, controls: impl IntoIterator<Item = &'a Component>, ctx: &RowContext, cx: &App) -> Option<AnyElement> {
    let failure = controls.into_iter().filter_map(custom_id).find_map(|id| ctx.components.calls.get(&(message.id.clone(), id)).and_then(|c| c.failure.clone()))?;
    Some(failure_line(failure, cx))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replies_only_you_see_share_the_footer_of_the_last() {
        let post = |id: &str, flags: u64| Message { id: id.into(), flags, ..Default::default() };
        let (yours, open) = (app_commands::EPHEMERAL, 0);
        let messages = [post("1", open), post("2", yours), post("3", yours), post("4", open), post("5", yours)];
        let run = |ix| only_you_run(&messages, ix).iter().map(|m| m.id.as_str()).collect::<Vec<_>>();
        assert!(run(0).is_empty() && run(1).is_empty());
        assert_eq!(run(2), ["2", "3"]);
        assert_eq!(run(4), ["5"]);
    }
}
