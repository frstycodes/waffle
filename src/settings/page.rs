use crate::icons::Glyph;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Page {
    Account,
    Profiles,
    ContentSocial,
    AuthorizedApps,
    Devices,
    Connections,
    Appearance,
    Accessibility,
    VoiceVideo,
    Chat,
    Notifications,
    Keybinds,
    Advanced,
    CloudStorage,
    #[cfg(feature = "p2p")]
    WaffleP2p,
    Updates,
    ActivityPrivacy,
    GameOverlay,
    Clips,
    Experiments,
}

impl Page {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Page::Account => "My account",
            Page::Profiles => "Profiles",
            Page::ContentSocial => "Content and social",
            Page::AuthorizedApps => "Authorized Apps",
            Page::Devices => "Devices",
            Page::Connections => "Connections",
            Page::Appearance => "Appearance",
            Page::Accessibility => "Accessibility",
            Page::VoiceVideo => "Voice and video",
            Page::Chat => "Chat",
            Page::Notifications => "Notifications",
            Page::Keybinds => "Keybinds",
            Page::Advanced => "Advanced",
            Page::CloudStorage => "Cloud storage",
            #[cfg(feature = "p2p")]
            Page::WaffleP2p => "Waffle P2P",
            Page::Updates => "Updates",
            Page::ActivityPrivacy => "Activity privacy",
            Page::GameOverlay => "Game overlay",
            Page::Clips => "Clips",
            Page::Experiments => "Experiments",
        }
    }

    pub(super) fn glyph(self) -> Glyph {
        match self {
            Page::Account => Glyph::UserCircle,
            Page::Profiles => Glyph::Id,
            Page::ContentSocial => Glyph::Shield,
            Page::AuthorizedApps => Glyph::Link,
            Page::Devices => Glyph::DeviceMobile,
            Page::Connections => Glyph::Usb,
            Page::Appearance => Glyph::Palette,
            Page::Accessibility => Glyph::Eye,
            Page::VoiceVideo => Glyph::Mic,
            Page::Chat => Glyph::ChatRound,
            Page::Notifications => Glyph::Bell,
            Page::Keybinds => Glyph::Keyboard,
            Page::Advanced => Glyph::Settings,
            Page::CloudStorage => Glyph::Cloud,
            #[cfg(feature = "p2p")]
            Page::WaffleP2p => Glyph::P2p,
            Page::Updates => Glyph::Download,
            Page::ActivityPrivacy => Glyph::Game,
            Page::GameOverlay => Glyph::AppWindow,
            Page::Clips => Glyph::Scissors,
            Page::Experiments => Glyph::Lightbulb,
        }
    }

    // Whether the nav lists the page: Experiments has nothing on it between trials, and then isn't.
    pub(super) fn listed(self) -> bool {
        !super::registry::groups(super::registry::SETTINGS, self).is_empty()
    }

    // In-page anchors listed under the open page.
    pub(super) fn sections(self) -> &'static [&'static str] {
        match self {
            Page::VoiceVideo => &["Voice", "Camera", "Streaming", "Sounds", "Advanced"],
            _ => &[],
        }
    }
}

// Discord's headings. My account sits on its own as the identity row at the top of the nav; Developer only
// is listed while Developer mode is on, as Discord's is.
pub(super) const NAV: [(&str, &[Page]); 4] = [
    ("User settings", &[Page::Profiles, Page::ContentSocial, Page::Connections, Page::AuthorizedApps, Page::Devices]),
    ("App settings", &[Page::Appearance, Page::Accessibility, Page::VoiceVideo, Page::Chat, Page::Notifications, Page::Keybinds, Page::CloudStorage, #[cfg(feature = "p2p")] Page::WaffleP2p, Page::Advanced, Page::Updates]),
    ("Activity settings", &[Page::ActivityPrivacy, Page::GameOverlay, Page::Clips]),
    (DEVELOPER_ONLY, &[Page::Experiments]),
];

// The pages the nav lists, for the quick switcher.
pub(crate) fn pages() -> impl Iterator<Item = Page> {
    std::iter::once(Page::Account).chain(NAV.iter().flat_map(|(_, pages)| pages.iter().copied())).filter(|page| page.listed())
}

pub(super) const DEVELOPER_ONLY: &str = "Developer only";

