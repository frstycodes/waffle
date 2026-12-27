// Discord's multiple accounts: up to five signed-in accounts, one connected at a time. The list (ids,
// names, avatars, last status) lives in settings.json; each token sits in the keyring under its id.
use gpui_kit::{Context, Window};
use serde::{Deserialize, Serialize};

use crate::{
    Waffle, auth,
    discord::{Status, User},
    settings::Prefs,
};

// Discord's own limit.
pub const MAX: usize = 5;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Account {
    pub id: String,
    pub name: String,
    pub avatar: String,
    // What it was set to when last connected; only the connected account's status is live.
    #[serde(default)]
    pub status: Status,
    // Discord refused its token (signed out from elsewhere, a new password): it keeps its place in the list and
    // takes a sign-in to come back.
    #[serde(default)]
    pub signed_out: bool,
}

// The token to start with: DISCORD_TOKEN, else the last-used account's.
pub fn startup_token(prefs: &Prefs) -> Option<String> {
    std::env::var("DISCORD_TOKEN").ok().filter(|t| !t.trim().is_empty()).or_else(|| prefs.account.as_deref().and_then(|id| auth::stored_token(id).ok().flatten()))
}

fn from_env(token: &str) -> bool {
    std::env::var("DISCORD_TOKEN").is_ok_and(|t| t.trim() == token)
}

// Whether what's stored is exactly `token`; a store that didn't answer isn't.
fn holds(stored: Result<Option<String>, String>, token: &str) -> bool {
    matches!(stored, Ok(Some(stored)) if stored == token)
}

// Logging out: the account's snapshot, caches and last place go with its token.
fn forget_caches(id: &str) {
    crate::store::forget_account(id);
    crate::home::forget_last_channel(id);
}

// Adds or refreshes `account`, keeping its place in the list.
pub fn upsert(accounts: &mut Vec<Account>, account: Account) {
    match accounts.iter_mut().find(|a| a.id == account.id) {
        Some(slot) => *slot = account,
        None => accounts.push(account),
    }
}

// Removes `id` and names the account to fall back to, if any is left.
pub fn remove(accounts: &mut Vec<Account>, id: &str) -> Option<String> {
    accounts.retain(|a| a.id != id);
    accounts.first().map(|a| a.id.clone())
}

// Keeps `id` in the list as needing a sign-in, and names the account to start with next, if one still can.
fn mark_signed_out(accounts: &mut [Account], id: &str) -> Option<String> {
    if let Some(account) = accounts.iter_mut().find(|a| a.id == id) {
        account.signed_out = true;
    }
    accounts.iter().find(|a| !a.signed_out).map(|a| a.id.clone())
}

impl Waffle {
    // On READY: files the token under this user and makes them the account to restart into.
    pub(crate) fn remember_account(&mut self, me: &User) {
        let Some(token) = self.token.as_deref().filter(|t| !from_env(t)) else { return };
        auth::store_token(&me.id, token);
        let account = Account { id: me.id.clone(), name: me.name.clone(), avatar: me.avatar.clone(), status: self.my_status, signed_out: false };
        upsert(&mut self.prefs.accounts, account);
        self.prefs.account = Some(me.id.clone());
        self.prefs.save();
    }

    // Discord refused `token`: forget it so the next start doesn't try it again. Only the account that token is
    // filed under; a store that can't be read, or holds another token, keeps what it has. The account stays in the
    // list, needing a sign-in; its name comes back for the sign-in window to say.
    pub(crate) fn forget_rejected_account(&mut self, token: &str) -> Option<String> {
        if from_env(token) {
            return None;
        }
        let id = self.prefs.account.clone().filter(|id| holds(auth::stored_token(id), token))?;
        auth::forget_token(&id);
        let name = self.prefs.accounts.iter().find(|a| a.id == id).map(|a| a.name.clone());
        self.prefs.account = mark_signed_out(&mut self.prefs.accounts, &id);
        self.prefs.save();
        name
    }

    pub(crate) fn can_add_account(&self) -> bool {
        self.prefs.accounts.len() < MAX
    }

    pub(crate) fn switch_account(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.demo_guard(cx) {
            return;
        }
        if self.prefs.account.as_deref() == Some(id.as_str()) && self.me.is_some() {
            self.status_menu = false;
            return cx.notify(); // lint-allow(global-notify): the status menu closing is an overlay, which only follows the app
        }
        let token = match auth::stored_token(&id) {
            Ok(Some(token)) => token,
            // Its place is kept: signing in as it fills the row back in.
            Ok(None) => return self.restart(None, window, cx),
            Err(_) => {
                self.status_menu = false;
                self.show_failure("Couldn't read that account's sign-in from this computer. Unlock your keychain and try again.", cx);
                return cx.notify(); // lint-allow(global-notify): the status menu closing is an overlay, which only follows the app
            }
        };
        self.prefs.account = Some(id);
        self.restart(Some(token), window, cx);
    }

    // Signs in another account; the connected one keeps its token and stays in the list.
    pub(crate) fn add_account(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.demo_guard(cx) {
            return;
        }
        self.restart(None, window, cx);
    }

    // Logs one account out. Logging out the connected one moves to the next account, or to sign-in.
    pub(crate) fn remove_account(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.demo_guard(cx) {
            return;
        }
        if !self.log_out_of(&id) {
            return cx.notify(); // lint-allow(global-notify): the account list in the status menu (an overlay, which only follows the app) lost a row
        }
        let token = self.prefs.account.as_deref().and_then(|id| auth::stored_token(id).ok().flatten());
        self.restart(token, window, cx);
    }

    // Ends an account's session at Discord and forgets it here. Whether it was the one to start as; the first left is now.
    pub(crate) fn log_out_of(&mut self, id: &str) -> bool {
        if let Ok(Some(token)) = auth::stored_token(id) {
            crate::discord::log_out(&token);
        }
        auth::forget_token(id);
        for kept in self.prefs.cloud.remove(id).into_iter().flat_map(|cloud| cloud.storages) {
            crate::cloud::storage::forget(id, &kept.id, &kept.linked);
        }
        forget_caches(id);
        let next = remove(&mut self.prefs.accounts, id);
        let current = self.prefs.account.as_deref() == Some(id);
        if current {
            self.prefs.account = next;
        }
        self.prefs.save();
        current
    }

    pub(crate) fn sign_out(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.me.as_ref().map(|me| me.id.clone()).or_else(|| self.prefs.account.clone()) {
            Some(id) => self.remove_account(id, window, cx),
            None => self.sign_in(cx),
        }
    }

    // Tears the whole session down (gateway, voice, every cache of the old account) by rebuilding the
    // view's state, then connects with `token` or shows sign-in.
    // GAP: requests already in flight for the old account still land on the new state when they finish.
    fn restart(&mut self, token: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.remember_status();
        self.prefs.save();
        let (hotkeys, updates) = (self.hotkeys.take(), std::mem::take(&mut self.updates));
        self.stop_ringing_in();
        self.end_call(cx);
        self.end_activities(cx);
        #[cfg(feature = "p2p")]
        crate::p2p::transfer::reset(cx);
        *self = Self::build(window, None, cx);
        self.hotkeys = hotkeys;
        self.updates = updates;
        self.apply_prefs();
        match token {
            Some(token) => {
                self.launch_from_snapshot(window, cx);
                self.connect(token, cx);
            }
            None => {
                crate::store::set_account(None);
                self.sign_in(cx);
            }
        }
    }

    // The demo's accounts are fixtures: acting on them would write them into the real settings and keyring.
    pub(crate) fn demo_guard(&mut self, cx: &mut Context<Self>) -> bool {
        if !(cfg!(debug_assertions) && std::env::var_os("WAFFLE_DEMO").is_some()) {
            return false;
        }
        self.status_menu = false;
        self.toast = Some(crate::toast::Toast::plain("Demo accounts can't be switched."));
        cx.notify(); // lint-allow(global-notify): the status menu and the toast are overlays, which only follow the app
        true
    }

    fn remember_status(&mut self) {
        let Some(me) = &self.me else { return };
        if let Some(account) = self.prefs.accounts.iter_mut().find(|a| a.id == me.id) {
            account.status = self.my_status;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(id: &str, name: &str) -> Account {
        Account { id: id.into(), name: name.into(), avatar: String::new(), status: Status::Online, signed_out: false }
    }

    #[test]
    fn a_refused_account_keeps_its_place_and_another_takes_over() {
        let mut list = vec![account("1", "a"), account("2", "b")];
        assert_eq!(mark_signed_out(&mut list, "1").as_deref(), Some("2"));
        assert_eq!(list.len(), 2);
        assert!(list[0].signed_out && !list[1].signed_out);
        assert_eq!(mark_signed_out(&mut list, "2"), None, "nobody left to start with");
        upsert(&mut list, account("1", "a"));
        assert!(!list[0].signed_out, "signing in again clears it");
    }

    #[test]
    fn an_account_saved_before_the_flag_reads_as_signed_in() {
        let saved: Account = serde_json::from_str(r#"{"id":"1","name":"a","avatar":""}"#).unwrap();
        assert!(!saved.signed_out);
    }

    #[test]
    fn only_a_read_that_finds_the_token_holds_it() {
        assert!(holds(Ok(Some("t".into())), "t"));
        assert!(!holds(Ok(Some("newer".into())), "t"));
        assert!(!holds(Ok(None), "t"));
        assert!(!holds(Err("keychain is locked".into()), "t"), "a store that didn't answer says nothing");
    }

    #[test]
    fn upsert_refreshes_in_place() {
        let mut list = vec![account("1", "a"), account("2", "b")];
        upsert(&mut list, account("1", "renamed"));
        upsert(&mut list, account("3", "c"));
        let names: Vec<_> = list.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["renamed", "b", "c"]);
    }

    #[test]
    fn remove_falls_back_to_first_left() {
        let mut list = vec![account("1", "a"), account("2", "b")];
        assert_eq!(remove(&mut list, "1").as_deref(), Some("2"));
        assert_eq!(remove(&mut list, "2"), None);
        assert!(list.is_empty());
    }
}
