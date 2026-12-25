use super::*;

// Role colors: the name's ink and the dot after it, as each style shows someone's role colour.
pub(crate) fn role_marks(style: RoleStyle, color: Option<Hsla>) -> (Option<Hsla>, Option<Hsla>) {
    match style {
        RoleStyle::InNames => (color, None),
        RoleStyle::NextToNames => (None, color),
        RoleStyle::Hidden => (None, None),
    }
}

// Not verified: Discord's dot size; 10px as in design/explore-settings.html. A gradient role's dot runs from its
// first colour to its last.
pub(crate) fn role_dot(stops: &[Hsla]) -> Div {
    let (first, last) = (stops.first().copied().unwrap_or_default(), stops.last().copied().unwrap_or_default());
    div().size_2p5().flex_none().rounded_full().bg(linear_gradient(135., linear_color_stop(first, 0.), linear_color_stop(last, 1.)))
}

// How long a gradient name's colours take to run through it once.
const SHEEN: Duration = Duration::from_secs(3);

// A name in its gradient role's colours, stepped per character (gpui text has no gradient fill). `shift` (0..1)
// moves the colours along, out and back.
fn gradient_runs(name: &str, stops: &[Hsla], shift: f32) -> Vec<(std::ops::Range<usize>, HighlightStyle)> {
    let count = name.chars().count().max(1) as f32;
    name.char_indices()
        .enumerate()
        .map(|(i, (at, ch))| {
            let along = (((i as f32 + 0.5) / count / 2. + shift).fract()) * 2.;
            let ink = along_stops(stops, if along > 1. { 2. - along } else { along });
            (at..at + ch.len_utf8(), HighlightStyle { color: Some(ink), ..Default::default() })
        })
        .collect()
}

// The gradient runs through the name while `moving` (its row is hovered), in a view of its own.
pub(crate) fn gradient_name(id: SharedString, name: SharedString, stops: Rc<[Hsla]>, moving: bool, cx: &App) -> AnyElement {
    if !moving || cx.reduce_motion() {
        return StyledText::new(name.clone()).with_highlights(gradient_runs(&name, &stops, 0.)).into_any_element();
    }
    let cover = gpui_kit::StyleRefinement::default().absolute().inset_0();
    let sheen = ui::Looping::new(id, cover, SHEEN, (name.clone(), stops), |(name, stops), t| {
        div().whitespace_nowrap().child(StyledText::new(name.clone()).with_highlights(gradient_runs(name, stops, t))).into_any_element()
    });
    div().relative().child(div().opacity(0.).child(name)).child(sheen).into_any_element()
}

// The highest of `roles` that has an icon.
pub(crate) fn role_mark(guild: &crate::discord::Guild, roles: &[String]) -> Option<RoleMark> {
    let icon = |r: &crate::discord::Role| r.icon.clone().map(RoleIcon::Picture).or_else(|| r.unicode_emoji.clone().map(RoleIcon::Emoji));
    let role = guild.roles.iter().filter(|r| roles.contains(&r.id) && icon(r).is_some()).max_by_key(|r| r.position)?;
    Some(RoleMark { id: role.id.clone(), name: role.name.clone(), icon: icon(role)? })
}

// A role's icon beside a name: which role on hover, its card on a click.
pub(crate) fn role_badge(key: &str, role: &RoleMark, this: WeakEntity<Waffle>) -> ui::Pressable {
    let id = role.id.clone();
    let face = div().id(SharedString::from(format!("role-icon-{key}"))).flex_none().self_center().cursor_pointer().tooltip(ui::Tooltip::text(role.name.clone()));
    ui::pressable(face, 0.97).child(super::author::role_face(role.icon.clone())).on_click(move |event, _, cx| {
        cx.stop_propagation();
        _ = this.update(cx, |this, cx| this.open_role_popout(Some(id.clone()), event.position(), cx));
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(h: f32) -> Hsla {
        gpui_kit::hsla(h, 1., 0.5, 1.) // lint-allow(raw-color): a test hue, never drawn
    }

    #[test]
    fn a_gradient_runs_from_its_first_colour_to_its_last_and_back() {
        let (red, green) = (at(0.), at(0.33));
        let ink = |shift| gradient_runs("aé日z", &[red, green], shift).into_iter().map(|(range, style)| (range, style.color.unwrap())).collect::<Vec<_>>();
        let rest = ink(0.);
        assert_eq!(rest.iter().map(|(range, _)| range.clone()).collect::<Vec<_>>(), [0..1, 1..3, 3..6, 6..7]);
        assert_eq!(rest[0].1, along_stops(&[red, green], 0.125));
        assert_eq!(rest[3].1, along_stops(&[red, green], 0.875));
        let halfway = ink(0.5);
        assert!((halfway[0].1.h - rest[3].1.h).abs() < 0.01, "half a turn on, the colours read backwards");
    }

    #[test]
    fn the_highest_role_with_an_icon_marks_its_holder() {
        let role = |id: &str, position, emoji: Option<&str>| crate::discord::Role { id: id.into(), name: id.into(), color: 0, position, permissions: 0, managed: false, mentionable: false, icon: None, linked: false, second_color: None, third_color: None, unicode_emoji: emoji.map(str::to_owned), subscription: None };
        let guild = crate::discord::Guild { roles: vec![role("a", 1, Some("🍯")), role("b", 2, Some("🧇")), role("c", 3, None)], ..Default::default() };
        let held = |ids: &[&str]| role_mark(&guild, &ids.iter().map(|i| (*i).to_owned()).collect::<Vec<_>>()).map(|r| r.id);
        assert_eq!(held(&["a", "b", "c"]).as_deref(), Some("b"));
        assert_eq!(held(&["c"]), None);
    }
}
