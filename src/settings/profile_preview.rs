// The Profiles page's preview: your popout built from the same pieces as the real one, fed the draft.
use crate::ui;

use gpui_kit::{App, Div, IntoElement, ParentElement, Styled, div, img, prelude::FluentBuilder, px};

use crate::{
    discord::{Mark, Profile, User},
    layout::decorated_avatar,
    profile::{AVATAR, Ink, WIDTH, banner, bio_view, inner_radius, name_block, themed_card},
};

// A picked file shows before it's uploaded; everything else is an address.
pub(super) enum PreviewAvatar {
    Url(String),
    File(crate::crop_dialog::Picked),
}

pub(super) fn profile_preview(user: &User, profile: &Profile, avatar: PreviewAvatar, status: Option<Mark>, cx: &App) -> Div {
    let ink = Ink::new(profile.theme, cx);
    let radius = inner_radius(ink);
    let (banner, _) = banner(profile, ink, radius, false, crate::profile::BANNER, cx);
    let face = match avatar {
        PreviewAvatar::Url(url) => decorated_avatar(&url, user.decoration.as_deref(), AVATAR, status, ink.top).into_any_element(),
        PreviewAvatar::File(picture) => img(picture).size(px(AVATAR)).flex_none().rounded_full().into_any_element(),
    };
    let header = ui::col()
        .flex_none()
        .child(banner)
        // lint-allow(raw-px, raw-margin): the avatar overlaps the banner by half its size plus its ring, offsets computed from those consts
        .child(ui::row().items_stretch().px(px(16. - ui::avatar_ring(AVATAR))).mt(px(-(AVATAR / 2. + ui::avatar_ring(AVATAR)))).mb_2().child(div().p(px(ui::avatar_ring(AVATAR))).rounded_full().bg(ink.top).child(face)));
    let body = ui::col()
        .px_4()
        .pb_4()
        .gap_3()
        .child(name_block(user, profile, ink, None, None, None))
        .when_some(profile.bio.as_ref(), |b, bio| b.child(bio_view("preview", bio, ink)));
    let (outer, inner) = themed_card(ink, f32::MAX, cx);
    outer.w(px(WIDTH)).child(inner.child(header).child(body))
}
