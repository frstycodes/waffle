// What the emoji picker lists: the sections, how each is marked, and the search over them.
use super::*;
use crate::ui::Icon;

pub(crate) struct EmojiSection {
    // Discord's own word for the section, or the server's id: what a fold is remembered by.
    pub(crate) key: String,
    pub(crate) lead: SectionLead,
    pub(crate) name: SharedString,
    pub(crate) items: Vec<Emoji>,
    pub(crate) folded: bool,
}

// Discord shows this many of your most used.
const FREQUENT: usize = 32;

// Recent and the Unicode groups are marked by an icon, a server's own emoji by its icon.
#[derive(Clone)]
pub(crate) enum SectionLead {
    Glyph(Glyph),
    Server { icon: Option<String>, name: String },
}

impl SectionLead {
    pub(crate) fn render(&self, cx: &App) -> AnyElement {
        match self {
            SectionLead::Glyph(glyph) => Icon::new(*glyph).size(ui::ICON_LG).into_any_element(),
            SectionLead::Server { icon, name } => ui::server_tile(icon.as_deref(), name, 24., cx),
        }
    }

    pub(crate) fn small(&self, cx: &App) -> AnyElement {
        match self {
            SectionLead::Glyph(glyph) => Icon::new(*glyph).size(ui::ICON_SM).into_any_element(),
            SectionLead::Server { icon, name } => ui::server_tile(icon.as_deref(), name, 16., cx),
        }
    }
}

// A Unicode group's name, the icon that marks it in the picker's rail, and Discord's key for it. Discord has faces
// and people as one group, "people"; the second half here goes by a key of its own.
fn group_name(group: emojis::Group) -> (&'static str, Glyph, &'static str) {
    use emojis::Group::*;
    match group {
        SmileysAndEmotion => ("Smileys & Emotion", Glyph::Emoji, "people"),
        PeopleAndBody => ("People", Glyph::HandWaving, "people-body"),
        AnimalsAndNature => ("Nature", Glyph::Leaf, "nature"),
        FoodAndDrink => ("Food & Drink", Glyph::Hamburger, "food"),
        TravelAndPlaces => ("Travel & Places", Glyph::Airplane, "travel"),
        Activities => ("Activities", Glyph::SoccerBall, "activity"),
        Objects => ("Objects", Glyph::Lightbulb, "objects"),
        Symbols => ("Symbols", Glyph::Heart, "symbols"),
        Flags => ("Flags", Glyph::Flag, "flags"),
    }
}

impl Waffle {
    // What the foot says of an emoji: its server, or that it's Unicode.
    pub(super) fn emoji_source(&self, emoji: &Emoji) -> SharedString {
        let Some(id) = &emoji.id else { return "Unicode emoji".into() };
        self.guilds.iter().find(|g| g.emojis.iter().any(|e| e.id.as_ref() == Some(id))).map_or_else(|| "Custom emoji".into(), |g| g.name.clone().into())
    }

    // What the picker lists for the current search: your most used (only before you search), this server's, every other
    // server's with Nitro, then Unicode by group.
    pub(crate) fn emoji_sections(&self, cx: &App) -> Vec<EmojiSection> {
        let query = self.emoji_search.read(cx).value().to_lowercase();
        let mut sections = Vec::new();
        if query.is_empty() {
            let favorites = self.favorite_emojis();
            if !favorites.is_empty() {
                sections.push(EmojiSection { key: "FAVORITES".into(), lead: SectionLead::Glyph(Glyph::Star), name: "Favorites".into(), items: favorites, folded: false });
            }
            let pad = &crate::message_menu::QUICK_PAD;
            let frequent = match &self.emoji_picker {
                Some(EmojiTarget::Reaction(_)) => self.prefs.frequent_usable_emojis(FREQUENT, pad, self.emoji_usable_here()),
                _ => self.prefs.extras.message_emojis.frequent(FREQUENT, pad, self.emoji_usable_here(), chrono::Utc::now().timestamp()),
            };
            sections.push(EmojiSection { key: "RECENT".into(), lead: SectionLead::Glyph(Glyph::Recent), name: "Frequently Used".into(), items: frequent, folded: false });
        }
        let here = self.guild_id.as_deref();
        let (own, others): (Vec<_>, Vec<_>) = self.guilds.iter().filter(|g| !g.emojis.is_empty()).partition(|g| Some(g.id.as_str()) == here);
        let of_server = |guild: &crate::discord::Guild| {
            let custom: Vec<Emoji> = guild.emojis.iter().filter(|e| query.is_empty() || e.name.to_lowercase().contains(&query)).cloned().collect();
            let name: SharedString = guild.name.clone().into();
            (!custom.is_empty()).then(|| EmojiSection { key: guild.id.clone(), lead: SectionLead::Server { icon: guild.icon.clone(), name: guild.name.clone() }, name, items: custom, folded: false })
        };
        sections.extend(own.iter().filter_map(|g| of_server(g)));
        let everywhere = self.my_account.premium;
        if everywhere {
            sections.extend(others.iter().filter_map(|g| of_server(g)));
        }
        for group in emojis::Group::iter() {
            let items: Vec<Emoji> = group
                .emojis()
                .filter(|e| skin_tone::is_listed(e) && (query.is_empty() || e.name().contains(&query) || e.shortcodes().any(|s| s.contains(&query))))
                .map(|e| Emoji::unicode(skin_tone::toned(e, self.prefs.emoji_skin_tone).as_str()))
                .collect();
            if !items.is_empty() {
                let (name, glyph, key) = group_name(group);
                sections.push(EmojiSection { key: key.into(), lead: SectionLead::Glyph(glyph), name: name.into(), items, folded: false });
            }
        }
        // Without Nitro other servers' emoji are only shown: last, clear of what you can use.
        if !everywhere {
            sections.extend(others.iter().filter_map(|g| of_server(g)));
        }
        // A search looks inside folded ones.
        for section in sections.iter_mut().filter(|_| query.is_empty()) {
            section.folded = self.account_settings.emoji_folded.contains(&section.key);
        }
        sections
    }
}
