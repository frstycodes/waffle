// The app icon's badge, as Discord counts it: unread mentions and DMs plus friend requests waiting for you, or a
// dot when there are none but something is unread. The setting governs the dot alone; the number always shows.
use std::cell::Cell;

use crate::Waffle;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Badge {
    #[default]
    None,
    Dot,
    Count(u32),
}

impl Badge {
    fn of(count: u32, unread: impl FnOnce() -> bool) -> Self {
        match count {
            0 if unread() => Badge::Dot,
            0 => Badge::None,
            n => Badge::Count(n),
        }
    }

    // As the icon says it; "" for none.
    pub(crate) fn label(self) -> String {
        match self {
            Badge::None => String::new(),
            Badge::Dot => "\u{2022}".to_owned(),
            Badge::Count(n) => n.to_string(),
        }
    }
}

thread_local! {
    // The badge last given to the system; None before the first.
    static SHOWN: Cell<Option<Badge>> = const { Cell::new(None) };
}

impl Waffle {
    pub(crate) fn update_badge(&self) {
        self.clear_read_notices();
        let count = self.seen_mentions() + self.incoming_requests().count() as u32;
        let badge = Badge::of(count, || self.prefs.dock_badge && self.any_server_unread());
        // Every gateway event lands here: only a changed badge reaches the system.
        if SHOWN.get() != Some(badge) && set(badge) {
            SHOWN.set(Some(badge));
        }
    }

    // Mentions where you can still look: a channel you lost, a server you left or a message request keeps its
    // read state without counting.
    fn seen_mentions(&self) -> u32 {
        self.read_states.iter().filter(|(id, read)| read.mentions > 0 && self.can_look(id)).map(|(_, read)| read.mentions).sum()
    }

    fn can_look(&self, id: &str) -> bool {
        let me = self.my_id();
        self.dms.iter().any(|d| d.id == id)
            || self.guilds.iter().any(|g| {
                let threads = g.threads.iter().filter(|t| t.thread.as_ref().is_some_and(|m| m.joined && !m.archived));
                let here = g.channels.iter().chain(threads).find(|c| c.id == id);
                here.is_some() && g.viewable(me, here.into_iter()).next().is_some()
            })
    }

    // Stops at the first unread server; the cheap test comes first, since this runs while nothing mentions you.
    fn any_server_unread(&self) -> bool {
        self.guilds.iter().any(|g| g.channels.iter().chain(&g.threads).any(|c| self.unread(&c.id)) && self.guild_badge(g).0)
    }

    // Notifications about messages you've read since, here or on another device, leave the notification list.
    fn clear_read_notices(&self) {
        super::platform::forget(|link| {
            let Some(super::DiscordLink::Message { channel, message, .. }) = crate::link_preview::parse(link) else { return false };
            let read = self.read_states.get(&channel).map_or(0, |r| r.last_read);
            message.parse::<u64>().is_ok_and(|id| id <= read)
        });
    }
}

// Whether the system took it.
#[cfg(target_os = "macos")]
fn set(badge: Badge) -> bool {
    use objc2::{
        msg_send,
        runtime::{AnyClass, AnyObject},
    };
    use objc2_foundation::NSString;
    let label = NSString::from_str(&badge.label());
    // SAFETY: plain AppKit messages on the main thread; nil checks below.
    unsafe {
        let Some(class) = AnyClass::get(c"NSApplication") else { return false };
        let app: *mut AnyObject = msg_send![class, sharedApplication];
        if app.is_null() {
            return false;
        }
        let tile: *mut AnyObject = msg_send![app, dockTile];
        let _: () = msg_send![tile, setBadgeLabel: &*label];
    }
    true
}

#[cfg(not(target_os = "macos"))]
fn set(badge: Badge) -> bool {
    crate::taskbar_badge::set(badge)
}

#[cfg(test)]
mod tests {
    use super::Badge;

    #[test]
    fn a_number_outranks_the_dot_and_is_never_capped() {
        assert_eq!(Badge::of(0, || false).label(), "");
        assert_eq!(Badge::of(0, || true).label(), "\u{2022}");
        assert_eq!(Badge::of(1204, || panic!("a count needs no scan")).label(), "1204");
    }
}
