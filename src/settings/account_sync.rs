// Saving settings that live on the Discord account: shown at once, sent after, and put back if Discord refuses,
// touching only what that change set. Settings-proto writes go one at a time, each built on the one before.
use gpui_kit::{AsyncApp, Context, WeakEntity};
use serde_json::{Value, json};

use super::proto::{
    Edit,
    picks::{self, Pick},
};
use crate::{
    Waffle,
    discord::{AccountSettings, Client, Method},
};

static TURN: std::sync::LazyLock<futures::lock::Mutex<()>> = std::sync::LazyLock::new(Default::default);

const FAILED: &str = "Couldn't save that setting";
const PROTO: u8 = 1;

impl Waffle {
    // `before` is the settings ahead of the change, which `account_settings` already holds.
    pub(crate) fn save_account_settings(&mut self, before: AccountSettings, patch: Value, cx: &mut Context<Self>) {
        // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
        cx.notify();
        let Some(client) = self.client.clone() else { return };
        let after = self.account_settings.clone();
        cx.spawn(async move |this, cx| {
            if let Err(e) = client.set_account_settings(patch).await {
                eprintln!("[settings] saving to the account: {e}");
                this.update(cx, |this, cx| this.take_back(&before, &after, cx)).ok();
            }
        })
        // lint-allow(detached-task): a one-shot task that ends when its request answers, and it updates through a WeakEntity so a closed view drops the result
        .detach();
    }

    // The same for a setting that lives only in the settings proto.
    pub(crate) fn save_settings_proto(&mut self, before: AccountSettings, edit: Edit, cx: &mut Context<Self>) {
        // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
        cx.notify();
        let Some(client) = self.client.clone() else { return };
        let after = self.account_settings.clone();
        cx.spawn(async move |this, cx| {
            if let Err(e) = write_proto(&this, &client, edit, cx).await {
                eprintln!("[settings] saving to the account: {e}");
                this.update(cx, |this, cx| this.take_back(&before, &after, cx)).ok();
            }
        })
        // lint-allow(detached-task): a one-shot task that ends when its request answers, and it updates through a WeakEntity so a closed view drops the result
        .detach();
    }

    pub(crate) fn save_pick(&mut self, pick: Pick, value: u32, cx: &mut Context<Self>) {
        let before = self.account_settings.clone();
        self.account_settings.picks.insert(pick, value);
        self.sync_clips();
        self.refresh_live_preview(cx);
        self.save_settings_proto(before, picks::pick(pick, value), cx);
    }

    fn take_back(&mut self, before: &AccountSettings, after: &AccountSettings, cx: &mut Context<Self>) {
        self.account_settings.undo(before, after);
        self.sync_clips();
        self.refresh_live_preview(cx);
        self.take_back_synced_prefs(cx);
        self.set_developer_mode(self.account_settings.developer_mode);
        self.sync_clock();
        self.publish_presence();
        self.show_failure(FAILED, cx);
        // lint-allow(global-notify): account settings change menus, rows and the settings window in every column
        cx.notify();
    }

    // The settings proto arrived: from the first fetch, or because this or another client changed it.
    pub(crate) fn account_settings_synced(&mut self, proto: &str, partial: bool, cx: &mut Context<Self>) {
        let before = self.account_settings.clone();
        self.account_settings.apply_proto(proto, partial);
        self.sync_clips();
        self.refresh_live_preview(cx);
        self.sync_clock();
        if let Ok(settings) = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, proto) {
            self.status_synced(&settings, partial, cx);
            self.take_synced_prefs(cx);
        }
        if !self.account_settings.shows_as(&before) {
            // lint-allow(global-notify): account settings change menus, rows and the settings window in every column
            cx.notify();
        }
    }
}

// Sends `edit` as the whole section it belongs to, built on the settings as they stand (fetched first when they
// never arrived).
pub(super) async fn write_proto(this: &WeakEntity<Waffle>, client: &Client, edit: Edit, cx: &mut AsyncApp) -> Result<(), String> {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    let gone = |_| "Waffle is closing".to_owned();
    let who = this.update(cx, |this, _| this.my_id().to_owned()).map_err(gone)?;
    let _turn = TURN.lock().await;
    let known = this.update(cx, |this, _| (this.my_id() == who).then(|| this.account_settings.proto.clone())).map_err(gone)?.ok_or("another account is open now")?;
    let settings = match known {
        Some(settings) => settings,
        None => STANDARD.decode(client.settings_proto(PROTO).await?).map_err(|e| e.to_string())?,
    };
    let section = edit.on(&settings).ok_or("the settings on the account can't be read")?;
    client.call(Method::PATCH, format!("/users/@me/settings-proto/{PROTO}"), Some(json!({ "settings": STANDARD.encode(&section) }))).await?;
    this.update(cx, |this, _| {
        if this.my_id() != who {
            return;
        }
        if this.account_settings.proto.is_none() {
            this.account_settings.remember_proto(&settings, false);
        }
        this.account_settings.remember_proto(&section, true);
    })
    .map_err(gone)
}

impl AccountSettings {
    // Puts back what one change (`before` to `after`) set, unless something newer has set it since.
    fn undo(&mut self, before: &Self, after: &Self) {
        let as_value = |settings: &Self| serde_json::to_value(settings).unwrap_or_default();
        let (mut now, was, set) = (as_value(self), as_value(before), as_value(after));
        let Some(fields) = now.as_object_mut() else { return };
        for (key, value) in fields {
            if was[key] != set[key] && *value == set[key] {
                *value = was[key].clone();
            }
        }
        if let Ok(undone) = serde_json::from_value::<Self>(now) {
            *self = Self { proto: self.proto.take(), picks: std::mem::take(&mut self.picks), ..undone };
        }
        for (pick, set) in &after.picks {
            let was = before.picks.get(pick);
            if was != Some(set) && self.picks.get(pick) == Some(set) {
                match was {
                    Some(was) => _ = self.picks.insert(*pick, *was),
                    None => _ = self.picks.remove(pick),
                }
            }
        }
    }

    // Equal in everything but the raw copy, which nothing draws.
    fn shows_as(&self, other: &Self) -> bool {
        self.picks == other.picks && serde_json::to_value(self).ok() == serde_json::to_value(other).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refused_change_takes_back_only_itself() {
        let before = AccountSettings::default();
        let first = AccountSettings { render_embeds: false, ..before.clone() };
        let mut now = AccountSettings { gif_auto_play: false, proto: Some(vec![1]), ..first.clone() };
        now.undo(&before, &first);
        assert_eq!(now, AccountSettings { gif_auto_play: false, proto: Some(vec![1]), ..before.clone() });

        let mut changed_again = AccountSettings { reaction_notifications: 2, ..before.clone() };
        changed_again.undo(&before, &AccountSettings { reaction_notifications: 1, ..before.clone() });
        assert_eq!(changed_again.reaction_notifications, 2, "a newer choice stays");
    }
}
