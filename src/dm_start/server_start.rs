// The top of a server's first channel: the server's own welcome, and what whoever runs it can do next.
use gpui_kit::{AnyElement, App, FontWeight, SharedString, div, prelude::*, px};

use crate::{
    Waffle,
    chat::RowContext,
    discord::{Channel, ChannelKind, Guild, perm},
    icons::Glyph,
    palette,
    system_message::snowflake_ms,
    ui::{self, Icon},
};

// A server's first channels are made with it, so their ids are this close to its own.
const MADE_TOGETHER_MS: u64 = 10_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Invite,
    Icon,
    Message,
}

impl Step {
    fn look(self) -> (&'static str, Glyph, &'static str) {
        match self {
            Step::Invite => ("start-invite", Glyph::GroupPlus, "Invite your friends"),
            Step::Icon => ("start-icon", Glyph::Image, "Personalize your server with an icon"),
            Step::Message => ("start-message", Glyph::ChatRound, "Send your first message"),
        }
    }
}

#[derive(Clone)]
pub(crate) struct ServerStart {
    guild_id: String,
    name: String,
    channel_id: String,
    steps: Vec<Step>,
}

// The text channel a server came with.
fn first_channel(guild: &Guild) -> Option<&Channel> {
    let made = snowflake_ms(&guild.id);
    let first = guild.channels.iter().filter(|c| c.kind == ChannelKind::Text).min_by_key(|c| c.id.parse::<u64>().unwrap_or(u64::MAX))?;
    (snowflake_ms(&first.id).abs_diff(made) <= MADE_TOGETHER_MS).then_some(first)
}

fn steps(guild: &Guild, permissions: u64) -> Vec<Step> {
    if permissions & perm::MANAGE_GUILD == 0 {
        return Vec::new();
    }
    let steps = [(Step::Invite, permissions & perm::CREATE_INSTANT_INVITE != 0), (Step::Icon, guild.icon.is_none()), (Step::Message, permissions & perm::SEND_MESSAGES != 0)];
    steps.into_iter().filter(|(_, open)| *open).map(|(step, _)| step).collect()
}

impl Waffle {
    pub(super) fn server_start(&self, channel: &Channel) -> Option<ServerStart> {
        let guild = self.guild()?;
        first_channel(guild).filter(|first| first.id == channel.id)?;
        Some(ServerStart { guild_id: guild.id.clone(), name: guild.name.clone(), channel_id: channel.id.clone(), steps: steps(guild, guild.channel_permissions(self.my_id(), channel)) })
    }

    fn take_step(&mut self, step: Step, start: &ServerStart, window: &mut gpui_kit::Window, cx: &mut gpui_kit::Context<Self>) {
        match step {
            Step::Invite => self.open_invite_dialog(start.guild_id.clone(), start.channel_id.clone(), window, cx),
            Step::Icon => self.open_server_settings(start.guild_id.clone(), window, cx),
            Step::Message => {
                self.use_compose(false, cx);
                self.composer.update(cx, |state, cx| state.focus(window, cx));
            }
        }
    }
}

pub(super) fn server_start_header(start: &ServerStart, ctx: &RowContext, cx: &App) -> AnyElement {
    let buttons: Vec<_> = start.steps.iter().map(|step| {
        let (id, glyph, title) = step.look();
        let (this, start, step) = (ctx.this(), start.clone(), *step);
        ui::Button::new(id).variant(ui::ButtonVariant::Secondary).child(Icon::new(glyph).size(ui::ICON_MD)).child(title).on_click(move |_, window, cx| {
            this.update(cx, |this, cx| this.take_step(step, &start, window, cx)).ok();
        })
    }).collect();
    let actions = (!buttons.is_empty()).then(|| ui::row().w_full().pt_2().flex_wrap().gap_2().children(buttons));
    ui::col()
        .w_full()
        .px(px(crate::chat::GUTTER))
        .py_4()
        .items_start()
        .gap_2()
        .child(ui::line(SharedString::from(format!("Welcome to {}", start.name))).max_w_full().text_size(ui::TEXT_XL).font_weight(FontWeight::BOLD).text_color(palette::strong(cx)))
        .child(div().text_size(ui::TEXT_MD).text_color(palette::text(cx)).child("This is the beginning of this server."))
        .children(actions)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::{discord::parse_channel, system_message::snowflake_at};

    fn guild(made: i64, channels: &[(i64, u8)]) -> Guild {
        let id = |ms: i64| snowflake_at(ms).to_string();
        Guild {
            id: id(made),
            channels: channels.iter().filter_map(|(at, kind)| parse_channel(&json!({ "id": id(*at), "type": kind, "name": "a" }), "g")).collect(),
            ..Default::default()
        }
    }

    const MADE: i64 = 1_700_000_000_000;

    #[test]
    fn the_first_channel_is_one_made_with_the_server() {
        let fresh = guild(MADE, &[(MADE + 90_000, 0), (MADE + 2, 2), (MADE + 1, 0)]);
        assert_eq!(first_channel(&fresh).map(|c| c.id.clone()), Some(snowflake_at(MADE + 1).to_string()));
        assert!(first_channel(&guild(MADE, &[(MADE + 90_000, 0)])).is_none(), "the one it came with is gone");
    }

    #[test]
    fn only_who_runs_it_is_told_what_to_do() {
        let mut guild = guild(MADE, &[]);
        let all = perm::MANAGE_GUILD | perm::CREATE_INSTANT_INVITE | perm::SEND_MESSAGES;
        assert_eq!(steps(&guild, all), [Step::Invite, Step::Icon, Step::Message]);
        guild.icon = Some("i".into());
        assert_eq!(steps(&guild, perm::MANAGE_GUILD), []);
        assert_eq!(steps(&guild, all & !perm::MANAGE_GUILD), []);
    }
}
