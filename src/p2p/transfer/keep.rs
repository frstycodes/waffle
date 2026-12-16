// Where a share was posted and how long your own stays shared: a DM's until they have it, a group's until everyone
// does, a server's for a day. Stopping keeps the encrypted copy so Share Again picks the same link back up.
use std::{collections::BTreeSet, path::PathBuf};

use gpui_kit::{AppContext as _, Context};
use serde::{Deserialize, Serialize};

use super::{NodeKey, Phase, Transfer, close_node, disk, forget_usage, node, seed};
use crate::Waffle;

const HOUR: u64 = 60 * 60;
const DAY: u64 = 24 * HOUR;
const WEEK: u64 = 7 * DAY;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Place {
    // A 1:1 DM: one person to get it to, nobody else to help share it.
    Dm,
    Group,
    #[default]
    Server,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Keep {
    // Until everyone it was posted to has it: the DM's other person, or every member of the group.
    UntilEveryone,
    // Seconds from when it was chosen.
    For(u64),
    #[default]
    UntilStopped,
}

/// Your own share's sharing rules and who has it, saved with its record.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Own {
    // Everyone in the DM but you; empty in a server.
    pub members: Vec<String>,
    pub keep: Keep,
    // Unix seconds when a share kept for a set time ends.
    pub until: Option<u64>,
    pub got_it: BTreeSet<String>,
    // The original file, sealed again if the cache dropped its copy.
    pub source: Option<PathBuf>,
}

impl Place {
    /// The place `channel` is and, in a DM, everyone in it but you.
    pub fn of(channel: &str, waffle: &Waffle) -> (Self, Vec<String>) {
        let Some(dm) = waffle.dms.iter().find(|c| c.id == channel) else { return (Self::Server, Vec::new()) };
        let members = dm.recipients.iter().map(|u| u.id.clone()).collect();
        (if dm.raw_type == 3 { Self::Group } else { Self::Dm }, members)
    }

    pub fn default_keep(self) -> Keep {
        match self {
            Self::Dm | Self::Group => Keep::UntilEveryone,
            Self::Server => Keep::For(DAY),
        }
    }

    pub fn choices(self) -> &'static [Keep] {
        match self {
            Self::Dm => &[Keep::UntilEveryone, Keep::UntilStopped],
            Self::Group => &[Keep::UntilEveryone, Keep::For(DAY), Keep::UntilStopped],
            Self::Server => &[Keep::For(HOUR), Keep::For(DAY), Keep::For(WEEK), Keep::UntilStopped],
        }
    }
}

impl Keep {
    /// The menu's line for it; `who` names a DM's other person.
    pub fn label(self, place: Place, who: &str) -> String {
        match self {
            Self::UntilEveryone if place == Place::Dm => format!("Until {who} has it"),
            Self::UntilEveryone => "Until everyone has it".into(),
            Self::For(secs) => format!("For {}", span(secs)),
            Self::UntilStopped => "Until I stop".into(),
        }
    }
}

impl Own {
    pub fn new(place: Place, members: Vec<String>, source: Option<PathBuf>) -> Self {
        let mut own = Self { members, source, ..Self::default() };
        own.set_keep(place.default_keep(), disk::now());
        own
    }

    pub fn set_keep(&mut self, keep: Keep, now: u64) {
        self.keep = keep;
        self.until = match keep {
            Keep::For(secs) => Some(now + secs),
            Keep::UntilEveryone | Keep::UntilStopped => None,
        };
    }

    pub fn everyone_has_it(&self) -> bool {
        !self.members.is_empty() && self.members.iter().all(|m| self.got_it.contains(m))
    }

    /// Whether sharing should end by now.
    pub fn over(&self, now: u64) -> bool {
        match self.keep {
            Keep::UntilEveryone => self.everyone_has_it(),
            Keep::For(_) => self.until.is_some_and(|until| now >= until),
            Keep::UntilStopped => false,
        }
    }

    /// "23 h left" while a share kept for a set time runs.
    pub fn left(&self, now: u64) -> Option<String> {
        self.until.map(|until| format!("{} left", short(until.saturating_sub(now))))
    }
}

// "an hour", "a day", "a week": the menu's wording.
fn span(secs: u64) -> String {
    match secs {
        HOUR => "an hour".into(),
        DAY => "a day".into(),
        WEEK => "a week".into(),
        s => short(s),
    }
}

// The status line's compact form.
fn short(secs: u64) -> String {
    match secs {
        s if s >= 2 * DAY => format!("{} days", s / DAY),
        s if s >= HOUR => format!("{} h", s / HOUR),
        s => format!("{} min", (s / 60).max(1)),
    }
}

impl Transfer {
    /// Your own share's How long menu: from now on it ends by `keep`, at once if that's already true.
    pub fn set_keep(&mut self, keep: Keep, cx: &mut Context<Self>) {
        self.own.set_keep(keep, disk::now());
        self.record(cx);
        cx.notify();
    }

    /// Ends your own share without dropping its encrypted copy, so Share Again is instant.
    pub fn stop_sharing(&mut self, cx: &mut Context<Self>) {
        if let (Some(node), Some(share)) = (&self.node, &self.share) {
            node.remove(&share.root);
        }
        close_node(self.node_key, self.node.clone(), cx);
        (self.share, self.node, self.ticker) = (None, None, None);
        (self.peers, self.faces) = (Vec::new(), Vec::new());
        self.phase = Phase::Stopped;
        self.record(cx);
        cx.notify();
    }

    /// Where it was posted, read from Waffle: a DM's people come with it.
    pub(super) fn post_in(&mut self, channel: &str, cx: &mut Context<Self>) {
        let Some(waffle) = self.waffle.upgrade() else { return };
        let waffle = waffle.read(cx);
        let (place, members) = Place::of(channel, waffle);
        self.who = members.first().map(|m| waffle.user_name(m, cx)).unwrap_or_default();
        (self.channel, self.place) = (channel.into(), place);
        if self.own.members.is_empty() {
            self.own.members = members;
        }
    }

    // A saved download nobody needs from you: stops sharing it and drops its copy, keeping the record.
    pub(super) fn let_go(&mut self, cx: &mut Context<Self>) {
        if let (Some(node), Some(share)) = (&self.node, &self.share) {
            node.remove(&share.root);
        }
        (self.share, self.node, self.ticker, self.share_only) = (None, None, None, false);
        let id = disk::id(&self.manifest.root);
        // lint-allow(detached-task): deletes two files, then it ends
        cx.background_spawn(async move { disk::drop_copy(&id) }).detach();
        forget_usage(cx);
    }

    pub fn can_share_again(&self) -> bool {
        matches!(self.node_key, NodeKey::Sending(_))
    }

    /// Shares your own file again under its old link: from the cached copy, or sealed again from the original.
    pub fn share_again(&mut self, cx: &mut Context<Self>) {
        let NodeKey::Sending(_) = self.node_key else { return };
        self.own.got_it.clear();
        let keep = self.own.keep;
        self.own.set_keep(keep, disk::now());
        self.phase = Phase::Sharing;
        let node = node(self.node_key, self.manifest.sender_id.clone(), cx);
        let cached = disk::store(&self.manifest.root).is_some_and(|p| p.exists());
        if cached {
            self.attach(node, true, cx);
            self.record(cx);
            return cx.notify();
        }
        let (manifest, source) = (self.manifest.clone(), self.own.source.clone());
        self.fetching = Some(cx.spawn(async move |this, cx| {
            let sealed = async {
                let source = source.ok_or_else(|| "The original file is gone. Share it again from a new message.".to_owned())?;
                let node = node.await.map_err(|e| e.to_string())?;
                let sender = (manifest.sender_id.clone(), node.id());
                let (share, again) = cx.background_spawn(async move { seed(&source, manifest.key, sender) }).await.map_err(|_| "Couldn't read the original file. It may have moved.".to_owned())?;
                match again.root == manifest.root {
                    true => Ok((node, share)),
                    false => Err("The original file changed. Share it again from a new message.".to_owned()),
                }
            };
            let result = sealed.await;
            this.update(cx, |this, cx| {
                this.fetching = None;
                match result {
                    Ok((node, share)) => {
                        node.add(share.clone());
                        (this.share, this.node) = (Some(share), Some(node));
                        this.start_ticking(cx);
                    }
                    Err(why) => this.phase = Phase::Failed(why),
                }
                this.record(cx);
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    // Your own share's end: when everyone has it or its time is up. Returns whether it ended.
    pub(super) fn check_keep(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.is_sender() || self.phase != Phase::Sharing {
            return false;
        }
        let Some(share) = &self.share else { return false };
        let before = self.own.got_it.len();
        self.own.got_it.extend(share.finished());
        let over = self.own.over(disk::now());
        if over {
            self.stop_sharing(cx);
        } else if self.own.got_it.len() != before {
            self.record(cx);
        }
        over
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_share_ends_when_everyone_has_it_or_its_time_is_up() {
        let mut own = Own::new(Place::Group, vec!["a".into(), "b".into()], None);
        own.got_it.insert("a".into());
        assert!(!own.over(0));
        own.got_it.insert("b".into());
        assert!(own.over(0));

        let own = Own::new(Place::Server, Vec::new(), None);
        let until = own.until.unwrap_or_default();
        assert!(!own.over(until - 1) && own.over(until));
        assert_eq!(own.left(until - 23 * HOUR - 5), Some("23 h left".into()));

        let mut own = Own::new(Place::Dm, vec!["a".into()], None);
        own.set_keep(Keep::UntilStopped, 0);
        own.got_it.insert("a".into());
        assert!(!own.over(u64::MAX) && own.until.is_none());
    }

    #[test]
    fn a_server_has_nobody_to_wait_for() {
        let own = Own::new(Place::Server, Vec::new(), None);
        assert!(!own.everyone_has_it());
    }
}
