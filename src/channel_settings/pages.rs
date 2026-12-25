// The pages of channel settings: Overview, Permissions, Invites and Webhooks, each a column of rows.
use crate::ui::Icon;
use super::*;

impl Waffle {
    pub(super) fn overview_page(&self, channel: &Channel, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let view = self.channel_settings.as_ref().expect("channel settings are open");
        let props = view.draft.props.clone();
        let voice = matches!(channel.raw_type, 2 | 13);
        let category = channel.kind == ChannelKind::Category;
        let forum = matches!(channel.raw_type, 15 | 16);
        let mut out = Vec::new();

        let name_focus = view.name.read(cx).focus_handle(cx);
        let emoji = ui::Button::new("cs-name-emoji").variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconSm).icon(Glyph::Emoji).tooltip_text("Add emoji").on_click(cx.listener(|this, _, window, cx| this.open_emoji_picker(crate::EmojiTarget::ChannelName, window, cx)));
        let name = ui::Field::new(if category { "Category Name" } else { "Channel name" }, cx).child(ui::Input::new("cs-name", Input::new(&view.name).appearance(false), &name_focus).leading(Icon::new(channel_glyph(channel)).size(ui::ICON_MD)).trailing(emoji));
        let topic = (!voice && !category).then(|| {
            let focus = view.topic.read(cx).focus_handle(cx);
            let count = view.topic.read(cx).value().chars().count();
            let cap = topic_max(channel.raw_type);
            ui::Field::new(if forum { "Post guidelines" } else { "Topic" }, cx)
                .child(ui::Textarea::new("cs-topic", Textarea::new(&view.topic).appearance(false).px_0().text_size(ui::TEXT_SM), &focus).error(count > cap))
                .child(ui::FieldDescription::new("Shows in the channel header.", Some(format!("{count} / {cap}").into()), cx))
        });
        out.push(ui::settings_group(if category || voice { "Name" } else { "Name and topic" }, cx).child(ui::Card::new(cx).p_4().gap_4().child(name).children(topic)).into_any_element());
        if forum {
            out.extend(self.forum_settings(channel, window, cx));
        }
        if category {
            return out;
        }

        if voice {
            let cap = self.guilds.iter().find(|g| g.id == view.guild_id).map_or(96_000, |g| bitrate_cap(g.premium_tier, channel.raw_type == 13));
            let bitrate = props.bitrate.clamp(8_000, cap);
            let fraction = (bitrate - 8_000) as f32 / (cap - 8_000) as f32;
            let bitrate_row = ui::Item::setting("cs-bitrate", false, cx)
                .flex_col()
                .items_stretch()
                .gap_3()
                .child(ui::row().items_start().gap_4().child(ui::settings_text("Bitrate", Some(if bitrate > 64_000 { "ALL THE BITS! Going above 64 kbps may adversely affect people on poor connections." } else { "Higher sounds better and costs slow connections more" }), cx)).child(value_text(format!("{} kbps", bitrate / 1000), cx)))
                .child(self.range("cs-bitrate".into(), fraction, crate::settings::Fill::Accent, move |this, f, cx| {
                    let kbps = (8. + f.clamp(0., 1.) * (cap - 8_000) as f32 / 1000.).round() as u32;
                    this.edit_draft(cx, |d| d.props.bitrate = kbps * 1000);
                }, cx));
            let limit_max = if channel.raw_type == 13 { 10_000 } else { 99 };
            let limit = props.user_limit.min(limit_max);
            let limit_row = ui::Item::setting("cs-limit", true, cx)
                .flex_col()
                .items_stretch()
                .gap_3()
                .child(ui::row().items_start().gap_4().child(ui::settings_text("User limit", Some("Members with Move members can still join"), cx)).child(value_text(if limit == 0 { "No limit".into() } else { limit.to_string() }, cx)))
                .child(self.range("cs-limit".into(), limit as f32 / limit_max as f32, crate::settings::Fill::Accent, move |this, f, cx| {
                    let n = (f.clamp(0., 1.) * limit_max as f32).round() as u32;
                    this.edit_draft(cx, |d| d.props.user_limit = n);
                }, cx));
            let quality = ui::Item::setting("cs-quality", true, cx)
                .child(ui::settings_text("Video quality", Some("720p sends full quality to everyone watching"), cx))
                .child(ui::Tabs::new("cs-quality-seg").labels(&["Auto", "720p"]).value(props.video_full as usize).on_value_change({
                    let this = cx.entity();
                    move |i, _, cx| this.update(cx, |this, cx| this.edit_draft(cx, |d| d.props.video_full = i == 1))
                }));
            let mut regions = vec![(String::new(), "Automatic".to_owned())];
            regions.extend(view.regions.iter().cloned());
            let chosen = props.rtc_region.clone().unwrap_or_default();
            let region_name = regions.iter().find(|(id, _)| *id == chosen).map_or(chosen.clone(), |(_, n)| n.clone());
            // Stages have no region override.
            let region = (channel.raw_type != 13).then(|| ui::Item::setting("cs-region", true, cx)
                .child(ui::settings_text("Region", Some("Where the voice server runs"), cx))
                .child(div().w(px(SELECT_WIDTH)).flex_none().child(self.cs_select(Select::Region, &regions, &chosen, region_name, cx))));
            out.push(ui::settings_group("Sound and video", cx).child(ui::Card::new(cx).child(bitrate_row).child(limit_row).child(quality).children(region)).into_any_element());
        }

        let slow_options: Vec<(String, String)> = SLOWMODE.iter().map(|(s, l)| (s.to_string(), (*l).to_owned())).collect();
        let slow_name = SLOWMODE.iter().find(|(s, _)| *s == props.slowmode).map_or(format!("{} seconds", props.slowmode), |(_, l)| (*l).to_owned());
        let slowmode = ui::Item::setting("cs-slowmode", false, cx)
            .child(ui::settings_text(if forum { "Post slowmode" } else { "Slowmode" }, Some(if forum { "Members will be restricted to creating one post per this interval, unless they have Bypass Slowmode." } else { "Each member sends one message and starts one thread per interval" }), cx))
            .child(div().w(px(SELECT_WIDTH)).flex_none().child(self.cs_select(Select::Slowmode, &slow_options, &props.slowmode.to_string(), slow_name, cx)));
        let archive = (!voice).then(|| {
            let options: Vec<(String, String)> = ARCHIVE.iter().map(|(m, l)| (m.to_string(), (*l).to_owned())).collect();
            let current = if props.archive_after == 0 { 4320 } else { props.archive_after };
            let label = ARCHIVE.iter().find(|(m, _)| *m == current).map_or("3 days", |(_, l)| l).to_owned();
            ui::Item::setting("cs-archive", true, cx)
                .child(ui::settings_text("Hide threads after", Some("New threads close after this long without activity"), cx))
                .child(div().w(px(SELECT_WIDTH)).flex_none().child(self.cs_select(Select::Archive, &options, &current.to_string(), label, cx)))
        });
        let announcement = self.announcement_toggle(channel, view.draft.announcement, window, cx);
        let post_slowmode = forum.then(|| self.post_slowmode_setting(&props, cx));
        let chat = ui::Card::new(cx).child(slowmode).children(post_slowmode).children(announcement.0).children(archive);
        out.push(ui::settings_group(if voice { "Text chat" } else { "Chat" }, cx).child(chat).child(ui::settings_caption("Members with Bypass slowmode aren't slowed down.", cx)).children(announcement.1).into_any_element());
        out.push(self.visibility_group(&props, cx));
        out
    }

    // Who is asked before the channel's content shows.
    fn visibility_group(&self, props: &ChannelProps, cx: &mut Context<Self>) -> AnyElement {
        let now = Visibility::of(props);
        let rows = [
            (Visibility::Default, "Default", "Channel content is always visible."),
            (Visibility::Spoiler, "Spoiler Channel", "Mark this channel as containing spoilers, so that plot twists, heavy topics, or other sensitive discussions are hidden until users choose to view."),
            (Visibility::AgeRestricted, "Age-Restricted Channel", "Users will need to confirm they are of over the legal age to view the content in this channel."),
        ]
        .into_iter()
        .filter(|(pick, ..)| *pick != Visibility::AgeRestricted || now == *pick || self.my_account.nsfw_allowed != Some(false))
        .enumerate()
        .map(|(i, (pick, title, detail))| {
            let id = if pick == Visibility::AgeRestricted { SharedString::from("cs-nsfw") } else { SharedString::from(format!("cs-visibility-{i}")) };
            let row = ui::Item::setting(id, i > 0, cx).child(ui::RadioGroupItem::mark(now == pick)).child(ui::settings_text(title, Some(detail), cx));
            ui::settings_choice(row, cx).on_click(cx.listener(move |this, _, _, cx| this.edit_draft(cx, |d| pick.set(&mut d.props)))).into_any_element()
        });
        ui::settings_group("Content Visibility", cx).child(ui::Card::new(cx).children(rows)).into_any_element()
    }

    // Discord's Announcement Channel switch and its profile notice.
    fn announcement_toggle(&self, channel: &Channel, on: bool, window: &mut Window, cx: &mut Context<Self>) -> (Option<AnyElement>, Option<AnyElement>) {
        let shown = self.guilds.iter().find(|g| g.channel(&channel.id).is_some()).is_some_and(|g| crate::announcements::offers_announcement_switch(g, channel));
        if !shown {
            return (None, None);
        }
        let row = ui::settings_switch("cs-announcement", "Announcement Channel", "Users can Follow this channel in their own servers. Posts you \"Publish\" from this channel will appear in those servers.", on, true, window, cx)
            .on_click(cx.listener(|this, _, _, cx| this.edit_draft(cx, |d| d.announcement = !d.announcement)));
        let notice = ui::Alert::new(
            Notice::Info,
            Glyph::Info,
            "By creating an announcement channel, your server profile will be visible to others outside your server members.",
            "You can control Profile privacy in Server Settings > Profile.",
            cx,
        );
        (Some(row.into_any_element()), Some(div().pt_2().child(notice).into_any_element()))
    }
}
