// The server's profile as others will see it, drawn from what's being edited.
use gpui_kit::{AnyElement, Context, FontWeight, ImageSource, IntoElement, ObjectFit, ParentElement, Styled, StyledImage as _, div, img, px};

use super::public_profile::{Banner, PublicProfile, Trait};
use crate::{
    Waffle,
    channel_settings::Load,
    discord::Status,
    link_preview::{established, grouped},
    palette,
    ui::{self, Squircle as _},
};

const WIDTH: f32 = 320.;
const BANNER: f32 = 96.;
const TILE: f32 = 64.;
const TRAIT_EMOJI: f32 = 14.;

impl Waffle {
    pub(super) fn ss_profile_card(&self, profile: &PublicProfile, cx: &mut Context<Self>) -> Option<AnyElement> {
        let view = self.server_settings.as_ref()?;
        let guild = self.guilds.iter().find(|g| g.id == view.guild_id)?; // lint-allow(render-scan): one lookup by id while the settings window is open, over 200 servers at most
        let draft = &view.draft;
        let icon = match (&draft.icon, &view.icon_picked) {
            (Some(data), Some(picked)) if data.starts_with("data:") => {
                let source: ImageSource = picked.clone().into();
                img(source).size(px(TILE)).squircle(ui::RADIUS_LG).object_fit(ObjectFit::Cover).into_any_element()
            }
            (Some(_), _) => ui::server_tile(guild.icon.as_deref(), &draft.name, TILE, cx),
            (None, _) => ui::server_tile(None, &draft.name, TILE, cx),
        };
        let count = |n: u64, one: &'static str, many: &'static str, dot: gpui_kit::Hsla| (n > 0).then(|| ui::row().flex_none().gap_1p5().child(div().size_2().rounded_full().bg(dot)).child(format!("{} {}", grouped(n), if n == 1 { one } else { many })));
        let (members, online) = match &view.info {
            Load::Ready(info) => (info.members, info.online),
            _ => (0, 0),
        };
        let counts = ui::row()
            .flex_wrap()
            .gap_x_3()
            .text_size(ui::TEXT_XS)
            .text_color(palette::muted(cx))
            .children(count(online, "Online", "Online", palette::status_in(Status::Online, cx)))
            .children(count(members, "Member", "Members", palette::faint(cx)))
            .children(established(&view.guild_id));
        let face = |t: &Trait| {
            let emoji = t.emoji.as_ref().map(|e| crate::menu::emoji_face(e, TRAIT_EMOJI));
            ui::Badge::empty().variant(ui::BadgeVariant::Secondary).child(ui::row().gap_1().children(emoji).child(ui::line(t.label.clone())))
        };
        let traits = (!profile.traits.is_empty()).then(|| ui::row().flex_wrap().gap_1().children(profile.traits.iter().map(face)));
        let about = draft.description.clone().filter(|d| !d.trim().is_empty()).map(|d| div().w_full().whitespace_normal().text_size(ui::TEXT_SM).line_height(ui::LINE_SM).text_color(palette::text(cx)).child(d));
        let banner = profile.color.map_or_else(|| palette::selected(cx), palette::data_color);
        let picture = profile.banner.as_ref().map(|banner| {
            let source: ImageSource = match banner {
                Banner::Saved(hash) => format!("https://cdn.discordapp.com/discovery-splashes/{}/{hash}.jpg?size=640", view.guild_id).into(),
                Banner::New { shown, .. } => shown.clone().into(),
            };
            img(source).absolute().size_full().object_fit(ObjectFit::Cover)
        });
        let page = palette::surface(palette::Level::Group, cx);
        // lint-allow(custom-mark): ui::badged marks a face's corner; this is the server's own tile straddling the banner's lower edge
        let top = div().relative().h(px(BANNER)).flex_none().bg(banner).children(picture).child(div().absolute().left_4().bottom(-px(TILE / 2.)).p_1().squircle(ui::RADIUS_XL).bg(page).child(icon));
        let name = ui::line(draft.name.clone()).text_size(ui::TEXT_LG).font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx));
        let words = ui::col().px_4().pt_10().pb_4().gap_3().child(ui::col().gap_1().child(name).child(counts)).children(about).children(self.games_strip(&profile.games, cx)).children(traits);
        let card = ui::Card::new(cx).p_0().gap_0().w(px(WIDTH)).max_w_full().overflow_hidden().child(top).child(words);
        Some(ui::settings_group("Preview", cx).child(card).into_any_element())
    }
}
