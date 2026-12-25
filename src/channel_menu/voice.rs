//! What a voice or stage channel's menu has that a text channel's doesn't.
use super::*;
use crate::discord::{STAGE_TYPE, ScheduledEvent};

impl Waffle {
    // Ending what's on in the channel, for whoever may: its event, else its live stage.
    pub(crate) fn end_live_entry(&self, channel: &Channel, guild_id: &str) -> Option<Entry> {
        let guild = self.guilds.iter().find(|g| g.id == guild_id)?;
        let event = guild.events.iter().find(|e| e.status == ScheduledEvent::ACTIVE && e.channel_id.as_ref() == Some(&channel.id));
        if let Some(event) = event.filter(|e| self.may_manage(e)) {
            let (gid, eid) = (guild_id.to_owned(), event.id.clone());
            return Some(item("End Event", move |this, _, cx| this.confirm_end_event(gid.clone(), eid.clone(), cx)).danger().icon(Glyph::CalendarX).entry());
        }
        let live = channel.raw_type == STAGE_TYPE && guild.stage(&channel.id).is_some() && guild.is_stage_moderator(self.my_id(), channel);
        let id = channel.id.clone();
        live.then(|| item("End Stage", move |this, _, cx| this.open_end_stage(id.clone(), cx)).danger().icon(Glyph::Stop).entry())
    }

    pub(super) fn voice_entries(&self, channel: &Channel, guild_id: &str) -> Vec<Entry> {
        let mut out = Vec::new();
        let connected = self.call.as_ref().is_some_and(|c| c.channel.id == channel.id);
        let sings = self.account_settings.entrance_sound(Some(guild_id)).is_some() && self.has_nitro_soundboard();
        if channel.raw_type != STAGE_TYPE && sings && !connected {
            let quiet = channel.clone();
            out.push(item("Join Without Entrance Sound", move |this, _, cx| {
                this.soundboard.quiet_join = Some(quiet.id.clone());
                this.join_voice(quiet.clone(), cx);
            })
            .icon(Glyph::VolumeOff)
            .entry());
        }
        out.extend(self.transfer_voice_entry(channel));
        let open = channel.clone();
        out.push(item("Open Chat", move |this, window, cx| this.open_channel(open.clone(), window, cx)).icon(Glyph::ChatRound).entry());
        out.extend(self.voice_status_entry(channel));
        let id = channel.id.clone();
        out.push(item("Hide Names", move |this, _, cx| {
            this.update_prefs(cx, |p| match p.hidden_voice_names.iter().position(|c| *c == id) {
                Some(at) => _ = p.hidden_voice_names.remove(at),
                None => p.hidden_voice_names.push(id.clone()),
            });
        })
        .checked(self.prefs.hidden_voice_names.contains(&channel.id))
        .icon(Glyph::EyeSlash)
        .entry());
        let live = self.guilds.iter().find(|g| g.id == guild_id).and_then(|g| g.stage(&channel.id)).filter(|_| channel.raw_type == STAGE_TYPE);
        out.extend(live.cloned().map(|stage| {
            let guild_id = guild_id.to_owned();
            item("Report Stage", move |this, _, cx| this.open_report(crate::report::ReportTarget::Stage { stage: Box::new(stage.clone()), guild_id: guild_id.clone() }, cx)).danger().icon(Glyph::Flag).entry()
        }));
        out
    }
}
