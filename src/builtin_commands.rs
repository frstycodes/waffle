//! Discord's own slash commands, run here without an app. They sit in the picker as one more app, "Built-In",
//! with the same option boxes; what comes of one shows as a message only you see.
use gpui_kit::{Context, Window, component::input::InputContent};
use serde_json::{Value, json};

use crate::{
    Waffle,
    app_commands::{App, AppCommand, Choice, CommandIndex, CommandOption, EPHEMERAL, OptionKind},
    discord::{Channel, ChannelKind, Message, Method, SendState, User, perm},
};

/// The application id Discord gives its own commands.
pub(crate) const APP: &str = "-1";

const SHRUG: &str = "¯\\_(ツ)_/¯";
const TABLEFLIP: &str = "(╯°□°)╯︵ ┻━┻";
const UNFLIP: &str = "┬─┬ ノ( ゜-゜ノ)";
const NICK_MAX: u32 = 32;
const THREAD_NAME_MAX: u32 = 100;

const DELETE: [(&str, u32); 7] = [
    ("Don't Delete Any", 0),
    ("Previous Hour", 3600),
    ("Previous 6 Hours", 6 * 3600),
    ("Previous 12 Hours", 12 * 3600),
    ("Previous 24 Hours", 24 * 3600),
    ("Previous 3 Days", 3 * 86_400),
    ("Previous 7 Days", 7 * 86_400),
];
const DURATIONS: [(&str, u32); 6] = [("60 seconds", 60), ("5 minutes", 300), ("10 minutes", 600), ("1 hour", 3600), ("1 day", 86_400), ("1 week", 604_800)];

fn option(kind: OptionKind, name: &str, description: &str, required: bool) -> CommandOption {
    CommandOption { kind, name: name.into(), description: description.into(), required, ..Default::default() }
}

fn choice(name: &str, value: u32) -> Choice {
    Choice { name: name.into(), name_localized: None, value: json!(value) }
}

fn commands(server: bool) -> Vec<AppCommand> {
    let command = |name: &str, description: &str, options: Vec<CommandOption>| AppCommand {
        id: format!("-{name}"),
        application_id: APP.into(),
        path: vec![name.into()],
        path_localized: vec![None],
        description: description.into(),
        options,
        ..Default::default()
    };
    let text = |required| vec![option(OptionKind::String, "message", "Your message", required)];
    let mut out = vec![
        command("gif", "Search for a GIF", vec![option(OptionKind::String, "query", "What to search for", true)]),
        command("sticker", "Search for a sticker", vec![option(OptionKind::String, "query", "What to search for", true)]),
        command("shrug", "Appends ¯\\_(ツ)_/¯ to your message.", text(false)),
        command("tableflip", "Appends (╯°□°)╯︵ ┻━┻ to your message.", text(false)),
        command("unflip", "Appends ┬─┬ ノ( ゜-゜ノ) to your message.", text(false)),
        command("me", "Displays text with emphasis.", text(true)),
        command("spoiler", "Marks your message as a spoiler.", text(true)),
        command("msg", "Message user", vec![option(OptionKind::User, "user", "The user to message", true), option(OptionKind::String, "message", "Message to send", true)]),
    ];
    if server {
        let user = |what: &str| option(OptionKind::User, "user", what, true);
        let reason = |what: &str| CommandOption { max_length: Some(512), ..option(OptionKind::String, "reason", what, false) };
        let delete = CommandOption { choices: DELETE.iter().map(|(name, secs)| choice(name, *secs)).collect(), ..option(OptionKind::Integer, "delete_messages", "How much of their recent message history to delete", true) };
        let long = CommandOption { choices: DURATIONS.iter().map(|(name, secs)| choice(name, *secs)).collect(), ..option(OptionKind::Integer, "duration", "How long they should be timed out for", true) };
        out.extend([
            command("nick", "Change nickname on this server.", vec![CommandOption { max_length: Some(NICK_MAX), ..option(OptionKind::String, "new_nick", "New nickname", false) }]),
            command("thread", "Start new thread", vec![CommandOption { max_length: Some(THREAD_NAME_MAX), ..option(OptionKind::String, "name", "Type a name for your thread", true) }, option(OptionKind::String, "message", "Type the first message in your thread", true)]),
            command("kick", "Kick user", vec![user("The user to kick"), reason("The reason for kicking, if any")]),
            command("ban", "Ban user", vec![user("The user to ban"), delete, reason("The reason for banning, if any")]),
            command("timeout", "Timeout user", vec![user("The user to timeout"), long, reason("The reason for timing them out, if any")]),
        ]);
    }
    out
}

/// `index` with Discord's own commands after every app's; `server` adds the ones only a server has.
pub(crate) fn with_built_ins(mut index: CommandIndex, server: bool) -> CommandIndex {
    index.apps.push(App { id: APP.into(), name: "Built-In".into(), icon: None });
    index.commands.extend(commands(server));
    index
}

fn worded(name: &str, message: &str) -> Option<String> {
    let message = message.trim();
    let after = |tail: &str| format!("{message} {tail}").trim().to_owned();
    Some(match name {
        "shrug" => after(SHRUG),
        "tableflip" => after(TABLEFLIP),
        "unflip" => after(UNFLIP),
        "me" if !message.is_empty() => format!("_{message}_"),
        "spoiler" if !message.is_empty() => format!("||{message}||"),
        _ => return None,
    })
}

/// What `/shrug hello` typed out sends, where no command list has loaded to read it.
pub(crate) fn typed(text: &str) -> Option<String> {
    let rest = text.strip_prefix('/')?;
    let (name, message) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
    worded(name, message)
}

/// A range of the composer's text as it's sent: its chips by their ids.
pub(crate) fn wire_in(content: &InputContent, range: std::ops::Range<usize>) -> String {
    let mut out = String::new();
    let mut at = range.start;
    for chip in content.tokens().iter().filter(|t| t.range().start >= range.start && t.range().end <= range.end) {
        out.push_str(&content.text()[at..chip.range().start]);
        out.push_str(chip.token().id());
        at = chip.range().end;
    }
    out.push_str(&content.text()[at..range.end]);
    out
}

impl Waffle {
    /// Whether the picker lists built-in `name` here: the others ask for a permission you may lack.
    pub(crate) fn lists_built_in(&self, name: &str) -> bool {
        let Some(channel) = self.compose_channel() else { return false };
        let can = |bit| self.can_in(&channel.id, bit);
        match name {
            "nick" => can(perm::CHANGE_NICKNAME) || can(perm::MANAGE_NICKNAMES),
            "thread" => channel.kind == ChannelKind::Text && can(perm::CREATE_PUBLIC_THREADS),
            "kick" => can(perm::KICK_MEMBERS),
            "ban" => can(perm::BAN_MEMBERS),
            "timeout" => can(perm::MODERATE_MEMBERS),
            _ => true,
        }
    }

    /// Runs one. `values` are its checked options; a message in them is already as it's sent.
    pub(crate) fn run_built_in(&mut self, name: &str, values: &[(String, Value)], window: &mut Window, cx: &mut Context<Self>) {
        let Some(channel) = self.compose_channel().cloned() else { return };
        let value = |key: &str| values.iter().find(|(name, _)| name == key).map(|(_, v)| v);
        let text = |key: &str| value(key).and_then(Value::as_str).unwrap_or_default().trim().to_owned();
        if let Some(content) = worded(name, &text("message")) {
            self.command_picker.reset();
            let content = self.editable(&content, cx);
            self.composer.update(cx, |state, cx| state.set_value(content, window, cx));
            return self.submit(false, window, cx);
        }
        let reason = Some(text("reason")).filter(|r| !r.is_empty());
        let user = text("user");
        let guild = self.guild_id.clone();
        self.command_picker.reset();
        self.composer.update(cx, |state, cx| state.set_value("", window, cx));
        self.has_draft = !self.pending_files.is_empty();
        self.drafts.clear(&channel.id);
        self.save_drafts_soon(cx);
        self.redraw_main(cx);
        match (name, guild) {
            ("msg", _) => self.message_someone(channel.id, user, text("message"), window, cx),
            ("nick", Some(guild)) => self.rename_here(channel.id, guild, text("new_nick"), cx),
            ("thread", Some(_)) => self.start_thread(channel, text("name"), text("message"), window, cx),
            ("kick" | "ban" | "timeout", Some(guild)) => {
                let seconds = value("delete_messages").or(value("duration")).and_then(Value::as_u64).unwrap_or(0);
                self.moderate_here(name, channel.id, guild, user, seconds, reason, cx);
            }
            _ => {}
        }
    }

    fn rename_here(&mut self, channel_id: String, guild_id: String, nick: String, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        if !self.lists_built_in("nick") {
            return self.say_here(&channel_id, "You do not have the **Change Nickname** permission on this server.", cx);
        }
        cx.spawn(async move |this, cx| {
            let result = client.modify_my_member(&guild_id, json!({ "nick": nick })).await;
            let says = match (result, nick.is_empty()) {
                (Ok(_), true) => "Your nickname on this server has been reset.".to_owned(),
                (Ok(_), false) => format!("Your nickname on this server has been changed to **{nick}**."),
                (Err(_), _) => "Your nickname could not be changed on this server.".to_owned(),
            };
            this.update(cx, |this, cx| this.say_here(&channel_id, &says, cx)).ok();
        })
        // lint-allow(detached-task): one request, then it ends
        .detach();
    }

    #[allow(clippy::too_many_arguments)]
    fn moderate_here(&mut self, name: &str, channel_id: String, guild_id: String, user_id: String, seconds: u64, reason: Option<String>, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        if !self.lists_built_in(name) {
            return self.say_here(&channel_id, &format!("You do not have the appropriate permissions to {name} that user."), cx);
        }
        let member = format!("/guilds/{guild_id}/members/{user_id}");
        let who = format!("<@{user_id}>");
        let until = chrono::Utc::now() + chrono::Duration::seconds(i64::try_from(seconds).unwrap_or(0));
        let (method, path, body, done) = match name {
            "kick" => (Method::DELETE, member, None, format!("{who} was kicked from the server.")),
            "ban" => (Method::PUT, format!("/guilds/{guild_id}/bans/{user_id}"), Some(json!({ "delete_message_seconds": seconds })), format!("{who} was banned from the server.")),
            _ => (Method::PATCH, member, Some(json!({ "communication_disabled_until": until.to_rfc3339() })), format!("{who} timed out for {seconds} seconds.")),
        };
        let failed = format!("Oops! We encountered an error when trying to {name} that user.");
        cx.spawn(async move |this, cx| {
            let result = client.call_with_reason(method, path, body, reason.as_deref()).await;
            this.update(cx, |this, cx| this.say_here(&channel_id, if result.is_ok() { &done } else { &failed }, cx)).ok();
        })
        // lint-allow(detached-task): one request, then it ends
        .detach();
    }

    // `/msg`: the message goes to their DM, which opens.
    fn message_someone(&mut self, channel_id: String, user_id: String, content: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        cx.spawn_in(window, async move |this, cx| {
            let dm = client.open_dm(&user_id).await;
            this.update_in(cx, |this, window, cx| {
                let (Ok(dm), Some(me)) = (dm, this.me.clone()) else {
                    return this.say_here(&channel_id, "Oops! We encountered an error when trying to message that user.", cx);
                };
                if !this.dms.iter().any(|d| d.id == dm.id) {
                    this.upsert_dm(dm.clone(), cx);
                }
                this.guild_id = None;
                this.open_channel(dm.clone(), window, cx);
                this.send_text(dm, me, content, None, false, Default::default(), cx);
            })
            .ok();
        })
        // lint-allow(detached-task): one request, then it ends
        .detach();
    }

    fn start_thread(&mut self, parent: Channel, name: String, content: String, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(client), Some(me)) = (self.client.clone(), self.me.clone()) else { return };
        let guild_id = self.guild_id.clone().unwrap_or_default();
        let body = crate::thread_state::new_thread_body(&name, &parent, false, false);
        cx.spawn_in(window, async move |this, cx| {
            let made = client.call(Method::POST, format!("/channels/{}/threads", parent.id), Some(body)).await;
            this.update_in(cx, |this, window, cx| {
                let thread = match made {
                    Ok(made) => crate::discord::parse_channel(&made, &guild_id),
                    Err(error) => return this.show_failure(error, cx),
                };
                let Some(thread) = thread else { return };
                this.slowmode_thread_started(&parent.id, cx);
                this.open_thread_panel(thread.clone(), window, cx);
                this.send_text(thread, me, content, None, false, Default::default(), cx);
            })
            .ok();
        })
        // lint-allow(detached-task): one request, then it ends
        .detach();
    }

    /// A message only you see, from Waffle itself: never sent, and gone when you dismiss it.
    pub(crate) fn say_here(&mut self, channel_id: &str, text: &str, cx: &mut Context<Self>) {
        // Just after the newest message, so reading up to it never marks one still to come as read.
        let newest = self.feeds.get(channel_id).and_then(|f| f.messages.iter().rev().find_map(|m| m.id.parse::<u64>().ok()));
        let id = newest.map_or_else(crate::nonce, |id| (id + 1).to_string());
        let message = Message {
            id,
            channel_id: channel_id.to_owned(),
            guild_id: self.guild_id.clone(),
            author: User { id: "1".into(), name: "Waffle".into(), username: "waffle".into(), bot: true, ..Default::default() },
            content: text.to_owned(),
            timestamp: chrono::Utc::now().to_rfc3339(),
            state: SendState::Sent,
            flags: EPHEMERAL,
            ..Default::default()
        };
        self.push_local(message, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::component::input::InlineToken;

    #[test]
    fn words_go_before_the_face() {
        assert_eq!(typed("/shrug").as_deref(), Some(SHRUG));
        assert_eq!(typed("/shrug who knows").unwrap(), format!("who knows {SHRUG}"));
        assert_eq!(typed("/me waves").as_deref(), Some("_waves_"));
        assert_eq!(typed("/spoiler he wins").as_deref(), Some("||he wins||"));
        assert_eq!(typed("/me"), None);
        assert_eq!(typed("/shrugs hi"), None);
        assert_eq!(typed("shrug"), None);
    }

    #[test]
    fn servers_have_more_of_them() {
        let names = |server| with_built_ins(CommandIndex::default(), server).commands.iter().map(AppCommand::name).collect::<Vec<_>>();
        assert!(!names(false).contains(&"kick".to_owned()));
        assert!(names(true).contains(&"kick".to_owned()));
        assert!(names(false).contains(&"msg".to_owned()));
    }

    #[test]
    fn a_message_option_keeps_its_mentions() {
        let content = InputContent::new("/shrug message:hi @Ferris!").with_token(18..25, InlineToken::new("<@42>", "@Ferris")).unwrap();
        assert_eq!(wire_in(&content, 15..26), "hi <@42>!");
    }
}
