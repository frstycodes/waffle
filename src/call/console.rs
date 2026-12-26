//! Moving the call to a console: PlayStation takes it over the account linked to yours, Xbox by a code its phone app
//! scans. The console joining ends the call here, as any other client of yours does.
// Not verified: no console was at hand; the requests are as Discord's client makes them.
use std::rc::Rc;

use gpui_kit::Render;
use serde_json::{Value, json};

use super::*;
use crate::{login, pick_card::PickCard};

const PLAYSTATION: &str = "playstation";
const XBOX: &str = "xbox";
const TO_PLAYSTATION: &str = "Transfer Voice To PlayStation";
const TO_XBOX: &str = "Transfer Voice to Xbox";
// How long a console has to take the call.
const TAKES: Duration = Duration::from_secs(60);
#[cfg(debug_assertions)]
const DEMO_AT: (f32, f32) = (700., 120.);

// A linked console account; one that isn't linked both ways has to be linked again first.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ConsoleAccount {
    kind: &'static str,
    ready: bool,
}

fn parse_accounts(body: &Value) -> Vec<ConsoleAccount> {
    let linked = body.as_array().into_iter().flatten();
    [XBOX, PLAYSTATION]
        .into_iter()
        .filter_map(|kind| {
            let account = linked.clone().find(|c| c["type"] == kind)?;
            Some(ConsoleAccount { kind, ready: account["two_way_link"] == true && account["revoked"] != true })
        })
        .collect()
}

// The consoles Discord lists, each as (id, name).
fn parse_consoles(body: &Value) -> Vec<(String, String)> {
    let named = |d: &Value| Some((d["id"].as_str()?.to_owned(), d["name"].as_str().filter(|n| !n.is_empty()).unwrap_or("Unnamed").to_owned()));
    body["devices"].as_array().into_iter().flatten().filter_map(named).collect()
}

// The page an Xbox's phone app opens to take the call; a DM's server is 0.
fn xbox_link(channel: (&str, &str), guild: Option<(&str, &str)>, muted: bool, deafened: bool) -> String {
    let text = crate::profile::connections::encode_component;
    let (guild_id, guild_name) = guild.unwrap_or(("0", ""));
    format!("https://discord.com/consoles/xbox-handoff?channelid={}&guildid={guild_id}&channelname={}&guildname={}&muted={muted}&deafened={deafened}", channel.0, text(channel.1), text(guild_name))
}

struct XboxCard {
    code: Rc<login::Modules>,
}

impl Render for XboxCard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("XboxCard");
        let step = |n: &'static str, text: &'static str| ui::row().gap_2().child(ui::Badge::new(n).variant(ui::BadgeVariant::Secondary)).child(ui::line(text).text_color(palette::text(cx)));
        ui::col()
            .gap_4()
            .child(ui::col().gap_2().child(step("1", "Have the mobile Xbox app installed")).child(step("2", "Scan the QR code to join!")))
            .child(ui::row().justify_center().child(login::phone::qr_card(self.code.clone(), cx)))
    }
}

impl Waffle {
    // The stage menu's ways to a console, for the consoles you've linked.
    pub(super) fn console_entries(&self) -> Vec<Entry> {
        if self.call.as_ref().is_none_or(|c| c.channel.raw_type == crate::STAGE_CHANNEL) {
            return Vec::new();
        }
        let entry = |account: &ConsoleAccount| {
            let ConsoleAccount { kind, ready } = *account;
            item(if kind == XBOX { TO_XBOX } else { TO_PLAYSTATION }, move |this, window, cx| match (ready, kind) {
                (false, _) => this.open_settings(Page::Connections, window, cx),
                (true, XBOX) => this.open_xbox_transfer(cx),
                (true, _) => this.open_playstation_transfer(cx),
            })
            .icon(Glyph::Game)
            .entry()
        };
        self.stage_ui.consoles.iter().map(entry).collect()
    }

    pub(super) fn load_consoles(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        cx.spawn(async move |this, cx| {
            let Ok(reply) = client.call(discord::Method::GET, "/users/@me/connections".into(), None).await else { return };
            this.update(cx, |this, cx| {
                let accounts = parse_accounts(&reply);
                if this.stage_ui.consoles != accounts {
                    this.stage_ui.consoles = accounts;
                    cx.notify(); // lint-allow(global-notify): the open menu is an overlay, which only follows the app
                }
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): a one-shot request that ends when it returns, holding a WeakEntity
    }

    fn open_xbox_transfer(&mut self, cx: &mut Context<Self>) {
        let Some(call) = &self.call else { return };
        let guild = call.guild_id.as_ref().and_then(|id| self.guilds.iter().find(|g| g.id == *id)).map(|g| (g.id.as_str(), g.name.as_str()));
        let link = xbox_link((&call.channel.id, &call.channel.name), guild, self.muted || self.deafened, self.deafened);
        let Some(code) = login::Modules::of(&link) else { return self.show_failure("Something went wrong", cx) };
        self.notice(TO_XBOX, "Grab your headset and controller! The Xbox mobile app is required for audio on console.", "Done", cx);
        let card = cx.new(|_| XboxCard { code: Rc::new(code) });
        self.set_dialog_view(card.into());
    }

    fn open_playstation_transfer(&mut self, cx: &mut Context<Self>) {
        self.notice(TO_PLAYSTATION, "", "Cancel", cx);
        let waiting = cx.new(|_| PickCard::new(Vec::new()));
        self.set_dialog_view(waiting.into());
        let Some(client) = self.client.clone() else { return };
        cx.spawn(async move |this, cx| {
            let reply = client.call(discord::Method::GET, "/consoles/playstation/devices".into(), None).await;
            this.update(cx, |this, cx| {
                // Closed while it loaded.
                if this.dialog_title().is_none_or(|title| title != TO_PLAYSTATION) {
                    return;
                }
                match reply {
                    Ok(reply) => this.show_consoles(parse_consoles(&reply), cx),
                    Err(error) => {
                        eprintln!("consoles: {error}");
                        this.alert(TO_PLAYSTATION, "Something went wrong", cx);
                    }
                }
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): a one-shot request that ends when it returns, holding a WeakEntity
    }

    fn show_consoles(&mut self, consoles: Vec<(String, String)>, cx: &mut Context<Self>) {
        if consoles.is_empty() {
            return self.alert(TO_PLAYSTATION, "Unable to find a PS5 to connect to. Make sure your PS5 is registered to the account you have linked here.", cx);
        }
        let card = cx.new(|_| PickCard::new(consoles.iter().map(|(_, name)| name.clone().into()).collect()));
        let body = "Check that your console is turned on, and grab your headset and controller! Transferring this call will route audio input and output through the selected console.";
        let picked = card.clone();
        self.confirm(TO_PLAYSTATION, body, "Transfer Voice", move |this, _, cx| {
            if let Some((id, name)) = consoles.get(picked.read(cx).chosen) {
                this.transfer_to(id.clone(), name.clone(), cx);
            }
        }, cx);
        self.set_dialog_plain();
        self.set_dialog_view(card.into());
        self.set_dialog_note("Not seeing your PS5? Make sure it\u{2019}s associated with the account you have linked.");
    }

    // Asks the console to join; still here a minute on, it didn't.
    fn transfer_to(&mut self, id: String, name: String, cx: &mut Context<Self>) {
        let (Some(client), Some(call)) = (self.client.clone(), &self.call) else { return };
        let (channel, guild, joined) = (call.channel.id.clone(), call.guild_id.clone(), call.joined);
        cx.spawn(async move |this, cx| {
            let asked = async {
                let body = json!({ "analytics_properties": { "handoff_type": "TRANSFER_EXISTING_CALL" } });
                let nonce = client.call(discord::Method::POST, "/consoles/connect-request".into(), Some(body)).await?["nonce"].clone();
                let command = json!({ "command": "connect_voice", "channel_id": channel, "guild_id": guild, "nonce": nonce });
                client.call(discord::Method::POST, format!("/consoles/playstation/devices/{id}/commands"), Some(command)).await
            };
            if let Err(error) = asked.await {
                eprintln!("console transfer: {error}");
                _ = this.update(cx, |this, cx| this.alert("Something went wrong", format!("We weren't able to connect to {name}. Please try again later!"), cx));
                return;
            }
            cx.background_executor().timer(TAKES).await;
            _ = this.update(cx, |this, cx| {
                if this.call.as_ref().is_some_and(|c| c.joined == joined) {
                    this.alert("Something went wrong", "Transfer to console timed out, please check that your console is on and try again.", cx);
                }
            });
        })
        .detach(); // lint-allow(detached-task): two requests and a minute's wait, holding a WeakEntity
    }

    #[cfg(debug_assertions)]
    pub(crate) fn demo_console(&mut self, scene: &str, cx: &mut Context<Self>) {
        self.stage_ui.consoles = vec![ConsoleAccount { kind: XBOX, ready: true }, ConsoleAccount { kind: PLAYSTATION, ready: true }];
        match scene {
            "call-to-xbox" => self.open_xbox_transfer(cx),
            "call-to-playstation" => self.show_consoles(vec![("1".into(), "Living room PS5".into()), ("2".into(), "PS5 in the study with a name nobody ever shortened".into())], cx),
            _ => self.open_stage_menu(gpui_kit::point(px(DEMO_AT.0), px(DEMO_AT.1)), cx),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_consoles_linked_both_ways_are_ready() {
        let body = json!([{ "type": "steam" }, { "type": "playstation", "two_way_link": true }, { "type": "xbox", "two_way_link": true, "revoked": true }]);
        assert_eq!(parse_accounts(&body), [ConsoleAccount { kind: XBOX, ready: false }, ConsoleAccount { kind: PLAYSTATION, ready: true }]);
        assert_eq!(parse_accounts(&json!([])), []);
    }

    #[test]
    fn a_console_without_a_name_is_still_listed() {
        let body = json!({ "devices": [{ "id": "a", "name": "Den" }, { "id": "b", "name": "" }, { "name": "no id" }] });
        assert_eq!(parse_consoles(&body), [("a".to_owned(), "Den".to_owned()), ("b".to_owned(), "Unnamed".to_owned())]);
    }

    #[test]
    fn the_code_says_which_call() {
        let link = xbox_link(("7", "late night"), Some(("3", "Tea & Co")), true, false);
        assert_eq!(link, "https://discord.com/consoles/xbox-handoff?channelid=7&guildid=3&channelname=late%20night&guildname=Tea%20%26%20Co&muted=true&deafened=false");
        assert!(xbox_link(("7", "wren"), None, false, false).contains("guildid=0&"));
    }
}
