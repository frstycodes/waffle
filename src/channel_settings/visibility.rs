// Content Visibility: whether a channel shows straight away, asks past a spoiler warning, or asks for age first.
use serde_json::{Map, Value, json};

use crate::{Waffle, discord::ChannelProps};

// The channel flag IS_SPOILER_CHANNEL.
pub const SPOILER: u64 = 1 << 21;
// A media channel whose posts offer no way to save or copy their pictures (HIDE_MEDIA_DOWNLOAD_OPTIONS).
pub const SAVING_OFF: u64 = 1 << 15;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Visibility {
    Default,
    Spoiler,
    AgeRestricted,
}

impl Visibility {
    pub fn of(props: &ChannelProps) -> Self {
        match (props.nsfw, props.flags & SPOILER != 0) {
            (true, _) => Self::AgeRestricted,
            (false, true) => Self::Spoiler,
            (false, false) => Self::Default,
        }
    }

    pub fn set(self, props: &mut ChannelProps) {
        props.nsfw = self == Self::AgeRestricted;
        props.flags &= !SPOILER;
        if self == Self::Spoiler {
            props.flags |= SPOILER;
        }
    }
}

// The whole flags number when one of its bits set here changed; a forum's own flag change writes over it from the same number.
pub fn patch(old: &ChannelProps, new: &ChannelProps, body: &mut Map<String, Value>) {
    if (old.flags ^ new.flags) & (SPOILER | SAVING_OFF) != 0 {
        body.insert("flags".into(), json!(new.flags));
    }
}

impl Waffle {
    /// Whether the pictures posted in `channel_id` may be saved and copied: a media channel can say no for its posts.
    pub(crate) fn can_save_media(&self, channel_id: &str) -> bool {
        let media = self.guilds.iter().find_map(|g| g.channel(g.channel(channel_id)?.parent_id.as_deref()?));
        media.is_none_or(|c| c.props.flags & SAVING_OFF == 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turning_saving_off_sends_the_flags() {
        let (old, mut body) = (ChannelProps { flags: 0b10, ..Default::default() }, Map::new());
        patch(&old, &ChannelProps { flags: 0b10 | SAVING_OFF, ..Default::default() }, &mut body);
        assert_eq!(body["flags"], json!(0b10 | SAVING_OFF));
    }

    #[test]
    fn one_choice_at_a_time_and_other_flags_stay() {
        let old = ChannelProps { flags: 0b10, ..Default::default() };
        let mut new = old.clone();
        Visibility::Spoiler.set(&mut new);
        assert_eq!((Visibility::of(&new), new.flags), (Visibility::Spoiler, SPOILER | 0b10));
        let mut body = Map::new();
        patch(&old, &new, &mut body);
        assert_eq!(body["flags"], json!(SPOILER | 0b10));
        Visibility::AgeRestricted.set(&mut new);
        assert_eq!((Visibility::of(&new), new.nsfw, new.flags), (Visibility::AgeRestricted, true, 0b10));
    }
}
