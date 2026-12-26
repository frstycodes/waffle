// Enable Community, a step at a time as Discord asks it: the safety settings it needs, the rules and updates
// channels, the defaults it suggests, then the guidelines. A step whose settings already hold is left out.
use gpui_kit::{AppContext as _, AnyElement, Context, IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, WeakEntity, Window, div};

use super::{
    api::{self, Overview},
    perms,
    safety::RISKY,
};
use crate::{Waffle, admin_dialog, channel_settings::Load, discord::ChannelKind, icons::Glyph, palette, ui};

// What a picker's id means to Discord's PATCH: nothing, a new channel ("1"), or a channel's id.
const NONE: &str = "null";
const CREATE: &str = "1";
const GUIDELINES: &str = "https://support.discord.com/hc/en-us/search?query=community+server+guidelines";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Safety,
    Basics,
    Defaults,
    Agree,
}

fn unsafe_settings(saved: &Overview) -> bool {
    saved.verification_level < 1 || saved.explicit_content_filter < 2
}

// `everyone` is what the @everyone role holds.
fn steps(saved: &Overview, everyone: u64) -> Vec<Step> {
    let defaults = saved.default_message_notifications == 0 || everyone & RISKY != 0;
    [(unsafe_settings(saved), Step::Safety), (true, Step::Basics), (defaults, Step::Defaults), (true, Step::Agree)].into_iter().filter(|(shown, _)| *shown).map(|(_, step)| step).collect()
}

fn channel_value(choice: &str) -> Option<&str> {
    (choice != NONE).then_some(choice)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Picker {
    Rules,
    Updates,
}

struct Setup {
    waffle: WeakEntity<Waffle>,
    guild_id: String,
    saved: Overview,
    everyone: u64,
    channels: Vec<(String, String)>,
    steps: Vec<Step>,
    at: usize,
    rules: String,
    updates: String,
    choosing: Option<Picker>,
    mentions_only: bool,
    drop_risky: bool,
    agreed: bool,
    busy: bool,
    error: Option<SharedString>,
}

impl Setup {
    fn step(&self) -> Step {
        self.steps.get(self.at).copied().unwrap_or(Step::Agree)
    }

    fn go(&mut self, to: usize, cx: &mut Context<Self>) {
        (self.at, self.choosing, self.error) = (to, None, None);
        cx.notify();
    }

    // The risky permissions go first, as Discord does it, so a server is never open to everyone with them on.
    fn finish(&mut self, cx: &mut Context<Self>) {
        (self.busy, self.error) = (true, None);
        cx.notify();
        let (view, guild_id) = (cx.weak_entity(), self.guild_id.clone());
        let (saved, mentions) = (self.saved.clone(), self.mentions_only);
        let (rules, updates) = (self.rules.clone(), self.updates.clone());
        let keep = (self.drop_risky && self.everyone & RISKY != 0).then_some(self.everyone & !RISKY);
        self.waffle
            .update(cx, |this, cx| {
                let done = view.clone();
                let gid = guild_id.clone();
                let enable = move |this: &mut Waffle, cx: &mut Context<Waffle>| {
                    let Some(features) = this.guilds.iter().find(|g| g.id == gid).map(|g| g.features.clone()) else { return };
                    let call = api::enable_community(&gid, &features, &saved, mentions, channel_value(&rules), channel_value(&updates));
                    this.server_call(call, move |this, result, cx| match result {
                        Ok(body) => {
                            this.guild_answered(&gid, &body, cx);
                            if done.upgrade().is_some() {
                                this.close_admin_dialog(cx);
                            }
                            this.show_toast("Your server is now a Community Server", cx);
                        }
                        Err(error) => refuse(&done, error, this, cx),
                    }, cx);
                };
                let Some(keep) = keep else { return enable(this, cx) };
                this.server_call(api::set_role_permissions(&guild_id, &guild_id, keep), move |this, result, cx| match result {
                    Ok(_) => enable(this, cx),
                    Err(error) => refuse(&view, error, this, cx),
                }, cx);
            })
            .ok();
    }

    fn channel_field(&self, which: Picker, cx: &mut Context<Self>) -> AnyElement {
        let (id, title, detail, chosen) = match which {
            Picker::Rules => ("community-setup-rules", "Rules or Guidelines Channel", "Optionally select a channel for your server rules or guidelines, or choose None.", &self.rules),
            Picker::Updates => ("community-setup-updates", "Community Updates Channel", "This is the channel where Discord will send relevant updates for Community admins and moderators. As some info might be sensitive, we recommend selecting a role-restricted channel.", &self.updates),
        };
        let mut options = vec![(NONE.to_owned(), "None".to_owned()), (CREATE.to_owned(), "Create one for me".to_owned())];
        options.extend(self.channels.iter().cloned());
        let toggle = move |v: &mut Self, open: bool| v.choosing = open.then_some(which);
        let pick = move |v: &mut Self, id: String, _: &mut Context<Self>| match which {
            Picker::Rules => v.rules = id,
            Picker::Updates => v.updates = id,
        };
        let select = admin_dialog::select(id, &options, chosen, "None", self.choosing == Some(which), toggle, pick, cx);
        ui::Field::new(title, cx).child(select).child(ui::FieldDescription::new(detail, None, cx)).into_any_element()
    }

    fn body(&self, step: Step, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let met = |title: &'static str, on: bool, cx: &Context<Self>| {
            let ink = if on { palette::success() } else { palette::faint(cx) };
            ui::row().gap_3().child(ui::Icon::new(Glyph::CheckCircle).size(ui::ICON_LG).text_color(ink)).child(div().flex_1().min_w_0().text_color(palette::text(cx)).child(title)).into_any_element()
        };
        match step {
            Step::Safety => vec![
                met("Verified email required", self.saved.verification_level > 0, cx),
                met("Explicit Media Content Filter", self.saved.explicit_content_filter > 1, cx),
            ],
            Step::Basics => vec![self.channel_field(Picker::Rules, cx), self.channel_field(Picker::Updates, cx)],
            Step::Defaults => {
                let mentions = (self.saved.default_message_notifications == 0).then(|| {
                    let detail = "Because Community Servers tend to have a lot of people talking at once, defaulting Server Notifications for members to Mentions Only can help reduce members leaving. Members can always override this option.";
                    admin_dialog::switch_row("community-setup-mentions", "Set default settings to Mentions Only", detail, self.mentions_only, None, |v: &mut Self| v.mentions_only = !v.mentions_only, cx)
                });
                let risky = self.everyone & RISKY;
                let powers = (risky != 0).then(|| {
                    let row = admin_dialog::switch_row("community-setup-risky", "Disable risky permissions for @everyone", "This will remove the following permissions from the @everyone role:", self.drop_risky, None, |v: &mut Self| v.drop_risky = !v.drop_risky, cx);
                    ui::col().gap_1().child(row).child(ui::settings_caption(format!("{}.", perms::names(risky).join(", ")), cx)).into_any_element()
                });
                mentions.into_iter().chain(powers).collect()
            }
            Step::Agree => {
                let mark = ui::Checkbox::mark(if self.agreed { ui::Check::On } else { ui::Check::Off });
                let agree = ui::pick_row("community-setup-agree", mark, "I agree and understand", None, cx).on_click(cx.listener(|v, _, _, cx| {
                    v.agreed = !v.agreed;
                    cx.notify();
                }));
                let more = ui::Button::new("community-setup-guidelines").variant(ui::ButtonVariant::Link).child("Community Server Guidelines").on_click(|_, _, cx| crate::link_preview::open_web(GUIDELINES, cx));
                vec![agree.into_any_element(), ui::row().child(more).into_any_element()]
            }
        }
    }
}

fn refuse(view: &WeakEntity<Setup>, error: String, this: &mut Waffle, cx: &mut Context<Waffle>) {
    admin_dialog::refused(view, error, |form, error| (form.busy, form.error) = (false, Some(error)), this, cx);
}

impl Render for Setup {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("CommunitySetup");
        let (step, at, last) = (self.step(), self.at, self.at + 1 >= self.steps.len());
        let (title, about, action) = match step {
            Step::Safety => ("Keep your community safe", "To ensure user safety, Community Servers must have the following moderation settings enabled.", "Enable"),
            Step::Basics => ("Set up the basics", "Tell us which channel has your server rules and which channel we should send announcements to!", "Next"),
            Step::Defaults => ("Update default settings", "", "Next"),
            Step::Agree => ("Follow the rules", "By setting your server as a Community Server, you agree that your server complies with our Community Server Guidelines.", "Finish Setup"),
        };
        let ready = step != Step::Agree || self.agreed;
        let run = move |v: &mut Self, _: &mut Window, cx: &mut Context<Self>| if last { v.finish(cx) } else { v.go(at + 1, cx) };
        let back = (at > 0 && !self.busy).then(|| ui::Button::new("community-setup-back").variant(ui::ButtonVariant::Ghost).child("Back").on_click(cx.listener(move |v, _, _, cx| v.go(at - 1, cx))));
        let actions = admin_dialog::actions(&self.waffle, action, ui::ButtonVariant::Default, ready, self.busy.then_some("Setting up"), run, cx);
        let body = self.body(step, cx);
        ui::col()
            .gap_4()
            .child(ui::col().gap_1().child(div().text_size(ui::TEXT_XS).text_color(palette::faint(cx)).child(format!("Step {} of {}", at + 1, self.steps.len()))).child(admin_dialog::head(title, about, cx)))
            .children(body)
            .children(self.error.clone().map(|e| ui::FieldError::new(e, cx)))
            .child(ui::row().gap_2().children(back).child(div().flex_1().min_w_0().child(actions)))
    }
}

impl Waffle {
    pub(super) fn ss_enable_community(&self, guild_id: &str, cx: &mut Context<Self>) -> AnyElement {
        let guild_id = guild_id.to_owned();
        ui::row().child(ui::Button::new("ss-community-enable").child("Get Started").on_click(cx.listener(move |this, _, _, cx| this.open_community_setup(&guild_id, cx)))).into_any_element()
    }

    pub(super) fn open_community_setup(&mut self, guild_id: &str, cx: &mut Context<Self>) {
        let Some(Load::Ready(info)) = self.server_settings.as_ref().map(|v| &v.info) else { return };
        let saved = info.saved.clone();
        let everyone = self.guilds.iter().find(|g| g.id == guild_id).and_then(|g| g.roles.iter().find(|r| r.id == g.id)).map_or(0, |r| r.permissions);
        let steps = steps(&saved, everyone);
        let updates = saved.updates_channel_id.clone().unwrap_or_else(|| NONE.to_owned());
        let rules = saved.rules_channel_id.clone().unwrap_or_else(|| CREATE.to_owned());
        let (waffle, channels) = (cx.weak_entity(), self.text_channels(guild_id, ChannelKind::Text));
        let guild_id = guild_id.to_owned();
        let view = cx.new(|_| Setup { waffle, guild_id, saved, everyone, channels, steps, at: 0, rules, updates, choosing: None, mentions_only: true, drop_risky: true, agreed: false, busy: false, error: None });
        self.open_admin_dialog(view, ui::DIALOG_MD, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_that_already_meets_a_step_skips_it() {
        let open = Overview::default();
        assert_eq!(steps(&open, RISKY), [Step::Safety, Step::Basics, Step::Defaults, Step::Agree]);
        let strict = Overview { verification_level: 2, explicit_content_filter: 2, default_message_notifications: 1, ..Default::default() };
        assert_eq!(steps(&strict, 0), [Step::Basics, Step::Agree]);
        assert_eq!(steps(&strict, RISKY), [Step::Basics, Step::Defaults, Step::Agree]);
    }

    #[test]
    fn none_means_no_channel() {
        assert_eq!((channel_value(NONE), channel_value(CREATE), channel_value("42")), (None, Some("1"), Some("42")));
    }
}
