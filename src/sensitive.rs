// The account's sensitive media filters: whether a flagged picture or video shows, is covered until clicked, or
// is kept covered, by what it holds and who sent it where.
use crate::{
    Waffle,
    discord::{Channel, Media, Message, Relation},
};

// The flags Discord's scan puts on an attachment or embed; both use the same bits.
const SEXUAL: u64 = 1 << 4;
const GRAPHIC: u64 = 1 << 6;
const SELF_HARM: u64 = 1 << 7;
pub const FLAGS: u64 = SEXUAL | GRAPHIC | SELF_HARM;

// One kind of media's choices, as the account settings hold them: 0 unset, 1 show, 2 cover, 3 block.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Filter {
    pub guilds: u8,
    pub friends: u8,
    pub others: u8,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Filters {
    pub sexual: Filter,
    pub graphic: Filter,
    pub self_harm: Filter,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum Place {
    #[default]
    Server,
    Friend,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Cover {
    None,
    Until,
    Always,
}

// The filters as they apply in one channel.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Guard {
    pub filters: Filters,
    pub place: Place,
    pub minor: bool,
}

impl Guard {
    pub fn cover(&self, flags: u64) -> Cover {
        let Filters { sexual, graphic, self_harm } = self.filters;
        [(SEXUAL, sexual), (GRAPHIC, graphic), (SELF_HARM, self_harm)].into_iter().filter(|(bit, _)| flags & bit != 0).map(|(_, filter)| self.one(filter)).max().unwrap_or(Cover::None)
    }

    fn one(&self, filter: Filter) -> Cover {
        let choice = match self.place {
            Place::Server => filter.guilds,
            Place::Friend => filter.friends,
            Place::Other => filter.others,
        };
        match choice {
            3.. => Cover::Always,
            2 => Cover::Until,
            // Under 18 nothing flagged shows by itself, whatever was picked.
            _ if self.minor => Cover::Until,
            1 => Cover::None,
            _ if self.place == Place::Other => Cover::Until,
            _ => Cover::None,
        }
    }
}

impl Waffle {
    // `channel` is where the media shows; none (a list across channels) counts as a server.
    pub(crate) fn sensitive_guard(&self, channel: Option<&Channel>) -> Guard {
        let friend = |id: &str| self.relationships.iter().any(|r| r.kind == Relation::Friend && r.user.id == id);
        let dm = channel.filter(|c| self.dms.iter().any(|d| d.id == c.id));
        // GAP: Discord asks who sent each message; a group here is only as trusted as its least known member.
        let place = match dm {
            None => Place::Server,
            Some(dm) if dm.recipient.iter().chain(&dm.recipients).all(|u| friend(&u.id)) => Place::Friend,
            Some(_) => Place::Other,
        };
        Guard { filters: self.account_settings.sensitive, place, minor: self.my_account.nsfw_allowed == Some(false) }
    }

    // Whether the message keeps this picture covered: flagged, or a spoiler not opened yet.
    pub(crate) fn hides_media(&self, message: &Message, media: &Media) -> bool {
        if media.spoiler && !matches!(self.prefs.spoilers, crate::settings::Spoilers::Always) {
            let opened = message.media.iter().position(|m| m.url == media.url).is_some_and(|i| self.revealed.borrow().contains(&crate::chat::spoiler_key(message, i)));
            if !opened {
                return true;
            }
        }
        if media.sensitive == 0 || message.author.id == self.my_id() {
            return false;
        }
        let place = self.place_of(message.guild_id.as_deref(), &message.channel_id).map(|(_, channel)| channel);
        self.sensitive_guard(place.as_ref()).cover(media.sensitive) != Cover::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unset_covers_only_strangers_dms_for_an_adult() {
        let at = |place, minor| Guard { place, minor, ..Default::default() }.cover(SEXUAL);
        assert_eq!([at(Place::Server, false), at(Place::Friend, false), at(Place::Other, false)], [Cover::None, Cover::None, Cover::Until]);
        assert_eq!(at(Place::Server, true), Cover::Until);
    }

    #[test]
    fn the_strictest_matching_filter_wins() {
        let filters = Filters { sexual: Filter { guilds: 1, ..Default::default() }, graphic: Filter { guilds: 3, ..Default::default() }, ..Default::default() };
        let guard = Guard { filters, ..Default::default() };
        assert_eq!(guard.cover(SEXUAL), Cover::None);
        assert_eq!(guard.cover(SEXUAL | GRAPHIC), Cover::Always);
        assert_eq!(guard.cover(0), Cover::None);
    }
}
