// Waffle's pictures, where Discord leads a screen with an illustration (docs/illustrations.md): the logo's dog in a small
// scene, two colours of the coat being worn. design/rebrand/art.js draws them and export-pictures.mjs writes them to
// assets/pictures with their inks left open ({a}, {b}…); `load` fills in a coat's, which are in inks.tsv.
use gpui_kit::{App, Hsla, SharedString, component::ActiveTheme as _};

use crate::{coat::Coat, palette};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Illustration {
    FriendsOnline,
    FriendsAll,
    FriendsPending,
    FriendsBlocked,
    PinsEmpty,
    SearchEmpty,
    InboxEmpty,
    ForumEmpty,
    LoadFailed,
    ReportSent,
    // Heads the voice channel status dialog.
    VoiceStatus,
    WhatsNew,
    // The Windows installer while it works.
    Installer,
}

// A picture's height for its width.
pub const SHAPE: f32 = 190. / 300.;
const FOLDER: &str = "pictures/";
const INKS: &str = include_str!("../assets/pictures/inks.tsv");

impl Illustration {
    pub const ALL: [Self; 13] = [Self::FriendsOnline, Self::FriendsAll, Self::FriendsPending, Self::FriendsBlocked, Self::PinsEmpty, Self::SearchEmpty, Self::InboxEmpty, Self::ForumEmpty, Self::LoadFailed, Self::ReportSent, Self::VoiceStatus, Self::WhatsNew, Self::Installer];

    // What `img` loads for it in the coat and theme on screen; another coat is another path, so nothing stale is kept.
    pub fn path(self, cx: &App) -> SharedString {
        self.worn(palette::coat(), cx.theme().is_dark()).into()
    }

    fn worn(self, coat: Coat, dark: bool) -> String {
        format!("{FOLDER}{}/{}-{}.svg", self.source().0, coat.key(), if dark { "dark" } else { "light" })
    }

    fn source(self) -> (&'static str, &'static str) {
        match self {
            Self::FriendsOnline => ("friends-online", include_str!("../assets/pictures/friends-online.svg")),
            Self::FriendsAll => ("friends-all", include_str!("../assets/pictures/friends-all.svg")),
            Self::FriendsPending => ("friends-pending", include_str!("../assets/pictures/friends-pending.svg")),
            Self::FriendsBlocked => ("friends-blocked", include_str!("../assets/pictures/friends-blocked.svg")),
            Self::PinsEmpty => ("pins-empty", include_str!("../assets/pictures/pins-empty.svg")),
            Self::SearchEmpty => ("search-empty", include_str!("../assets/pictures/search-empty.svg")),
            Self::InboxEmpty => ("inbox-empty", include_str!("../assets/pictures/inbox-empty.svg")),
            Self::ForumEmpty => ("forum-empty", include_str!("../assets/pictures/forum-empty.svg")),
            Self::LoadFailed => ("load-failed", include_str!("../assets/pictures/load-failed.svg")),
            Self::ReportSent => ("report-sent", include_str!("../assets/pictures/report-sent.svg")),
            Self::VoiceStatus => ("voice-status", include_str!("../assets/pictures/voice-status.svg")),
            Self::WhatsNew => ("whats-new", include_str!("../assets/pictures/whats-new.svg")),
            Self::Installer => ("installer", include_str!("../assets/pictures/installer.svg")),
        }
    }
}

// One of the pictures' inks by its letter (`v` the air, `b` a thing…; see design/rebrand/art.js), in the coat and theme on screen.
pub fn ink(role: &str, cx: &App) -> Hsla {
    let mode = if cx.theme().is_dark() { "dark" } else { "light" };
    let hex = inked(role, palette::coat(), mode).expect("inks.tsv has every role for every coat and mode");
    palette::data_color(hex)
}

fn inked(role: &str, coat: Coat, mode: &str) -> Option<u32> {
    let mut lines = INKS.lines().map(|line| line.split('\t'));
    let column = lines.next()?.position(|r| r == role)?;
    let mut inks = lines.find(|line| line.clone().take(2).eq([coat.key(), mode]))?;
    u32::from_str_radix(inks.nth(column)?.strip_prefix('#')?, 16).ok()
}

// The picture at one of `Illustration::path`'s paths, coloured in.
pub fn load(path: &str) -> Option<Vec<u8>> {
    let (name, look) = path.strip_prefix(FOLDER)?.strip_suffix(".svg")?.split_once('/')?;
    let (coat, mode) = look.split_once('-')?;
    let (_, svg) = Illustration::ALL.into_iter().map(Illustration::source).find(|(n, _)| *n == name)?;
    let mut lines = INKS.lines();
    let roles = lines.next()?.split('\t').skip(2);
    let inks = lines.map(|line| line.split('\t')).find_map(|mut inks| (inks.next() == Some(coat) && inks.next() == Some(mode)).then_some(inks))?;
    Some(roles.zip(inks).fold(svg.to_owned(), |svg, (role, ink)| svg.replace(&format!("{{{role}}}"), ink)).into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_coat_has_every_ink() {
        for (coat, mode) in Coat::ALL.into_iter().flat_map(|coat| [(coat, "light"), (coat, "dark")]) {
            for role in ["v", "p", "d", "k", "gr", "l", "b", "m"] {
                assert!(inked(role, coat, mode).is_some(), "{role} of {} {mode}", coat.key());
            }
        }
    }

    #[test]
    fn every_picture_is_coloured_in_for_every_coat() {
        for art in Illustration::ALL {
            for (coat, dark) in Coat::ALL.into_iter().flat_map(|coat| [(coat, false), (coat, true)]) {
                let path = art.worn(coat, dark);
                let svg = String::from_utf8(load(&path).unwrap_or_else(|| panic!("{path} is missing"))).expect("utf-8");
                assert!(svg.starts_with("<svg") && !svg.contains('{'), "{path} has an ink left open");
            }
        }
        assert!(load("pictures/friends-all/mauve-light.svg").is_none() && load("brand/waffle-mark.svg").is_none());
    }

    #[test]
    fn a_pictures_dog_is_the_coats() {
        for coat in Coat::ALL {
            for (shades, dark) in [(&coat.dyed().light, false), (&coat.dyed().dark, true)] {
                let svg = String::from_utf8(load(&Illustration::ForumEmpty.worn(coat, dark)).expect("the forum's picture")).expect("utf-8");
                assert!(svg.contains(&format!("#{:06x}", shades.dog)), "{coat:?} is out of date: run design/rebrand/export-pictures.mjs");
            }
        }
    }
}
