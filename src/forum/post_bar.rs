// Under a post's opening message: the forum's default reaction while nobody has given it, React to Post, Follow, Copy
// Link, and the way back up once the post is scrolled past its top.
use gpui_kit::{App, IntoElement, WeakEntity};

use super::*;
use crate::{EmojiTarget, ui::Icon};

// The button says Copied this long.
const COPIED_FOR: Duration = Duration::from_secs(1);

#[derive(Clone)]
pub(crate) struct PostBar {
    post: Channel,
    link: String,
    default_reaction: Option<Emoji>,
    can_react: bool,
    list: gpui_kit::ListState,
}

impl Waffle {
    /// The toolbar of `post`, when it is a forum's or media channel's.
    pub(crate) fn post_bar(&self, post: &Channel) -> Option<PostBar> {
        let forum = self.thread_parent(post).filter(|p| p.kind == ChannelKind::Forum)?;
        let list = self.list_showing(&post.id)?;
        let post = self.thread_now(&post.id).unwrap_or_else(|| post.clone());
        let link = format!("https://discord.com/channels/{}/{}", self.guild_id.as_deref()?, post.id);
        Some(PostBar { can_react: self.can_in(&forum.id, perm::ADD_REACTIONS), default_reaction: forum.props.default_reaction, link, post, list })
    }
}

impl PostBar {
    /// Drawn under `message` when it's the one that opened the post.
    pub(crate) fn under(&self, message: &Message, app: &WeakEntity<Waffle>) -> Option<PostActions> {
        (message.id == self.post.id).then(|| PostActions { bar: self.clone(), message: message.clone(), app: app.clone() })
    }
}

type Act = Rc<dyn Fn(&mut Waffle, &mut Window, &mut Context<Waffle>)>;

#[derive(IntoElement)]
pub(crate) struct PostActions {
    bar: PostBar,
    message: Message,
    app: WeakEntity<Waffle>,
}

impl gpui_kit::RenderOnce for PostActions {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { bar, message, app } = self;
        let act = |run: Act| {
            let app = app.clone();
            move |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| {
                cx.stop_propagation();
                app.update(cx, |this, cx| run(this, window, cx)).ok();
            }
        };
        let small = |id: &'static str| ui::Button::new(id).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm);
        let opening = message.clone();
        let offer = bar.default_reaction.clone().filter(|e| bar.can_react && !message.reactions.iter().any(|r| &r.emoji == e)).map(|emoji| {
            let (opening, given) = (opening.clone(), emoji.clone());
            small("post-default-reaction").child(emoji_face(&emoji, 16.)).tooltip_text("Add Reaction").on_click(act(Rc::new(move |this, _, cx| this.toggle_reaction(&opening, given.clone(), cx))))
        });
        let react = bar.can_react.then(|| {
            small("post-react").child(Icon::new(Glyph::EmojiAdd).size(ui::ICON_MD)).child("React to Post").on_click(act(Rc::new(move |this, window, cx| this.open_emoji_picker(EmojiTarget::Reaction(Box::new(opening.clone())), window, cx))))
        });
        let (id, following) = (bar.post.id.clone(), bar.post.thread.as_ref().is_some_and(|t| t.joined));
        let tip = if following { "Remove this post from your channel list and stop receiving notifications about it." } else { "Add this post to your channel list and receive notifications about it." };
        let follow = small("post-follow")
            .child(Icon::new(if following { Glyph::Checkmark } else { Glyph::Bell }).size(ui::ICON_MD))
            .child(if following { "Following" } else { "Follow" })
            .toggled(following)
            .tooltip_text(tip)
            .on_click(act(Rc::new(move |this, _, cx| this.set_thread_joined(&id, !following, cx))));
        let copied = window.use_keyed_state(SharedString::from(format!("post-copied-{}", bar.post.id)), cx, |_, _| 0usize);
        let shown = *copied.read(cx) > 0;
        let link = bar.link.clone();
        let copy = small("post-copy-link").child(Icon::new(if shown { Glyph::Checkmark } else { Glyph::Link }).size(ui::ICON_MD)).child(if shown { "Copied" } else { "Copy Link" }).on_click(move |_, _, cx| {
            cx.stop_propagation();
            cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(link.clone()));
            copied.update(cx, |times, cx| {
                *times += 1;
                let now = *times;
                cx.notify(); // lint-allow(global-notify): notifies the button's own state, not Waffle
                cx.spawn(async move |state, cx| {
                    cx.background_executor().timer(COPIED_FOR).await;
                    state
                        .update(cx, |times, cx| {
                            if *times == now {
                                *times = 0;
                                cx.notify(); // lint-allow(global-notify): notifies the button's own state, not Waffle
                            }
                        })
                        .ok();
                })
                .detach(); // lint-allow(detached-task): ends after its one-second wait
            });
        });
        let top = bar.list.logical_scroll_top();
        let scrolled = top.item_ix > 0 || top.offset_in_item > gpui_kit::Pixels::ZERO;
        let list = bar.list.clone();
        let jump = scrolled.then(|| {
            small("post-jump-top").child(Icon::new(Glyph::ArrowUp).size(ui::ICON_MD)).child("Jump To Top").on_click(act(Rc::new(move |this, _, cx| {
                list.scroll_to(gpui_kit::ListOffset { item_ix: 0, offset_in_item: gpui_kit::Pixels::ZERO });
                this.redraw(Column::Main, cx);
                this.redraw(Column::Panel, cx);
            })))
        });
        ui::row().flex_wrap().pt_2().gap_1p5().children(offer).children(react).child(follow).child(copy).children(jump)
    }
}
