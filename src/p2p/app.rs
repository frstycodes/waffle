// Waffle P2P's place in the app: what it remembers, the consent before anything joins a swarm, and what the
// composer, the card and the chat call.
use gpui_kit::{AnyElement, App, Context, Entity, WeakEntity, Window};
use serde::{Deserialize, Serialize};

use super::{
    auto::AutoDownload,
    card,
    manifest::{self, Manifest},
    transfer::{self, Phase, Transfer},
};
use crate::{
    Waffle,
    attachments::PendingFile,
    chat::format_size,
    discord::Message,
    icons::Glyph,
    menu::{Entry, item, label},
};

pub const CACHE_SIZES_GB: [u64; 5] = [5, 10, 20, 50, 100];
const SHARED_WITH: &str = "shared with Waffle P2P";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct P2pPrefs {
    // Seen and accepted the explainer: nothing joins a swarm before.
    pub consented: bool,
    pub auto: AutoDownload,
    pub cache_gb: u64,
}

impl Default for P2pPrefs {
    fn default() -> Self {
        Self { consented: false, auto: AutoDownload::default(), cache_gb: 20 }
    }
}

impl P2pPrefs {
    pub fn cache_limit(&self) -> u64 {
        self.cache_gb << 30
    }
}

/// The message text: readable on its own in Discord's own app, where the card doesn't exist.
pub fn share_text(manifest: &Manifest) -> String {
    format!("**{}** ({}), {SHARED_WITH}: {}", manifest.name.replace('*', "\\*"), format_size(manifest.size), manifest.link())
}

/// A message Waffle posted for a share: its card replaces the text.
pub fn is_share_text(content: &str) -> bool {
    manifest::has_link(content) && content.contains(SHARED_WITH)
}

/// A share message whose card replaces its text: one its own sender posted. A link naming someone else as the
/// sender keeps its text and gets no card.
pub fn is_share_message(message: &Message) -> bool {
    is_share_text(&message.content) && !posted_links(message).is_empty()
}

// The links in `message` that its author posted as their own. Discord vouches for the author; the link's
// `sender_id` is whatever the poster wrote, so one that doesn't match is someone passing off a file as another's.
fn posted_links(message: &Message) -> Vec<Manifest> {
    if !manifest::has_link(&message.content) {
        return Vec::new();
    }
    Manifest::find_all(&message.content).into_iter().filter(|m| m.sender_id == message.author.id).collect()
}

/// A share message as the rest of the app shows it (reply previews, notifications, search): its files' names and
/// sizes, never the link. None for any other message.
pub fn summary(message: &Message) -> Option<String> {
    if !is_share_message(message) {
        return None;
    }
    let files: Vec<String> = posted_links(message).iter().map(|m| format!("{} ({})", m.name, format_size(m.size))).collect();
    Some(files.join(", "))
}

/// The Waffle P2P link a share message carries, for Copy Waffle P2P Link.
pub fn share_link(message: &Message) -> Option<String> {
    posted_links(message).first().map(Manifest::link)
}

pub fn is_share_url(url: &str) -> bool {
    manifest::is_link_page(url)
}

/// A card for every Waffle P2P link in `message`. A link first drawn here may start downloading on its own,
/// per the auto-download settings.
pub fn cards(message: &Message, waffle: WeakEntity<Waffle>, cx: &mut App) -> Vec<AnyElement> {
    // lint-allow(render-work): a few hundred bytes of base64 per link, only in messages that carry one
    posted_links(message)
        .into_iter()
        .map(|manifest| {
            let transfer = transfer::transfer_for(&manifest, &message.channel_id, waffle.clone(), cx);
            if transfer.read(cx).phase == Phase::Offered {
                let (waffle, transfer, channel) = (waffle.clone(), transfer.clone(), message.channel_id.clone());
                cx.defer(move |cx| {
                    waffle.update(cx, |this, cx| this.p2p_auto_download(transfer, &channel, cx)).ok();
                });
            }
            card::view(transfer)
        })
        .collect()
}

// Room for "Auto-download from" and a long display name.
const CARD_MENU_WIDTH: f32 = 320.;
const SEEDERS_BODY: &str = "Names come from each person's Waffle. Only the one who posted it is checked.";

// Adds `id` if it's missing, removes it if it's there.
fn toggle(set: &mut std::collections::BTreeSet<String>, id: &str) {
    if !set.remove(id) {
        set.insert(id.to_owned());
    }
}

const CONSENT_TITLE: &str = "Share with Waffle P2P?";
const CONSENT_BODY: &str = "Files too big to upload go straight from your computer to the people who download them, and back from theirs. Everyone in a transfer can see your IP address, the way you can see theirs. Files travel encrypted, and the message holds the key: anyone who gets the link can open them, so post it only where you'd post the file.";

impl Waffle {
    // Runs `then` once the user has accepted the explainer: at once if they already have.
    fn p2p_consent(&mut self, then: impl Fn(&mut Waffle, &mut Context<Waffle>) + 'static, cx: &mut Context<Self>) {
        match self.prefs.p2p.consented {
            true => then(self, cx),
            false => self.p2p_explain(move |this, _, cx| then(this, cx), cx),
        }
    }

    // The explainer; `then` runs once it's accepted.
    fn p2p_explain(&mut self, then: impl Fn(&mut Waffle, &mut Window, &mut Context<Waffle>) + 'static, cx: &mut Context<Self>) {
        self.confirm(
            CONSENT_TITLE,
            CONSENT_BODY,
            "Continue",
            move |this, window, cx| {
                this.prefs.p2p.consented = true;
                this.prefs.save();
                then(this, window, cx);
            },
            cx,
        );
        if let Some(dialog) = &mut self.dialog {
            dialog.danger = false;
        }
    }

    /// Before the first Waffle P2P file is sent: shows the explainer and returns true, leaving the message and its
    /// files in the composer. Accepting it submits the message again, now whole.
    pub(crate) fn p2p_explain_first(&mut self, channel: String, confirmed: bool, cx: &mut Context<Self>) -> bool {
        if self.prefs.p2p.consented {
            return false;
        }
        self.p2p_explain(
            move |this, window, cx| {
                // The composer in use may be another channel's by now; that one's message isn't what was sent.
                if this.compose_channel().is_some_and(|c| c.id == channel) {
                    this.submit(confirmed, window, cx);
                }
            },
            cx,
        );
        true
    }

    pub(crate) fn p2p_download(&mut self, transfer: Entity<Transfer>, cx: &mut Context<Self>) {
        let Some(me) = self.me.as_ref().map(|m| m.id.clone()) else { return };
        let limit = self.prefs.p2p.cache_limit();
        self.p2p_consent(move |_, cx| transfer.update(cx, |t, cx| t.download(me.clone(), limit, cx)), cx);
    }

    // Only once consented: auto-download never asks.
    pub(crate) fn p2p_contribute(&mut self, transfer: Entity<Transfer>, cx: &mut Context<Self>) {
        let Some(me) = self.me.as_ref().map(|m| m.id.clone()) else { return };
        let limit = self.prefs.p2p.cache_limit();
        self.p2p_consent(move |_, cx| transfer.update(cx, |t, cx| t.contribute(me.clone(), limit, cx)), cx);
    }

    /// Everyone sharing `transfer`'s file, with who posted it.
    pub(crate) fn p2p_seeders(&mut self, transfer: Entity<Transfer>, cx: &mut Context<Self>) {
        self.notice("People sharing it", SEEDERS_BODY, "Done", cx);
        self.set_dialog_view(super::seeders::view(transfer, cx));
    }

    /// The card's menu: auto-download for whoever posted it and, in a group DM, for the group. Named, so it
    /// reads as a setting for them, not for this one file.
    pub(crate) fn p2p_card_menu(&mut self, transfer: Entity<Transfer>, at: gpui_kit::Point<gpui_kit::Pixels>, cx: &mut Context<Self>) {
        if transfer.read(cx).is_sender() {
            return self.p2p_own_menu(transfer, at, cx);
        }
        let t = transfer.read(cx);
        let (sender, who, channel) = (t.manifest.sender_id.clone(), t.sender_name.clone(), t.channel.clone());
        let group = self.dms.iter().any(|c| c.id == channel && c.raw_type == 3);
        self.open_live_menu(
            at,
            move |this, _| {
                let auto = &this.prefs.p2p.auto;
                let (sender, channel) = (sender.clone(), channel.clone());
                let mut out = vec![
                    item(format!("Auto-Download From {who}"), {
                        let sender = sender.clone();
                        move |this, _, cx| this.update_prefs(cx, |p| toggle(&mut p.p2p.auto.people, &sender))
                    })
                    .checked(auto.people.contains(&sender))
                    .icon(Glyph::Download)
                    .entry(),
                ];
                if group {
                    out.push(item("Auto-Download in This Group", {
                        let channel = channel.clone();
                        move |this, _, cx| this.update_prefs(cx, |p| toggle(&mut p.p2p.auto.groups, &channel))
                    }).checked(auto.groups.contains(&channel)).icon(Glyph::Download).entry());
                }
                out
            },
            cx,
        );
        self.set_menu_width(CARD_MENU_WIDTH);
    }

    // Your own share's menu: how long it stays shared, its link, and the original file.
    fn p2p_own_menu(&mut self, transfer: Entity<Transfer>, at: gpui_kit::Point<gpui_kit::Pixels>, cx: &mut Context<Self>) {
        let t = transfer.read(cx);
        let (place, who, link, source) = (t.place, t.who.clone(), t.manifest.link(), t.own.source.clone());
        self.open_live_menu(
            at,
            move |_, cx| {
                let keep = transfer.read(cx).own.keep;
                let mut out = vec![label("Keep sharing")];
                out.extend(place.choices().iter().map(|&choice| {
                    let transfer = transfer.clone();
                    item(choice.label(place, &who), move |_, _, cx| transfer.update(cx, |t, cx| t.set_keep(choice, cx))).radio(keep == choice).entry()
                }));
                out.push(Entry::Separator);
                let link = link.clone();
                out.push(item("Copy Waffle P2P Link", move |this, _, cx| this.copy_text(link.clone(), cx)).icon(Glyph::Copy).entry());
                if let Some(source) = source.clone() {
                    out.push(item("Show Original", move |_, _, cx| cx.reveal_path(&source)).icon(Glyph::Folder).entry());
                }
                out.extend([Entry::Separator, label("Shares only while Waffle is open")]);
                out
            },
            cx,
        );
        self.set_menu_width(CARD_MENU_WIDTH);
    }

    fn p2p_auto_download(&mut self, transfer: Entity<Transfer>, channel: &str, cx: &mut Context<Self>) {
        let p2p = &self.prefs.p2p;
        let Some(me) = self.me.as_ref().map(|m| m.id.clone()) else { return };
        let manifest = &transfer.read(cx).manifest;
        // GAP: metered networks don't pause it yet; Waffle doesn't read the OS's "expensive network" flag.
        // Programs and installers always wait for a click, whoever sent them.
        if !p2p.consented || transfer.read(cx).declined || manifest.sender_id == me || super::disk::is_executable(&manifest.name) || !p2p.auto.wants(&manifest.sender_id, channel, manifest.size, false) {
            return;
        }
        let limit = p2p.cache_limit();
        transfer.update(cx, |t, cx| t.download(me, limit, cx));
    }

    /// Shares `files` from this computer, each posted as its own message once its encrypted copy is ready.
    pub(crate) fn p2p_share(&mut self, files: Vec<PendingFile>, cx: &mut Context<Self>) {
        let (Some(channel), Some(me)) = (self.compose_channel().cloned(), self.me.clone()) else { return };
        self.p2p_consent(
            move |this, cx| {
                let names: Vec<&str> = files.iter().map(|f| f.name.as_str()).collect();
                this.show_toast(format!("Preparing {} for Waffle P2P. It posts once it's ready.", names.join(", ")), cx);
                for file in &files {
                    let (waffle, channel, me) = (cx.entity().downgrade(), channel.clone(), me.clone());
                    let post = waffle.clone();
                    transfer::send(file.path.clone(), file.name.clone(), me.id.clone(), channel.id.clone(), waffle, move |manifest, cx| {
                        post.update(cx, |this, cx| this.send_text(channel, me, share_text(&manifest), None, false, Default::default(), cx)).ok();
                    }, cx);
                }
            },
            cx,
        );
    }

    /// A message was deleted: if it was your own Waffle P2P post, its files stop being shared, so the link goes dead
    /// with the message. GAP: a post deleted from another device while its channel isn't loaded here isn't seen,
    /// and keeps sharing until stopped from its card or Clear Cache.
    pub(crate) fn message_deleted(&mut self, channel_id: &str, id: &str, cx: &mut Context<Self>) {
        self.search_hit_deleted(id, cx);
        let me = self.me.as_ref().map(|m| m.id.clone());
        let mine = self.message_mut(channel_id, id).filter(|m| me.as_ref() == Some(&m.author.id)).map(|m| posted_links(m)).unwrap_or_default();
        for manifest in mine {
            if let Some(transfer) = transfer::existing(&manifest, cx).filter(|t| t.read(cx).is_sender()) {
                transfer.update(cx, |t, cx| t.stop_contributing(cx));
            }
        }
        self.remove_message(channel_id, id);
    }

    pub(crate) fn p2p_restore(&mut self, cx: &mut Context<Self>) {
        let Some(me) = self.me.as_ref().map(|m| m.id.clone()) else { return };
        transfer::restore(me, cx.entity().downgrade(), cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_posted_text_is_recognised_and_its_link_reads_back() {
        let manifest = Manifest { name: "big*day.mov".into(), size: 3 << 30, mime: "video/mp4".into(), root: [1; 32], key: [2; 32], sender_id: "1".into(), sender_node: [3; 32], video: None };
        let text = share_text(&manifest);
        assert!(text.starts_with("**big\\*day.mov** (3.00 GB), shared with Waffle P2P: https://"), "{text}");
        assert!(is_share_text(&text));
        assert_eq!(Manifest::find_all(&text), vec![manifest]);
        assert!(!is_share_text("look https://trywaffle.dev/p2p"));
        assert!(is_share_url("https://trywaffle.dev/p2p#v1.abc"));
        assert!(is_share_url("https://waffle.frsty.dev/p2p#v1.abc"));
    }

    #[test]
    fn a_share_reads_as_its_files_everywhere_else() {
        let manifest = Manifest { name: "holiday-photos.zip".into(), size: 1 << 30, mime: "application/zip".into(), root: [1; 32], key: [2; 32], sender_id: "7".into(), sender_node: [3; 32], video: None };
        let author = crate::discord::User { id: "7".into(), ..Default::default() };
        let mut message = Message { content: share_text(&manifest), author, ..Default::default() };
        assert_eq!(summary(&message).as_deref(), Some("holiday-photos.zip (1.00 GB)"));
        assert_eq!(share_link(&message), Some(manifest.link()));
        message.author.id = "8".into();
        assert_eq!(summary(&message), None, "a link passed off as someone else's is just text");
    }
}
