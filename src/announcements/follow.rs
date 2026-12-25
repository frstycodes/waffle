// Following an announcement channel: the dialog that picks one of your servers and a channel in it, each from a list
// you can type to narrow, and the request behind it.
use gpui_kit::{
    Entity, Focusable,
    component::input::{InputEvent, InputState},
};

use super::*;

pub(super) const FOLLOW_WIDTH: f32 = 480.;

pub(super) struct Follow {
    source: Channel,
    guild_id: Option<String>,
    channel_id: Option<String>,
    following: bool,
    error: Option<&'static str>,
    // The list that's open, and what's typed in it.
    picking: Option<Pick>,
    search: Entity<InputState>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pick {
    Guild,
    Channel,
}

fn named(name: &str, typed: &str) -> bool {
    name.to_lowercase().contains(&typed.trim().to_lowercase())
}

impl Waffle {
    pub(crate) fn open_follow(&mut self, source: Channel, window: &mut Window, cx: &mut Context<Self>) {
        let (guild_id, channel_id) = self.default_destination();
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search"));
        // lint-allow(detached-task): the subscription ends when the input, held in the dialog, drops
        cx.subscribe(&search, |this, _, _: &InputEvent, cx| this.redraw_overlays(cx)).detach();
        self.announcements.dialog = Some(Dialog::Follow(Box::new(Follow { source, guild_id, channel_id, following: false, error: None, picking: None, search })));
        self.redraw_overlays(cx);
    }

    // Every server with a text channel you can manage webhooks in, and those channels.
    fn follow_destinations(&self) -> Vec<(&Guild, Vec<&Channel>)> {
        let me = self.my_id();
        self.guilds
            .iter()
            .map(|g| (g, g.viewable(me, g.channels.iter()).filter(|c| c.kind == ChannelKind::Text && c.raw_type == 0 && g.channel_permissions(me, c) & perm::MANAGE_WEBHOOKS != 0).collect::<Vec<_>>()))
            .filter(|(_, channels)| !channels.is_empty())
            .collect()
    }

    // The last place followed into while it still qualifies, else the first server's general.
    fn default_destination(&self) -> (Option<String>, Option<String>) {
        let destinations = self.follow_destinations();
        let still_open = self.prefs.follow_destination.as_ref().filter(|(guild, channel)| destinations.iter().any(|(g, cs)| g.id == *guild && cs.iter().any(|c| c.id == *channel)));
        if let Some((guild, channel)) = still_open {
            return (Some(guild.clone()), Some(channel.clone()));
        }
        destinations.first().map_or((None, None), |(g, channels)| (Some(g.id.clone()), default_channel(channels)))
    }

    fn follow_mut(&mut self) -> Option<&mut Follow> {
        match &mut self.announcements.dialog {
            Some(Dialog::Follow(follow)) => Some(follow.as_mut()),
            _ => None,
        }
    }

    fn open_pick(&mut self, pick: Pick, window: &mut Window, cx: &mut Context<Self>) {
        let Some(follow) = self.follow_mut() else { return };
        follow.picking = (follow.picking != Some(pick)).then_some(pick);
        let search = follow.search.clone();
        search.update(cx, |state, cx| {
            state.set_placeholder(if pick == Pick::Guild { "Search servers" } else { "Search channels" }, window, cx);
            state.set_value("", window, cx);
        });
        let focus = search.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        self.redraw_overlays(cx);
    }

    fn close_pick(&mut self, cx: &mut Context<Self>) {
        if self.follow_mut().is_some_and(|f| f.picking.take().is_some()) {
            self.redraw_overlays(cx);
        }
    }

    fn pick_follow_guild(&mut self, guild_id: String, cx: &mut Context<Self>) {
        let channel_id = self.follow_destinations().into_iter().find(|(g, _)| g.id == guild_id).and_then(|(_, channels)| default_channel(&channels));
        if let Some(follow) = self.follow_mut() {
            (follow.guild_id, follow.channel_id, follow.error, follow.picking) = (Some(guild_id), channel_id, None, None);
        }
        self.redraw_overlays(cx);
    }

    fn pick_follow_channel(&mut self, channel_id: String, cx: &mut Context<Self>) {
        if let Some(follow) = self.follow_mut() {
            (follow.channel_id, follow.error, follow.picking) = (Some(channel_id), None, None);
        }
        self.redraw_overlays(cx);
    }

    fn follow(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        let Some(follow) = self.follow_mut() else { return };
        let (Some(guild_id), Some(channel_id)) = (follow.guild_id.clone(), follow.channel_id.clone()) else { return };
        if follow.following {
            return;
        }
        (follow.following, follow.error) = (true, None);
        let source = follow.source.id.clone();
        cx.spawn(async move |this, cx| {
            let result = client.call_raw(Method::POST, format!("/channels/{source}/followers"), Some(json!({ "webhook_channel_id": channel_id }))).await;
            this.update(cx, |this, cx| {
                this.settle_follow(guild_id, channel_id, result, cx);
                this.redraw_overlays(cx);
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): ends itself once its request resolves, and holds only a weak handle
        self.redraw_overlays(cx);
    }

    fn settle_follow(&mut self, guild_id: String, channel_id: String, result: Result<(u16, Value), String>, cx: &mut Context<Self>) {
        if succeeded(&result) {
            self.update_prefs(cx, |p| p.follow_destination = Some((guild_id, channel_id)));
            let adjective = ADJECTIVES.choose(&mut rand::thread_rng()).copied().unwrap_or("snazzy");
            self.announcements.dialog = Some(Dialog::Followed(adjective));
            return;
        }
        let too_many = matches!(&result, Ok((_, body)) if body["code"].as_u64() == Some(TOO_MANY_WEBHOOKS));
        if let Some(follow) = self.follow_mut() {
            (follow.following, follow.error) = (false, Some(if too_many { TOO_MANY_WEBHOOKS_TEXT } else { FOLLOW_FAILED }));
        }
    }

    pub(super) fn follow_dialog(&self, follow: &Follow, cx: &mut Context<Self>) -> Div {
        let destinations = self.follow_destinations();
        let guild = destinations.iter().find(|(g, _)| follow.guild_id.as_ref() == Some(&g.id));
        let channel = guild.and_then(|(_, channels)| channels.iter().find(|c| follow.channel_id.as_ref() == Some(&c.id)));
        let source_guild = self.channel_by_id(&follow.source.id).map(|(g, _)| g);
        let head = ui::row()
            .items_start()
            .gap_3()
            .child(dialog_title("Add this channel's updates to your server!", cx).flex_1().min_w_0())
            .child(ui::Button::close("follow-close").on_click(cx.listener(|this, _, _, cx| this.close_announcement_dialog(cx))));
        let source = ui::row()
            .gap_2p5()
            .py_2p5()
            .px_3()
            .squircle(RADIUS_MD)
            .bg(palette::surface(Level::Page, cx))
            .children(source_guild.map(|g| ui::server_tile(g.icon.as_deref(), &g.name, 32., cx)))
            .child(
                ui::col()
                    .children(source_guild.map(|g| ui::line(g.name.clone()).font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx))))
                    .child(ui::row().gap_1().text_size(ui::TEXT_XS).text_color(palette::muted(cx)).child(Icon::new(Glyph::Megaphone).size(ui::ICON_SM)).child(follow.source.name.clone())),
            );
        let intro = div()
            .text_color(palette::muted(cx))
            .child("Select where you want these updates to go. You can remove this at any time in Server Settings > Integrations > Channels Followed.")
            .when(follow.source.props.nsfw, |d| d.child(div().text_color(palette::danger_ink(cx)).child("Note: This is an age-restricted channel.")));
        let server_select = ui::Select::new("follow-server", None, guild.map_or(SharedString::from("Select a server"), |(g, _)| g.name.clone().into()), follow.picking == Some(Pick::Guild), cx)
            .disabled(destinations.is_empty())
            .on_click(cx.listener(|this, _, window, cx| this.open_pick(Pick::Guild, window, cx)));
        let channel_select = ui::Select::new("follow-channel", Some(Glyph::Hashtag), channel.map_or(SharedString::from("Select a channel"), |c| c.name.clone().into()), follow.picking == Some(Pick::Channel), cx)
            .disabled(guild.is_none())
            .on_click(cx.listener(|this, _, window, cx| this.open_pick(Pick::Channel, window, cx)));
        let typed = follow.search.read(cx).value().to_string();
        let list = follow.picking.map(|pick| {
            let rows = match pick {
                Pick::Guild => destinations
                    .iter()
                    .filter(|(g, _)| named(&g.name, &typed))
                    .map(|(g, _)| {
                        let id = g.id.clone();
                        let row = ui::DropdownMenuItem::new(SharedString::from(format!("follow-guild-{}", g.id)), cx).child(ui::server_tile(g.icon.as_deref(), &g.name, ui::AVATAR_XS, cx)).child(ui::line(g.name.clone()));
                        row.on_click(cx.listener(move |this, _, _, cx| this.pick_follow_guild(id.clone(), cx))).into_any_element()
                    })
                    .collect(),
                Pick::Channel => guild
                    .into_iter()
                    .flat_map(|(_, channels)| channels)
                    .filter(|c| named(&c.name, &typed))
                    .map(|c| {
                        let id = c.id.clone();
                        let row = ui::DropdownMenuItem::new(SharedString::from(format!("follow-channel-{}", c.id)), cx).child(Icon::new(Glyph::Hashtag).size(ui::ICON_MD)).child(ui::line(c.name.clone()));
                        row.on_click(cx.listener(move |this, _, _, cx| this.pick_follow_channel(id.clone(), cx))).into_any_element()
                    })
                    .collect(),
            };
            let this = cx.weak_entity();
            let close = move |_: &mut Window, cx: &mut gpui_kit::App| {
                this.update(cx, |this, cx| this.close_pick(cx)).ok();
            };
            let empty = if pick == Pick::Guild { "No servers found" } else { "No channels found" };
            (pick, ui::Combobox::list("follow-pick", &follow.search, rows, empty, ui::CONTROL_MD, close))
        });
        let (server_list, channel_list) = match list {
            Some((Pick::Guild, list)) => (Some(list), None),
            Some((Pick::Channel, list)) => (None, Some(list)),
            None => (None, None),
        };
        let hint = match follow.error {
            Some(error) => ui::FieldError::new(error, cx),
            None if destinations.is_empty() => div().text_size(ui::TEXT_XS).text_color(palette::danger_ink(cx)).child(NO_WEBHOOK_SERVERS),
            None => ui::FieldDescription::new("Only servers and channels you have webhook permissions in are shown.", None, cx),
        };
        let ready = channel.is_some();
        ui::DialogContent::new()
            .child(head)
            .child(source)
            .child(intro)
            .child(ui::Field::new("Send to", cx).child(div().relative().child(server_select).children(server_list)))
            .child(ui::Field::new("Select channel", cx).child(div().relative().child(channel_select).children(channel_list)).child(hint))
            .child(
                footer().child(self.cancel_button("follow-cancel", cx)).child(
                    ui::Button::new("follow-confirm")
                        .disabled(!ready)
                        .loading(follow.following.then_some("Following…"))
                        .child("Follow")
                        .on_click(cx.listener(|this, _, _, cx| this.follow(cx))),
                ),
            )
    }
}
