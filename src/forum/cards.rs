// A post's card, in the list and in the gallery: its tags, title and opening message, its pictures, and a foot with the
// reaction it leads by, its replies and when it was last active, or who is typing in it.
use super::*;
use crate::{hidden::Hidden, ui::Icon};

const TYPERS_SHOWN: usize = 5;
// A gallery card's side padding, and its picture's height for its width: 16:9 in a media channel, 3:2 elsewhere.
const GALLERY_PADDING: f32 = 12.;
const MEDIA_RATIO: f32 = 9. / 16.;
const GALLERY_RATIO: f32 = 2. / 3.;
const TITLE: f32 = 16.;
const MEDIA_TITLE: f32 = 14.;

// What a card quotes of its post.
enum Excerpt {
    Said { author: String, ink: Option<gpui_kit::Hsla>, text: SharedString },
    Note(&'static str),
    // Its opening message hasn't come yet.
    Waiting,
}

impl Waffle {
    fn excerpt_of(&self, forum_id: &str, post: &Channel, cx: &Context<Self>) -> Excerpt {
        let Some(state) = self.forums.get(forum_id) else { return Excerpt::Waiting };
        let Some(first) = state.previews.get(&post.id) else {
            return if state.gone.contains(&post.id) { Excerpt::Note("Original message was deleted") } else { Excerpt::Waiting };
        };
        match self.hidden_author(&first.author.id) {
            Some(Hidden::Blocked) => return Excerpt::Note("Post contains a blocked message"),
            Some(Hidden::Ignored) => return Excerpt::Note("Post contains an ignored message"),
            None => {}
        }
        let dark = gpui_kit::component::ActiveTheme::theme(&**cx).is_dark();
        let ink = self.role_color(self.guild_id.as_ref(), &first.author.id, first.roles.as_ref(), dark, cx);
        let text = state.excerpts.get(&post.id).map(|(_, text)| text.clone()).unwrap_or_default();
        Excerpt::Said { author: self.member_name(&first.author, cx), ink, text }
    }

    // The opening message's pictures, unless its author is hidden.
    fn card_media(&self, forum_id: &str, post: &Channel) -> Vec<Tile> {
        let first = self.forums.get(forum_id).and_then(|s| s.previews.get(&post.id)).filter(|m| self.hidden_author(&m.author.id).is_none());
        first.map(|m| post_media(m, |media| self.hides_media(m, media))).unwrap_or_default()
    }

    fn card_shell(&self, page: &ForumPage, post: &Channel, cx: &mut Context<Self>) -> ui::Control {
        let (open, menu_post, guild_id) = (post.clone(), post.clone(), self.guild_id.clone().unwrap_or_default());
        ui::Card::interactive(SharedString::from(format!("post-{}", post.id)), cx)
            .toggled(page.open.as_ref() == Some(&post.id), cx)
            .on_click(cx.listener(move |this, _, window, cx| this.follow_thread_full(open.clone(), window, cx)))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &gpui_kit::MouseDownEvent, _, cx| this.open_thread_menu(menu_post.clone(), guild_id.clone(), e.position, cx)))
    }

    // A list card: pin, New and tags, the title, the opening message, then the foot, its pictures at the end.
    // lint-allow(custom-component): ui::Card is what card_shell gives it; this fills it with a post
    pub(super) fn post_card(&self, forum: &Channel, page: &ForumPage, post: &Channel, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let muted = palette::muted(cx);
        let excerpt = match self.excerpt_of(&forum.id, post, cx) {
            Excerpt::Said { author, ink, text } => {
                let name = ui::line(format!("{author}:")).flex_none().max_w(gpui_kit::relative(0.4)).font_weight(FontWeight::MEDIUM).text_color(ink.unwrap_or(palette::text(cx)));
                let said = crate::chat::excerpt(SharedString::from(format!("post-text-{}", post.id)), text, 2);
                Some(ui::row().items_start().gap_1().text_size(ui::TEXT_SM).text_color(muted).child(name).child(div().flex_1().min_w_0().child(said)))
            }
            Excerpt::Note(note) => Some(ui::row().text_size(ui::TEXT_SM).text_color(muted).italic().child(ui::line(note))),
            Excerpt::Waiting => None,
        };
        let words = ui::col()
            .flex_1()
            .gap_1p5()
            .children(self.card_tags(forum, page, post, cx))
            .child(post_title(post, &page.words, self.title_ink(&forum.id, post, cx), TITLE, cx))
            .children(excerpt)
            .child(self.post_foot(forum, page, post, cx));
        let pictures = mosaic_view(&self.card_media(&forum.id, post), THUMB, 2., cx).map(|m| m.w(px(THUMB)).flex_none());
        self.card_shell(page, post, cx).child(ui::row().w_full().items_start().gap_4().child(words).children(pictures)).into_any_element()
    }

    // A gallery card: who and when, the title, then the post's picture or its text. A media channel's leads with the
    // picture. `width` is the card's own.
    pub(super) fn gallery_card(&self, forum: &Channel, page: &ForumPage, post: &Channel, width: f32, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let muted = palette::muted(cx);
        let ratio = if page.media { MEDIA_RATIO } else { GALLERY_RATIO };
        let height = ((width - GALLERY_PADDING * 2.) * ratio).max(THUMB);
        let picture = mosaic_view(&self.card_media(&forum.id, post), height, 4., cx).map(|m| m.w_full());
        let avatar = self.forums.get(&forum.id).and_then(|s| s.previews.get(&post.id)).map(|m| m.author.avatar.clone());
        let (who, said) = match self.excerpt_of(&forum.id, post, cx) {
            Excerpt::Said { author, ink, text } => {
                let name = ui::line(author).font_weight(FontWeight::SEMIBOLD).text_color(ink.unwrap_or(palette::text(cx)));
                (avatar.map(|url| ui::row().gap_1p5().min_w_0().child(ui::Avatar::new(url, ui::AVATAR_XS)).child(name)), Some((text, false)))
            }
            Excerpt::Note(note) => (None, Some((note.into(), true))),
            Excerpt::Waiting => (None, None),
        };
        let age = post_age(post);
        let byline = ui::row().gap_1p5().text_size(ui::TEXT_XS).text_color(muted).children(who).child(div().flex_none().child(if page.media { age } else { format!("posted {age}") }));
        let text = said.filter(|(_, note)| *note || picture.is_none()).map(|(text, note)| div().text_size(ui::TEXT_SM).text_color(muted).when(note, |d| d.italic()).child(crate::chat::excerpt(SharedString::from(format!("post-text-{}", post.id)), text, 5)));
        let title = post_title(post, &page.words, self.title_ink(&forum.id, post, cx), if page.media { MEDIA_TITLE } else { TITLE }, cx);
        let tags = self.card_tags(forum, page, post, cx);
        let foot = self.post_foot(forum, page, post, cx);
        let body = ui::col().size_full().gap_2();
        let body = match page.media {
            true => body.children(picture).children(tags).child(byline).child(title).children(text),
            false => body.children(tags).child(byline).child(title).children(picture).children(text),
        };
        self.card_shell(page, post, cx).size_full().child(body.child(div().flex_1()).child(foot)).into_any_element()
    }

    // "New", the pin, the first three tags (those filtered by take the accent) and "+N" naming the rest.
    fn card_tags(&self, forum: &Channel, page: &ForumPage, post: &Channel, cx: &mut Context<Self>) -> Option<Div> {
        let meta = post.thread.as_ref()?;
        let applied: Vec<&ForumTag> = meta.applied_tags.iter().filter_map(|id| forum.props.tags.iter().find(|t| &t.id == id)).collect();
        let is_new = self.is_new_post(&forum.id, post);
        if applied.is_empty() && !meta.pinned && !is_new {
            return None;
        }
        let (shown, rest) = applied.split_at(applied.len().min(3));
        let rest_names = rest.iter().map(|t| t.name.as_str()).collect::<Vec<_>>().join(", ");
        let pin = meta.pinned.then(|| div().id(SharedString::from(format!("post-pin-{}", post.id))).text_color(palette::muted(cx)).child(Icon::new(Glyph::Pin).size(ui::ICON_SM)).tooltip(ui::Tooltip::text("Pinned")));
        let overflow = (!rest.is_empty()).then(|| {
            div().id(SharedString::from(format!("post-tags-more-{}", post.id))).child(post_tag_badge(None, format!("+{}", rest.len()), false, cx)).tooltip(move |window, cx| ui::Tooltip::new(rest_names.clone()).build(window, cx))
        });
        Some(
            ui::row()
                .flex_wrap()
                .gap_1p5()
                .children(is_new.then(|| ui::Badge::empty().child("New")))
                .children(pin)
                .children(shown.iter().map(|t| {
                    let badge = post_tag_badge(t.emoji.as_ref(), t.name.clone(), page.filter.contains(&t.id), cx);
                    div().on_mouse_down(MouseButton::Right, open_tag_menu(t, cx)).child(badge)
                }))
                .children(overflow),
        )
    }

    fn post_foot(&self, forum: &Channel, page: &ForumPage, post: &Channel, cx: &mut Context<Self>) -> Div {
        let replies = post.thread.as_ref().map_or(0, |t| t.message_count);
        let unread = self.post_unread(&forum.id, post).map(|n| div().font_weight(FontWeight::SEMIBOLD).text_color(palette::accent_ink(cx)).child(format!("({n} New)")));
        ui::row()
            .flex_wrap()
            .gap_x_2()
            .gap_y_1()
            .text_size(ui::TEXT_XS)
            .text_color(palette::faint(cx))
            .children(self.card_reaction(forum, page, post, cx))
            .child(ui::row().flex_none().gap_1().child(Icon::new(Glyph::ChatRound).size(ui::ICON_SM)).child(replies.to_string()).children(unread))
            .child(self.card_typing(post, cx).unwrap_or_else(|| ui::row().flex_none().gap_2().child("\u{2022}").child(post_time(post, page.view.by_creation)).into_any_element()))
    }

    // The reaction the post leads by, or the forum's default at none: a click adds or takes back yours.
    fn card_reaction(&self, forum: &Channel, page: &ForumPage, post: &Channel, cx: &mut Context<Self>) -> Option<AnyElement> {
        let first = self.forums.get(&forum.id)?.previews.get(&post.id)?;
        let (emoji, reaction) = top_reaction(first, forum)?;
        let mine = reaction.as_ref().is_some_and(|r| r.me);
        let (message, clicked) = (first.clone(), emoji.clone());
        let chip = ui::Toggle::new(SharedString::from(format!("post-reaction-{}", post.id)))
            .size(ui::ToggleSize::Sm)
            .pressed(mine)
            .disabled(!page.can_react && !mine)
            .lead(emoji_face(&emoji, 14.))
            .child(reaction.as_ref().map_or(0, |r| r.count).to_string())
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.toggle_reaction(&message, clicked.clone(), cx);
            }));
        let Some(reaction) = reaction else { return Some(chip.tooltip(ui::Tooltip::text("Add Reaction")).into_any_element()) };
        let card = crate::reactions::ReactorsCard::new(cx.weak_entity(), first, &reaction);
        let post_id = post.id.clone();
        let chip = chip
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                if *hovered {
                    this.load_reactors(&post_id, &post_id, &emoji, cx);
                }
            }))
            .hoverable_tooltip(move |_, cx| cx.new(|_| card.clone()).into());
        Some(chip.into_any_element())
    }

    // Up to five people typing in the post, in place of its time.
    fn card_typing(&self, post: &Channel, cx: &Context<Self>) -> Option<AnyElement> {
        let typers = self.typers_in(&post.id);
        if typers.is_empty() {
            return None;
        }
        let members = self.guild_id.as_ref().and_then(|g| self.members.read(cx).by_guild.get(g));
        let faces = typers.iter().take(TYPERS_SHOWN).map(|t| members.and_then(|m| m.get(&t.user_id)).map_or_else(|| crate::discord::avatar_url(&t.user_id, None), |u| u.avatar.clone()));
        let faces = ui::AvatarGroup::new(faces, ui::AVATAR_XS, palette::surface(Level::Raised, cx));
        Some(ui::row().flex_none().gap_1p5().child(faces).child(ui::Spinner::new(SharedString::from(format!("post-typing-{}", post.id)), palette::accent_ink(cx), 10.)).into_any_element())
    }
}
