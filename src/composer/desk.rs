//! What the composer keeps beyond its text: what belongs to one composer (`Extras`, swapped with the thread
//! pane's), and what both share (`Desk`).
use std::collections::{HashMap, HashSet};

use crate::{composer::{edit_box::EditBox, suggest::Asked}, send_later::{Later, Schedule}, sending::refusals::Refusal};

/// One composer's own state, swapped between the channel's and the thread pane's with the rest of it.
#[derive(Default)]
pub(crate) struct Extras {
    pub schedule: Option<Schedule>,
    // A sticker going out with the next message, and the channel it's for.
    pub sticker: Option<(String, crate::discord::Sticker)>,
    // Words picked with the mouse show their formatting bar.
    pub format_bar: bool,
    // The last app command run from here and its channel, until a message goes out: Up in the empty box brings it back.
    pub last_command: Option<(String, crate::drafts::Draft)>,
    pub format_wake: Option<gpui_kit::Task<()>>,
}

/// What the composers share.
#[derive(Default)]
pub(crate) struct Desk {
    // lint-allow(unbounded-growth): one per name typed after an @ this session, a few hundred at most
    pub asked: HashSet<Asked>,
    // An edit on its way to Discord, kept to open again if it's refused.
    pub saving_edit: Option<EditBox>,
    // Why each failed message wasn't sent, by nonce.
    pub refusals: HashMap<String, Refusal>, // lint-allow(unbounded-growth): one per failed message, dropped when it's resent or deleted
    // The tray cards' keyboard focus, by place.
    pub tray: std::cell::RefCell<Vec<gpui_kit::FocusHandle>>, // lint-allow(unbounded-growth): one per file attached at once, ten at most
    pub outbox: crate::sending::outbox::Outbox,
    pub later: Later,
    // When the linked storages were last asked how much room they have.
    pub cloud_asked: Option<std::time::Instant>,
    // Deletes files from the linked storages while there are any to delete.
    pub cloud_clearing: Option<gpui_kit::Task<()>>,
    pub favorites: crate::expression_favorites::Favorites,
    // One recording at a time, whichever channel it's for.
    pub voice_note: Option<gpui_kit::Entity<crate::voice_message::VoiceNote>>,
}
