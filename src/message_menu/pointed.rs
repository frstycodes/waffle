// The emoji, sticker or attachment link a message menu was opened on, and the items Discord adds for it.
use gpui_kit::{App, Context, MouseDownEvent, Window};

use crate::{
    Waffle,
    discord::{Emoji, File, Message, Sticker},
    expression_favorites::Favorite,
    icons::Glyph,
    menu::{Entry, item, submenu},
};

use super::MessageAction;

#[derive(Clone)]
pub(crate) enum Pointed {
    Emoji(Emoji),
    Sticker(Sticker),
    Link(String),
    File(File),
}

impl Pointed {
    fn favorite(&self) -> Option<(Favorite, &'static str)> {
        match self {
            Self::Emoji(emoji) => Some((Favorite::Emoji(emoji.id.clone().unwrap_or_else(|| emoji.name.clone())), "Emoji")),
            Self::Sticker(sticker) => Some((Favorite::Sticker(sticker.id.clone()), "Sticker")),
            Self::Link(_) | Self::File(_) => None,
        }
    }

    // What developer mode offers of it: its kind, its id and where its picture is. A standard emoji has neither.
    fn picture(&self) -> Option<(&'static str, String, Option<String>)> {
        match self {
            Self::Emoji(emoji) => Some(("Emoji", emoji.id.clone()?, emoji.url())),
            Self::Sticker(sticker) => Some(("Sticker", sticker.id.clone(), sticker.url(STICKER))),
            Self::Link(_) | Self::File(_) => None,
        }
    }
}

// The size Discord serves a sticker's picture at.
const STICKER: u32 = 320;

/// A right-click on an attachment's name: its message's menu saves and links that one.
pub(crate) fn point_at_file(file: File) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
    move |_, _, cx| {
        let Some(app) = cx.try_global::<crate::link_preview::Opener>().and_then(|opener| opener.0.upgrade()) else { return };
        app.update(cx, |this, cx| this.point_at(Pointed::File(file.clone()), cx));
    }
}

fn file_of<'a>(message: &'a Message, on: Option<&'a Pointed>) -> Option<&'a File> {
    match (on, message.files.as_slice()) {
        (Some(Pointed::File(file)), _) | (_, [file]) => Some(file),
        _ => None,
    }
}

impl Waffle {
    // The file the menu is about: the one pointed at, or the only one.
    pub(super) fn menu_file<'a>(&'a self, message: &'a Message) -> Option<&'a File> {
        file_of(message, self.menu_under.on.as_ref())
    }

    // Heard by the emoji itself, before its row opens the menu; forgotten if the row opens none.
    pub(crate) fn point_at(&mut self, what: Pointed, cx: &mut Context<Self>) {
        if what.favorite().is_some() {
            self.load_favorites(cx);
        }
        self.menu_under.pointed = Some(what);
        let this = cx.weak_entity();
        cx.defer(move |cx| _ = this.update(cx, |this, _| this.menu_under.pointed = None));
    }

    pub(super) fn favorite_pointed(&self) -> Option<Entry> {
        let (favorite, kind) = self.menu_under.on.as_ref()?.favorite()?;
        let word = if self.is_favorite(&favorite) { "Unfavorite" } else { "Favorite" };
        Some(item(format!("{word} {kind}"), move |this, _, cx| this.toggle_favorite(favorite.clone(), cx)).icon(Glyph::Star).entry())
    }

    // Developer mode's last item: the message's id, with the emoji's own beside it when the menu is on one.
    pub(super) fn developer_entry(&self, message: &Message) -> Entry {
        let copy_id = self.action_item(MessageAction::CopyId, message).entry();
        let Some((kind, id, picture)) = self.menu_under.on.as_ref().and_then(Pointed::picture) else { return copy_id };
        let mut rows = vec![copy_id, item(format!("Copy {kind} ID"), move |this, _, cx| this.copy_text(id.clone(), cx)).icon(Glyph::Id).entry()];
        if let Some(url) = picture {
            let open = url.clone();
            rows.push(item(format!("Copy {kind} Image Link"), move |this, _, cx| this.copy_text(url.clone(), cx)).icon(Glyph::Link).entry());
            rows.push(item(format!("Open {kind} Image Link"), move |_, _, cx| crate::link_preview::open_web(&open, cx)).icon(Glyph::Open).entry());
        }
        submenu("Message Details", rows).icon(Glyph::Id).entry()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_menu_is_about_the_file_pointed_at_or_the_only_one() {
        let file = |name: &str| File { name: name.into(), ..Default::default() };
        let mut message = Message { files: vec![file("a.pdf"), file("b.pdf")], ..Default::default() };
        assert!(file_of(&message, None).is_none());
        let on = Pointed::File(file("b.pdf"));
        assert_eq!(file_of(&message, Some(&on)).map(|f| f.name.as_str()), Some("b.pdf"));
        message.files.pop();
        assert_eq!(file_of(&message, None).map(|f| f.name.as_str()), Some("a.pdf"));
    }

    #[test]
    fn a_standard_emoji_has_no_id_to_copy() {
        let custom = Emoji { id: Some("9".into()), name: "waffle".into(), animated: false };
        assert_eq!(Pointed::Emoji(custom).picture().map(|(_, id, _)| id).as_deref(), Some("9"));
        assert!(Pointed::Emoji(Emoji::unicode("🧇")).picture().is_none());
        assert!(Pointed::Link("https://a.example".into()).favorite().is_none());
    }
}
