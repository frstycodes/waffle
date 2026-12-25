// The menus about what the stage shows: a stream tile's own, the stage's (its background and the bar's More Options),
// your stream's from the share button, and the stream options Go Live shares with them.
use super::*;
use crate::menu::{label, slider};

// Discord's stream presets: what they send, as (height, fps).
pub(crate) const SMOOTHER: (u32, u32) = (720, 60);
pub(crate) const CLEARER: (u32, u32) = (0, 5);
const RESOLUTIONS: [(u32, &str); 5] = [(480, "480p"), (720, "720p"), (1080, "1080p"), (1440, "1440p"), (0, "Source")];
const RATES: [u32; 4] = [5, 15, 30, 60];

// Which of your own pictures a "Show My..." switch hides from you alone.
#[derive(Clone, Copy, PartialEq, Eq)]
enum OwnPicture {
    Camera,
    Stream,
}

impl OwnPicture {
    fn notice(self) -> &'static str {
        match self {
            OwnPicture::Camera => "Unchecking \"Show My Own Camera\" doesn\u{2019}t end your video, it just hides it from your own personal view. Others in this voice channel will still see your camera. If that\u{2019}s what you wanted, confirm below.",
            OwnPicture::Stream => "Unchecking \"Show My Screen Share\" doesn\u{2019}t end your stream, it just hides it from your own personal view. Others in this voice channel will still see your stream. If that\u{2019}s what you wanted, confirm below.",
        }
    }
}

impl Waffle {
    // A stream tile's Options (and its right-click), in Discord's order: watch or stop and mute, volume, pop out,
    // attenuation, what the picture does, then the streamer.
    pub(super) fn open_stream_tile_menu(&mut self, streamer_id: String, at: Point<Pixels>, cx: &mut Context<Self>) {
        cx.stop_propagation();
        self.open_live_menu(at, move |this, _| this.stream_tile_menu(&streamer_id), cx);
    }

    fn stream_tile_menu(&self, streamer_id: &str) -> Vec<Entry> {
        let Some(call) = &self.call else { return Vec::new() };
        let me = self.me.as_ref().is_some_and(|m| m.id == streamer_id);
        let watching = call.watched(streamer_id).is_some();
        let id = || streamer_id.to_owned();
        let key = format!("stream:{streamer_id}");
        let mut entries = Vec::new();
        entries.push(match (me, watching) {
            (true, _) => item("Stop Streaming", |this, _, cx| this.toggle_screen_share(cx)).icon(Glyph::ScreenOff).entry(),
            (false, true) => {
                let id = id();
                item("Stop Watching", move |this, _, cx| this.unwatch_stream(&id, cx)).icon(Glyph::ScreenOff).entry()
            }
            (false, false) => {
                let id = id();
                item("Watch Stream", move |this, _, cx| this.watch_stream(id.clone(), cx)).entry()
            }
        });
        if watching && !me {
            entries.extend(self.stream_sound(streamer_id));
            entries.push(Entry::Separator);
            let key = key.clone();
            entries.extend(self.stream_code_entry(streamer_id));
            entries.push(item("Pop Out Stream", move |this, _, cx| this.pop_out_feed(key.clone(), cx)).icon(Glyph::Open).entry());
        }
        if watching {
            let (id, span) = (id(), super::zoom::MAX_ZOOM - 1.);
            entries.push(slider("Stream Zoom", format!("stream-zoom-{streamer_id}"), (self.stream_zoom(streamer_id) - 1.) / span, move |this, f, cx| this.set_stream_zoom(&id, 1. + f * span, cx)));
        }
        entries.push(Entry::Separator);
        if watching && !me {
            entries.extend(self.attenuation_entries());
            entries.push(Entry::Separator);
        }
        let focused = self.call_focus.as_deref() == Some(key.as_str());
        entries.push(item(if focused { "Unfocus This Person" } else { "Focus This Person" }, move |this, _, cx| this.toggle_focus(key.clone(), cx)).entry());
        entries.push(item("Fit stream to container", |this, _, cx| this.update_prefs(cx, |p| p.fill_streams = !p.fill_streams)).checked(self.prefs.fill_streams).entry());
        if me {
            entries.push(self.own_picture_entry(OwnPicture::Stream));
            entries.push(
                item("Pause Preview When Waffle Isn\u{2019}t Focused", |this, _, cx| this.update_prefs(cx, |p| p.pause_unfocused_preview = !p.pause_unfocused_preview))
                    .checked(self.prefs.pause_unfocused_preview)
                    .entry(),
            );
        }
        entries.push(self.non_video_entry(&call.channel.id));
        entries.push(Entry::Separator);
        let profile = id();
        entries.push(item("Profile", move |this, _, cx| this.open_voice_full_profile(&profile, cx)).icon(Glyph::UserCircle).entry());
        if !me {
            let id = id();
            entries.push(item("Message", move |this, window, cx| this.message_user(id.clone(), window, cx)).icon(Glyph::ChatRound).entry());
        }
        entries
    }

    // A watched stream's Mute and volume.
    fn stream_sound(&self, streamer_id: &str) -> [Entry; 2] {
        let volume = self.stream_volume(streamer_id);
        let (mute, set) = (streamer_id.to_owned(), streamer_id.to_owned());
        [
            item("Mute", move |this, _, cx| this.toggle_stream_mute(&mute, cx)).checked(volume == 0.).entry(),
            slider("Stream Volume", format!("stream-volume-{streamer_id}"), volume / 2., move |this, f, cx| this.set_stream_volume(&set, f * 2., cx)),
        ]
    }

    // Discord's Stream Attenuation switch, and its strength while on.
    fn attenuation_entries(&self) -> Vec<Entry> {
        let on = self.prefs.stream_attenuation;
        let mut entries = vec![
            item("Stream Attenuation", |this, _, cx| this.update_prefs(cx, |p| p.stream_attenuation = !p.stream_attenuation))
                .hint("Automatically reduce stream volume when people are talking.")
                .checked(on)
                .entry(),
        ];
        if on {
            let strength = f32::from(self.prefs.stream_attenuation_strength) / 100.;
            entries.push(slider("Stream Attenuation Strength", "stream-attenuation-strength", strength, |this, f, cx| this.update_prefs(cx, |p| p.stream_attenuation_strength = (f * 100.).round() as u8)));
        }
        entries
    }

    // The focused stream's volume button beside Pop Out.
    pub(super) fn open_stream_volume(&mut self, streamer_id: String, at: Point<Pixels>, cx: &mut Context<Self>) {
        cx.stop_propagation();
        self.open_live_menu(at, move |this, _| this.stream_sound(&streamer_id).into_iter().chain([Entry::Separator]).chain(this.attenuation_entries()).collect(), cx);
    }

    fn non_video_entry(&self, channel_id: &str) -> Entry {
        let shown = !self.prefs.video_only_channels.iter().any(|c| c == channel_id);
        let channel = channel_id.to_owned();
        item("Show Non-Video Participants", move |this, _, cx| this.update_prefs(cx, |p| crate::user_menu::toggle(&mut p.video_only_channels, &channel))).checked(shown).entry()
    }

    fn own_picture_entry(&self, which: OwnPicture) -> Entry {
        let (label, shown) = match which {
            OwnPicture::Camera => ("Show My Own Camera", !self.prefs.own_camera_hidden),
            OwnPicture::Stream => ("Show My Screen Share", !self.self_stream_hidden()),
        };
        item(label, move |this, _, cx| this.toggle_own_picture(which, cx)).checked(shown).entry()
    }

    // Hiding your own picture says first that others still see it, until told not to ask.
    fn toggle_own_picture(&mut self, which: OwnPicture, cx: &mut Context<Self>) {
        let hiding = match which {
            OwnPicture::Camera => !self.prefs.own_camera_hidden,
            OwnPicture::Stream => !self.self_stream_hidden(),
        };
        let flip = move |this: &mut Self, cx: &mut Context<Self>| match which {
            OwnPicture::Camera => this.update_prefs(cx, |p| p.own_camera_hidden = !p.own_camera_hidden),
            OwnPicture::Stream => this.toggle_self_stream_hidden(cx),
        };
        if !hiding || !self.prefs.self_hide_notice {
            return flip(self, cx);
        }
        self.confirm("Are you sure?", which.notice(), "Okay", move |this, _, cx| flip(this, cx), cx);
        self.set_dialog_plain();
        self.set_dialog_check("Don't ask again", |this, cx| this.update_prefs(cx, |p| p.self_hide_notice = false));
    }

    pub(crate) fn self_stream_hidden(&self) -> bool {
        self.call.as_ref().is_some_and(|c| self.prefs.hidden_self_streams.contains(&c.channel.id))
    }

    pub(crate) fn toggle_self_stream_hidden(&mut self, cx: &mut Context<Self>) {
        let Some(channel) = self.call.as_ref().map(|c| c.channel.id.clone()) else { return };
        self.update_prefs(cx, |p| crate::user_menu::toggle(&mut p.hidden_self_streams, &channel));
    }

    // The stage's menu, from its background and the bar's More Options: inviting, the view, then the call itself.
    pub(super) fn open_stage_menu(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        cx.stop_propagation();
        self.load_call_regions(cx);
        self.load_consoles(cx);
        self.open_live_menu(at, |this, _| this.stage_menu(), cx);
    }

    fn stage_menu(&self) -> Vec<Entry> {
        let Some(call) = &self.call else { return Vec::new() };
        let channel = call.channel.id.clone();
        let mut entries = Vec::new();
        if let Some(guild) = call.guild_id.clone() {
            let channel = channel.clone();
            entries.push(item("Invite to Voice", move |this, window, cx| this.show_invite(guild.clone(), channel.clone(), window, cx)).icon(Glyph::GroupPlus).entry());
            entries.push(Entry::Separator);
        }
        if self.call_focus.is_some() {
            entries.push(
                item("Grid View", |this, _, cx| {
                    this.call_focus = None;
                    cx.notify(); // lint-allow(global-notify): dropping the focus swaps the stage layout (main) and the activity frame
                })
                .entry(),
            );
        }
        if call.camera_on || self.prefs.own_camera_hidden {
            entries.push(self.own_picture_entry(OwnPicture::Camera));
        }
        if call.sharing.is_some() {
            entries.push(self.own_picture_entry(OwnPicture::Stream));
        }
        entries.push(self.non_video_entry(&channel));
        if call.guild_id.is_some() {
            let on = self.call_previews_enabled(&channel);
            entries.push(item("Show New Message Previews", move |this, _, cx| this.toggle_call_previews(&channel, cx)).checked(on).entry());
        }
        entries.push(Entry::Separator);
        entries.extend(self.console_entries());
        entries.extend(self.region_entry());
        entries.push(item("Voice & Video Settings", |this, window, cx| this.open_settings(Page::VoiceVideo, window, cx)).icon(Glyph::Settings).entry());
        entries.push(Entry::Separator);
        entries.push(item("Disconnect", |this, _, cx| this.leave_voice(cx)).danger().icon(Glyph::CallEnd).entry());
        entries
    }

    // A DM or group call's region, which anyone in it may change; a server's is its channel's setting.
    fn region_entry(&self) -> Option<Entry> {
        let call = self.call.as_ref().filter(|c| c.guild_id.is_none())?;
        if self.stage_ui.regions.is_empty() {
            return None;
        }
        let now = self.stage_ui.call_regions.get(&call.channel.id).cloned().flatten();
        let mut choices = vec![item("Automatic", |this, _, cx| this.set_call_region(None, cx)).radio_button(now.is_none()).entry()];
        choices.extend(self.stage_ui.regions.iter().map(|(id, name)| {
            let to = id.clone();
            item(name.clone(), move |this, _, cx| this.set_call_region(Some(to.clone()), cx)).radio_button(now.as_ref() == Some(id)).entry()
        }));
        let hint = now.map_or_else(|| "Automatic".to_owned(), |id| self.stage_ui.regions.iter().find(|(r, _)| *r == id).map_or(id, |(_, name)| name.clone()));
        Some(submenu("Region", choices).hint(hint).entry())
    }

    fn load_call_regions(&mut self, cx: &mut Context<Self>) {
        let private = self.call.as_ref().is_some_and(|c| c.guild_id.is_none());
        let Some(client) = self.client.clone().filter(|_| private && self.stage_ui.regions.is_empty()) else { return };
        cx.spawn(async move |this, cx| {
            let Ok(reply) = client.call(discord::Method::GET, "/voice/regions".into(), None).await else { return };
            this.update(cx, |this, cx| {
                this.stage_ui.regions = parse_regions(&reply);
                cx.notify(); // lint-allow(global-notify): the open menu is an overlay, which only follows the app
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): a one-shot request that ends when it returns, holding a WeakEntity
    }

    fn set_call_region(&mut self, region: Option<String>, cx: &mut Context<Self>) {
        let Some(channel) = self.call.as_ref().map(|c| c.channel.id.clone()) else { return };
        let Some(client) = self.client.clone() else { return };
        let before = self.stage_ui.call_regions.insert(channel.clone(), region.clone()).flatten();
        cx.spawn(async move |this, cx| {
            let sent = client.call(discord::Method::PATCH, format!("/channels/{channel}/call"), Some(serde_json::json!({ "region": region }))).await;
            if let Err(error) = sent {
                eprintln!("call region {channel}: {error}");
                this.update(cx, |this, cx| {
                    this.stage_ui.call_regions.insert(channel, before);
                    this.show_failure("Couldn't change the call's region. Try again in a moment.", cx);
                })
                .ok();
            }
        })
        .detach(); // lint-allow(detached-task): a one-shot request that ends when it returns, holding a WeakEntity
    }

    // The share button's menu while live or watching (Discord's manage-streams): every watched stream to stop, then
    // your own stream's source, quality and sound.
    pub(crate) fn open_stream_menu(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        cx.stop_propagation();
        self.open_live_menu(at, |this, cx| this.stream_menu(cx), cx);
    }

    pub(super) fn stream_menu(&self, cx: &App) -> Vec<Entry> {
        let Some(call) = &self.call else { return Vec::new() };
        let mut entries: Vec<Entry> = call
            .watching
            .iter()
            .map(|w| {
                let id = w.streamer_id.clone();
                item("Stop Watching", move |this, _, cx| this.unwatch_stream(&id, cx)).hint(self.user_name(&w.streamer_id, cx)).entry()
            })
            .collect();
        entries.push(Entry::Separator);
        if call.sharing.is_none() {
            entries.push(item("Share Your Screen", |this, _, cx| this.open_share_picker(cx)).icon(Glyph::ShareScreen).entry());
            return entries;
        }
        entries.push(item("Change Windows", |this, _, cx| this.open_share_picker(cx)).hint("Pick another window or screen").icon(Glyph::ShareScreen).entry());
        entries.push(submenu("Stream Quality", self.quality_entries()).hint(quality_label(self.prefs.stream_resolution, self.prefs.stream_fps)).entry());
        entries.push(
            item("Mute Stream Audio", |this, _, cx| {
                this.update_prefs(cx, |p| p.stream_audio = !p.stream_audio);
                this.apply_stream_options();
            })
            .checked(!self.prefs.stream_audio)
            .entry(),
        );
        entries.push(self.hide_preview_entry());
        entries.push(Entry::Separator);
        entries.push(item("Stop Streaming", |this, _, cx| this.toggle_screen_share(cx)).icon(Glyph::ScreenOff).danger().entry());
        entries
    }

    fn hide_preview_entry(&self) -> Entry {
        let shown = self.account_settings.stream_previews;
        item("Hide Stream Preview", move |this, _, cx| this.set_stream_previews(!shown, cx)).hint("Users will not be able to see a preview of your stream before joining.").checked(!shown).entry()
    }

    // Discord's stream modes, then a size and rate of your own.
    fn quality_entries(&self) -> Vec<Entry> {
        let (res, fps) = (self.prefs.stream_resolution, self.prefs.stream_fps);
        let preset = |label: &'static str, (height, rate): (u32, u32)| {
            item(label, move |this, _, cx| this.set_stream_quality(Some(height), Some(rate), cx)).hint(quality_label(height, rate)).radio_button((res, fps) == (height, rate)).entry()
        };
        let mut entries = vec![preset("Smoother Video", SMOOTHER), preset("Clearer Text", CLEARER), Entry::Separator, label("Screen Resolution")];
        entries.extend(RESOLUTIONS.iter().map(|&(value, label)| item(label, move |this, _, cx| this.set_stream_quality(Some(value), None, cx)).radio_button(res == value).entry()));
        entries.push(Entry::Separator);
        entries.push(label("Frame Rate"));
        entries.extend(RATES.iter().map(|&value| item(format!("{value} FPS"), move |this, _, cx| this.set_stream_quality(None, Some(value), cx)).radio_button(fps == value).entry()));
        entries.push(Entry::Separator);
        entries.push(label("Bitrate"));
        entries.extend(crate::voice::StreamDetail::ALL.map(|detail| {
            item(detail.label(), move |this, _, cx| {
                this.update_prefs(cx, |p| p.stream_detail = detail);
                this.apply_stream_options();
            })
            .radio_button(self.prefs.stream_detail == detail)
            .entry()
        }));
        entries
    }

    pub(crate) fn set_stream_quality(&mut self, resolution: Option<u32>, fps: Option<u32>, cx: &mut Context<Self>) {
        self.update_prefs(cx, |p| {
            p.stream_resolution = resolution.unwrap_or(p.stream_resolution);
            p.stream_fps = fps.unwrap_or(p.stream_fps);
        });
        self.apply_stream_options();
    }
}

// GET /voice/regions as (id, name), without the retired ones.
fn parse_regions(reply: &serde_json::Value) -> Vec<(String, String)> {
    let live = reply.as_array().into_iter().flatten().filter(|r| !r["deprecated"].as_bool().unwrap_or(false));
    live.filter_map(|r| Some((r["id"].as_str()?.to_owned(), r["name"].as_str()?.to_owned()))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retired_regions_are_left_out() {
        let reply = serde_json::json!([{ "id": "rotterdam", "name": "Rotterdam" }, { "id": "eu-west", "name": "EU West", "deprecated": true }]);
        assert_eq!(parse_regions(&reply), [("rotterdam".to_owned(), "Rotterdam".to_owned())]);
    }
}
