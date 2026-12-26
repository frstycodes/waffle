// What keeps an open settings window honest: its own identity, so an answer that lands after it closed or
// moved to another server is dropped, and rebasing, so an edit made while a save or someone else's change
// was in flight survives the answer.
use std::sync::atomic::{AtomicU64, Ordering};

use gpui_kit::{AnyElement, Context, IntoElement, ParentElement, StatefulInteractiveElement as _, Styled, Window};
use serde_json::Value;

use super::{
    access::Page,
    api::{Call, Overview, RoleDraft},
    view::Info,
};
use crate::{
    Waffle,
    channel_settings::Load,
    discord::Method,
    icons::Glyph,
    ui::{self, Notice},
};

static NEXT: AtomicU64 = AtomicU64::new(1);

// A number no other window or dialog has had, for telling a late answer's owner from what is open now.
pub(crate) fn next_id() -> u64 {
    NEXT.fetch_add(1, Ordering::Relaxed)
}

// Takes `fresh` for every field the member hasn't changed since `base`.
macro_rules! rebase {
    ($draft:expr, $base:expr, $fresh:expr; $($field:ident),+ $(,)?) => {
        $(if $draft.$field == $base.$field {
            $draft.$field = $fresh.$field.clone();
        })+
    };
}
pub(crate) use rebase;

impl Overview {
    pub fn rebase(&mut self, base: &Overview, fresh: &Overview) {
        rebase!(
            self, base, fresh;
            name, description, icon, banner, splash, system_channel_id, system_channel_flags, afk_channel_id, safety_alerts_channel_id, afk_timeout,
            default_message_notifications, verification_level, explicit_content_filter, premium_progress_bar_enabled,
            rules_channel_id, updates_channel_id, preferred_locale,
        );
    }
}

impl RoleDraft {
    pub fn rebase(&mut self, base: &RoleDraft, fresh: &RoleDraft) {
        rebase!(self, base, fresh; name, permissions, color, secondary_color, tertiary_color, hoist, mentionable, icon, unicode_emoji);
    }
}

// Whether a refusal still has to be told once its window is gone: only for something the member did.
fn tell_after_close(method: &Method, failed: bool) -> bool {
    failed && *method != Method::GET
}

impl Waffle {
    pub(crate) fn settings_session(&self) -> Option<u64> {
        self.server_settings.as_ref().map(|v| v.session)
    }

    // `server_call` for the open settings window: its answer is dropped when that window has closed or another
    // server's has opened since. A refused change is still said in a toast.
    pub(crate) fn settings_call(&mut self, call: Call, then: impl FnOnce(&mut Waffle, Result<Value, String>, &mut Context<Waffle>) + 'static, cx: &mut Context<Self>) {
        let Some(session) = self.settings_session() else { return };
        let method = call.method.clone();
        self.server_call(call, move |this, result, cx| {
            if this.settings_session() == Some(session) {
                return then(this, result, cx);
            }
            if let Err(error) = result && tell_after_close(&method, true) {
                this.show_toast(error, cx);
            }
        }, cx);
    }

    // The server as Discord now has it: fields being edited keep the edit, the rest follow.
    pub(crate) fn server_info_arrived(&mut self, fresh: Info) {
        let Some(view) = &mut self.server_settings else { return };
        match &view.info {
            Load::Ready(old) => view.draft.rebase(&old.saved, &fresh.saved),
            _ => view.draft = fresh.saved.clone(),
        }
        view.info = Load::Ready(fresh);
    }

    // Discord's own answer about the server: the model every column reads takes it, and so does its open settings.
    pub(crate) fn guild_answered(&mut self, guild_id: &str, body: &Value, cx: &mut Context<Self>) {
        if let Some(guild) = self.guilds.iter_mut().find(|g| g.id == guild_id) {
            guild.apply_settings(body);
        }
        if self.server_settings.as_ref().is_some_and(|v| v.guild_id == guild_id) {
            self.server_info_arrived(Info::parse(body));
        }
        cx.notify(); // lint-allow(global-notify): the server's name, icon and features show in every column
    }

    // The name and description boxes follow the server wherever they still hold what they were filled with.
    pub(super) fn follow_server_texts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = &mut self.server_settings else { return };
        let Load::Ready(info) = &view.info else { return };
        let now = (info.saved.name.clone(), info.saved.description.clone().unwrap_or_default());
        if view.texts == now {
            return;
        }
        let was = std::mem::replace(&mut view.texts, now.clone());
        let (name, description) = (view.name.clone(), view.description.clone());
        if name.read(cx).value() == was.0.as_str() {
            name.update(cx, |s, cx| s.set_value(now.0, window, cx));
        }
        if description.read(cx).value() == was.1.as_str() {
            description.update(cx, |s, cx| s.set_value(now.1, window, cx));
        }
    }

    // Loads the open page's lists again, from its Try again.
    pub(super) fn retry_server_page(&mut self, cx: &mut Context<Self>) {
        let Some(view) = &mut self.server_settings else { return };
        let page = view.page;
        view.lists.reset(page);
        match page {
            Page::Roles if view.roles.open.is_none() => view.roles.list = Load::Loading,
            Page::Engagement => view.widget = Load::Loading,
            _ => {}
        }
        self.reload_server_page(page, cx);
    }
}

// A settings list that failed to load, with Discord's reason and a way to ask again.
pub fn failed(title: &'static str, error: &str, cx: &mut Context<Waffle>) -> AnyElement {
    let retry = ui::Button::retry("ss-try-again").on_click(cx.listener(|this, _, _, cx| this.retry_server_page(cx)));
    ui::Alert::with_actions(Notice::Danger, Glyph::WarningCircle, title, error.to_owned(), ui::row().justify_end().child(retry), cx).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server_settings::api::overview_patch;

    #[test]
    fn an_edit_outlives_the_answer_to_an_earlier_save() {
        let sent = Overview { name: "Café".into(), verification_level: 1, ..Default::default() };
        let mut draft = Overview { verification_level: 3, ..sent.clone() };
        let fresh = Overview { name: "Cafe".into(), afk_timeout: 60, ..sent.clone() };
        draft.rebase(&sent, &fresh);
        assert_eq!((draft.name.as_str(), draft.verification_level, draft.afk_timeout), ("Cafe", 3, 60));
        assert_eq!(overview_patch(&fresh, &draft).keys().collect::<Vec<_>>(), ["verification_level"]);
    }

    #[test]
    fn an_untouched_draft_follows_the_server_and_stays_clean() {
        let base = Overview { rules_channel_id: Some("1".into()), ..Default::default() };
        let mut draft = base.clone();
        let fresh = Overview { rules_channel_id: Some("2".into()), explicit_content_filter: 2, ..Default::default() };
        draft.rebase(&base, &fresh);
        assert!(overview_patch(&fresh, &draft).is_empty());
    }

    #[test]
    fn a_role_edit_survives_the_reply() {
        let sent = RoleDraft { name: "Mods".into(), color: 1, ..Default::default() };
        let mut draft = RoleDraft { hoist: true, ..sent.clone() };
        draft.rebase(&sent, &RoleDraft { color: 2, ..sent.clone() });
        assert_eq!((draft.color, draft.hoist), (2, true));
    }

    #[test]
    fn ids_never_repeat_and_only_refused_changes_outlive_the_window() {
        assert_ne!(next_id(), next_id());
        assert!(tell_after_close(&Method::PATCH, true));
        assert!(!tell_after_close(&Method::GET, true));
        assert!(!tell_after_close(&Method::PATCH, false));
    }
}
