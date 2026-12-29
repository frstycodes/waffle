// The Cloud storage page: the storages files over the upload limit go to, how much room they have, and what's in them.
use std::path::Path;

use gpui_kit::{AnyElement, ClickEvent, ClipboardItem, Context, Div, Entity, FontWeight, Hsla, InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent, ParentElement, SharedString, Stateful, StatefulInteractiveElement as _, Styled, Window, div, px};

use super::Section;
use crate::{
    Waffle,
    attachments::FileKind,
    cloud::{
        Cloud, Kept, Provider,
        kept::{Sent, now, room},
        logo::logo,
        pick::For,
        rclone::Why,
        setup,
    },
    emphasis::emphasised,
    menu::{Entry, item},
    palette,
    ui::{Share, ShareBar, prelude::*},
};

const GROUP: &str = "Files over your upload limit";
// Told apart from each other on both surfaces; more accounts start over.
const TONES: [u32; 5] = [0x0ebc5f, 0xf2a90c, 0x1c91ff, 0x7a7cf5, 0x19c4d6];
const LOGO: f32 = 28.;
const ACCOUNT_ROW: f32 = 52.;
// Where a row's second column starts, past the service's logo.
const ACCOUNTS_INSET: f32 = 54.;
// Centres the logo on the first account's row, under the group's 8px.
const LOGO_TOP: f32 = 8. + (ACCOUNT_ROW - LOGO) / 2.;
const SWATCH: f32 = 10.;
const SWATCH_CORNER: f32 = 3.;
const SELECT_WIDTH: f32 = 260.;
// Files shown before "Show all", and how many more each press adds.
const FILES_SHOWN: usize = 4;
const FILES_MORE: usize = 50;

// The storage under the pointer, and how many files are shown.
type Lit = Entity<Option<SharedString>>;
type Shown = Entity<usize>;

impl Waffle {
    pub(super) fn cloud_page(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<Section> {
        let Some(cloud) = self.cloud() else { return vec![Section::keyed(GROUP, services(cx))] };
        let lit = window.use_keyed_state("cloud-lit", cx, |_, _| None);
        let shown = window.use_keyed_state("cloud-files-shown", cx, |_, _| FILES_SHOWN);
        let mut sections = vec![Section::keyed(GROUP, space(cloud, &lit, cx)), Section::new(sending(cloud, window, cx))];
        if cloud.listed().next().is_some() {
            sections.push(Section::new(files(cloud, &shown, cx)));
        }
        sections
    }
}

fn button(id: impl Into<gpui_kit::ElementId>, label: &'static str) -> ui::Button {
    ui::Button::new(id).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).child(label)
}

// Nothing linked: each service, what it gives, and its way in.
fn services(cx: &mut Context<Waffle>) -> Div {
    let mut card = ui::Card::new(cx);
    for (i, provider) in Provider::ALL.into_iter().enumerate() {
        let id = format!("cloud-service-{provider:?}");
        let link = button(SharedString::from(format!("{id}-link")), "Link").on_click(cx.listener(move |this, _, window, cx| this.link_cloud(provider, window, cx)));
        card = card.child(ui::Item::setting(id, i > 0, cx).child(logo(provider, px(LOGO))).child(setup::service_text(provider, cx)).child(link));
    }
    let caption = "Files too big for Discord go to your own storage, and the message carries a link. Link as many as you like, also several of the same kind.";
    ui::settings_group(GROUP, cx).child(card).child(ui::settings_caption(caption, cx))
}

// A group whose heading carries something at its end.
fn group(title: &'static str, count: Option<String>, action: Option<AnyElement>, cx: &mut Context<Waffle>) -> Div {
    let count = count.map(|count| div().flex_none().text_size(ui::TEXT_DETAIL).text_color(palette::muted(cx)).font_features(ui::tabular()).child(count));
    let title = ui::row().items_baseline().flex_1().gap_2().child(div().flex_none().font_weight(FontWeight::MEDIUM).text_color(palette::strong(cx)).child(title)).children(count);
    ui::col().gap_2().child(ui::row().px_1().gap_3().child(title).children(action))
}

fn tone(at: usize) -> Hsla {
    palette::data_color(TONES[at % TONES.len()])
}

fn space(cloud: &Cloud, lit: &Lit, cx: &mut Context<Waffle>) -> Div {
    let now = now();
    let link = button("cloud-link-another", "Link another").on_click(cx.listener(|this, _, window, cx| this.open_cloud_setup(Vec::new(), window, cx)));
    let free: u64 = cloud.storages.iter().filter(|s| s.trouble(now).is_none()).filter_map(|s| s.space).map(|s| s.free).sum();
    let sized: Vec<(usize, &Kept, crate::cloud::kept::Space)> = cloud.storages.iter().enumerate().filter_map(|(i, s)| Some((i, s, s.space.filter(|s| s.total > 0)?))).collect();
    let line = div().text_color(palette::muted(cx)).font_features(ui::tabular()).child(emphasised(&about(cloud, now), palette::strong(cx)));
    let mut hero = ui::col().px_5().pt_5().pb_4().gap_1();
    if sized.is_empty() {
        hero = hero.child(line);
    } else {
        let figure = div().text_size(ui::TEXT_FIGURE).line_height(ui::LINE_FIGURE).font_weight(FontWeight::BOLD).text_color(palette::strong(cx)).font_features(ui::tabular()).child(format!("{} free", room(free)));
        let shares = sized.iter().map(|(i, kept, space)| {
            let used = space.total.saturating_sub(space.free);
            let ours = cloud.waffle_files(&kept.id).1.min(used);
            let of = |bytes: u64| (bytes as f64 / space.total as f64) as f32;
            Share { id: kept.id.clone().into(), size: space.total as f32, main: of(ours), other: of(used - ours), ink: tone(*i), off: kept.trouble(now).is_some() }
        });
        let hover = lit.clone();
        let bar = ShareBar::new(shares.collect()).lit(lit.read(cx).clone().filter(|id| sized.iter().any(|(_, kept, _)| *kept.id == **id))).on_hover(move |id, on, _, cx| light(&hover, id, on, cx));
        let swatch = |(ink, label): (Hsla, &'static str)| ui::row().gap_1p5().child(div().flex_none().size(px(SWATCH)).rounded(px(SWATCH_CORNER)).bg(ink)).child(label);
        let legend = ui::row().flex_wrap().gap_x_4().gap_y_1().text_size(ui::TEXT_XS).line_height(ui::LINE_XS).text_color(palette::muted(cx)).children(ShareBar::shades(palette::strong(cx)).into_iter().zip(["From Waffle", "Everything else", "Free"]).map(swatch));
        hero = hero.child(figure).child(line).child(ui::col().pt_4().gap_3().child(bar).child(legend));
    }
    let mut card = ui::Card::new(cx).pb_2().child(hero);
    for provider in Provider::ALL {
        let mine: Vec<Stateful<Div>> = cloud.storages.iter().enumerate().filter(|(_, s)| s.provider() == provider).map(|(i, kept)| account(cloud, kept, tone(i), lit, now, cx)).collect();
        if mine.is_empty() {
            continue;
        }
        let mark = div().absolute().left_5().top(px(LOGO_TOP)).child(logo(provider, px(LOGO)));
        let rule = div().px_5().child(ui::Separator::new());
        card = card.child(ui::col().child(rule).child(ui::col().relative().py_2().pl(px(ACCOUNTS_INSET)).pr_2().child(mark).children(mine)));
    }
    group("Your space", None, Some(link.into_any_element()), cx).child(card)
}

fn light(lit: &Lit, id: &SharedString, on: bool, cx: &mut gpui_kit::App) {
    let next = on.then(|| id.clone());
    // Leaving one row can arrive after entering the next.
    if *lit.read(cx) != next && (on || lit.read(cx).as_ref() == Some(id)) {
        lit.update(cx, |lit, cx| {
            *lit = next;
            cx.notify();
        });
    }
}

// What the free space means for the next file, its figure in bold.
fn about(cloud: &Cloud, now: i64) -> Vec<(String, bool)> {
    let mut line: Vec<(String, bool)> = Vec::new();
    let plain = |text: &str| (text.to_owned(), false);
    let ready = |kept: &&Kept| kept.trouble(now).is_none();
    let down = cloud.storages.iter().filter(|s| !ready(s)).count();
    let single = cloud.storages.len() == 1;
    match down {
        0 => {}
        _ if single => line.push(plain("It can't take files right now. ")),
        1 => line.push(plain("1 of your storages can't take files right now. ")),
        n => line.push((format!("{n} of your storages can't take files right now. "), false)),
    }
    let chosen = cloud.chosen(&Default::default()).filter(|_| !single);
    let free = |kept: &Kept| kept.space.map_or(0, |space| space.free);
    let has_bucket = cloud.storages.iter().any(|s| s.provider() == Provider::S3 && ready(&s));
    let open: Vec<u64> = cloud.storages.iter().filter(ready).filter(|s| s.space.is_some()).map(free).collect();
    let biggest = open.iter().copied().max().unwrap_or(0);
    match (cloud.storages.first().filter(|_| single), chosen) {
        (Some(only), _) => match only.space {
            Some(space) => line.push((format!("Of {} on {}.", room(space.total), only.provider().label()), false)),
            None if only.provider() == Provider::S3 => line.push(plain("Big files go to your bucket, and Waffle can't see how much room it has.")),
            None => line.push((format!("Big files go to {}.", only.provider().label()), false)),
        },
        (None, Some(chosen)) if !ready(&chosen) => line.push(plain("That includes the one you chose.")),
        (None, Some(chosen)) if chosen.space.is_none() => line.push(plain("Big files go to the one you chose, and Waffle can't see how much room it has.")),
        (None, Some(chosen)) => line.extend([plain("The biggest file you can send to the one you chose is "), (room(free(chosen)), true), plain(".")]),
        (None, None) if biggest > 0 && open.len() > 1 => line.extend([plain("The biggest file you can send is "), (room(biggest), true), plain(if has_bucket { ", or more to a bucket." } else { "." })]),
        (None, None) if has_bucket => line.push(plain("A bucket can take more.")),
        (None, None) => {}
    }
    line
}

fn trouble_line(kept: &Kept, why: Why) -> String {
    let company = kept.provider().company();
    match why {
        Why::Busy => format!("{company} is too busy right now"),
        Why::Full => "Full".into(),
        Why::SignedOut => format!("Signed out by {company}"),
        Why::Unreachable => "Can't be reached right now".into(),
        Why::Refused if kept.provider() == Provider::S3 => "The bucket refused your keys".into(),
        Why::Refused | Why::Missing | Why::Other => "Didn't take the last file".into(),
    }
}

fn account(cloud: &Cloud, kept: &Kept, ink: Hsla, lit: &Lit, now: i64, cx: &mut Context<Waffle>) -> Stateful<Div> {
    let id = SharedString::from(kept.id.clone());
    let bucket = kept.provider() == Provider::S3;
    let (count, ours) = cloud.waffle_files(&kept.id);
    let trouble = kept.trouble(now);
    let small = |ink| div().text_size(ui::TEXT_DETAIL).line_height(ui::LINE_DETAIL).text_color(ink);
    let under = match (trouble, &kept.linked) {
        (Some(trouble), _) => small(palette::warning_ink(cx)).id(SharedString::from(format!("cloud-trouble-{id}"))).tooltip(ui::Tooltip::text(trouble.said.clone())).child(ui::line(trouble_line(kept, trouble.why))).into_any_element(),
        (None, crate::cloud::Linked::S3(bucket)) => small(palette::muted(cx)).child(ui::line(if bucket.public.is_some() { "Links last until you delete the file" } else { "Links last 7 days" })).into_any_element(),
        (None, _) if count == 0 => small(palette::muted(cx)).child(ui::line("No files from Waffle yet")).into_any_element(),
        (None, _) => small(palette::muted(cx)).child(ui::line(format!("{count} {} from Waffle, {}", if count == 1 { "file" } else { "files" }, room(ours)))).into_any_element(),
    };
    let fix = match trouble.map(|t| t.why) {
        Some(Why::SignedOut) => Some("Sign in again"),
        Some(Why::Refused) if bucket => Some("Edit keys"),
        _ => None,
    };
    let figure = |bold: String, rest: String| {
        let text = emphasised(&[(bold, true), (rest, false)], palette::strong(cx));
        small(palette::muted(cx)).flex_none().font_features(ui::tabular()).child(text).into_any_element()
    };
    let end = match (fix, kept.space) {
        (Some(fix), _) => {
            let again = kept.id.clone();
            Some(button(SharedString::from(format!("cloud-fix-{id}")), fix).on_click(cx.listener(move |this, _, window, cx| this.relink_cloud(&again, window, cx))).into_any_element())
        }
        (None, Some(space)) => Some(figure(room(space.free), format!(" free of {}", room(space.total)))),
        (None, None) if ours > 0 => Some(figure(room(ours), " from Waffle".into())),
        (None, None) => None,
    };
    let dot = div().flex_none().size_2().rounded_full();
    let dot = if kept.space.is_some() { dot.bg(ink) } else { dot.border_1().border_color(palette::faint(cx)) };
    let first = ui::row().gap_3().child(dot).child(ui::truncating(SharedString::from(format!("cloud-name-{id}")), kept.title().to_owned()).text_color(palette::strong(cx)));
    let who = ui::col().flex_1().child(first).child(div().min_w_0().pl_5().child(under));
    let hover = lit.clone();
    let several = cloud.storages.len() > 1;
    let always = cloud.always.as_deref() == Some(kept.id.as_str());
    let entries = move |id: &SharedString| account_menu(id.to_string(), bucket, several, always);
    dots_row(SharedString::from(format!("cloud-account-{id}")), who, end, { let id = id.clone(); move || entries(&id) }, cx).min_h(px(ACCOUNT_ROW)).on_hover(move |on, _, cx| light(&hover, &id, *on, cx))
}

fn account_menu(id: String, bucket: bool, several: bool, always: bool) -> Vec<Entry> {
    let (folder, choose, unlink) = (id.clone(), id.clone(), id);
    let mut entries = vec![if bucket {
        item("Edit keys and address", move |this, window, cx| this.relink_cloud(&folder, window, cx)).icon(Glyph::Pen).entry()
    } else {
        item("Open folder", move |this, _, cx| this.open_cloud_folder(&folder, cx)).icon(Glyph::Folder).entry()
    }];
    if several {
        let label = if always { "Stop always using this one" } else { "Always use this one" };
        entries.push(item(label, move |this, _, cx| this.change_my_cloud(|cloud| cloud.always = (!always).then(|| choose.clone()), cx)).icon(Glyph::Pin).entry());
    }
    entries.push(Entry::Separator);
    entries.push(item("Unlink", move |this, _, cx| this.unlink_cloud(&unlink, cx)).icon(Glyph::X).danger().entry());
    entries
}

// A row whose menu opens from its dots and from a right click.
fn dots_row(id: SharedString, who: Div, end: Option<AnyElement>, entries: impl Fn() -> Vec<Entry> + Clone + 'static, cx: &mut Context<Waffle>) -> Stateful<Div> {
    let from_dots = entries.clone();
    let dots = ui::Button::new(SharedString::from(format!("{id}-more")))
        .variant(ui::ButtonVariant::Ghost)
        .size(ui::ButtonSize::IconSm)
        .icon(Glyph::MoreVertical)
        .tooltip_text("More")
        .on_press(cx.listener(move |this, e: &ClickEvent, _, cx| this.open_menu(e.position(), from_dots(), cx)));
    let hover = palette::hover(cx);
    // lint-allow(custom-button): ui::settings_choice makes the whole row one button; here only a right click and the dots act
    ui::row()
        .id(id)
        .gap_3()
        .pl_2()
        .pr_1()
        .squircle(ui::RADIUS_MD)
        .hover(move |s| s.bg(hover))
        .child(who)
        .children(end)
        .child(dots)
        .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &MouseDownEvent, _, cx| this.open_menu(e.position, entries(), cx)))
}

fn sending(cloud: &Cloud, window: &mut Window, cx: &mut Context<Waffle>) -> Div {
    let several = cloud.storages.len() > 1;
    let mut card = ui::Card::new(cx);
    let chosen = cloud.chosen(&Default::default());
    if several {
        let (lead, name, line) = match chosen {
            Some(kept) => (logo(kept.provider(), ui::ICON_XL), kept.title().to_owned(), "Always this one, never another"),
            None => (ui::Icon::new(Glyph::Cloud).size(ui::ICON_LG).into_any_element(), "Automatic".to_owned(), "One with room, or the next if that fails"),
        };
        let choose = ui::select_led("cloud-always", Some(lead), name, false, cx).on_click(cx.listener(|this, e: &ClickEvent, _, cx| this.open_cloud_choice(e.position(), For::Every, cx)));
        card = card.child(ui::Item::setting("cloud-send-to", false, cx).child(ui::settings_text("Send big files to", Some(line), cx)).child(div().w(px(SELECT_WIDTH)).child(choose)));
    }
    let on = cloud.delete_with_message;
    let tidy = ui::settings_switch("cloud-delete-with-message", "Delete a file with its message", "Deleting the message also removes the file from your storage", on, several, window, cx)
        .on_click(cx.listener(move |this, _, _, cx| this.change_my_cloud(|cloud| cloud.delete_with_message = !on, cx)));
    let skips = chosen.is_none() && several && cloud.storages.iter().any(|s| s.trouble(now()).is_some());
    let caption = skips.then(|| ui::settings_caption("Files skip the ones in trouble and go to the rest until those are back.", cx));
    ui::settings_group("Sending", cx).child(card.child(tidy)).children(caption)
}

fn files(cloud: &Cloud, shown: &Shown, cx: &mut Context<Waffle>) -> Div {
    let total = cloud.listed().count();
    let size: u64 = cloud.listed().map(|file| file.size).sum();
    let now = now();
    let limit = *shown.read(cx);
    let mut card = ui::Card::new(cx);
    for sent in cloud.listed().rev().take(limit) {
        card = card.child(file_row(cloud, sent, now, cx));
    }
    if total > FILES_SHOWN {
        let (label, next) = match total.saturating_sub(limit) {
            0 => ("Show fewer".to_owned(), FILES_SHOWN),
            left if left <= FILES_MORE => (format!("Show all {total} files"), total),
            _ => (format!("Show {FILES_MORE} more"), limit + FILES_MORE),
        };
        let shown = shown.clone();
        let more = ui::Button::new("cloud-files-more").variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::Sm).child(label).on_click(move |_, _, cx| {
            shown.update(cx, |shown, cx| {
                *shown = next;
                cx.notify(); // lint-allow(waffle-notify): `shown` is this list's own number, not Waffle
            })
        });
        card = card.child(ui::row().px_2().py_1().child(more));
    }
    let count = format!("{total} {}, {}", if total == 1 { "file" } else { "files" }, room(size));
    group("Files you've sent", Some(count), None, cx).child(card).child(ui::settings_caption("Anyone with the link can open a file until you delete it here.", cx))
}

fn file_glyph(name: &str) -> Glyph {
    let path = Path::new(name);
    match (FileKind::of(path), path.extension().map(|end| end.to_string_lossy().to_lowercase()).as_deref()) {
        (FileKind::Video, _) => Glyph::VideoFill,
        (FileKind::Image, _) => Glyph::Image,
        (FileKind::Other, Some("mp3" | "wav" | "flac" | "m4a" | "aac" | "ogg" | "opus" | "aiff")) => Glyph::Music,
        (FileKind::Other, Some("zip" | "rar" | "7z" | "tar" | "gz" | "xz" | "zst" | "dmg" | "iso")) => Glyph::Archive,
        (FileKind::Other, _) => Glyph::File,
    }
}

fn file_row(cloud: &Cloud, sent: &Sent, now: i64, cx: &mut Context<Waffle>) -> Stateful<Div> {
    let ended = sent.ended(now);
    let ago = ui::ago((now - sent.at) * 1000);
    let line = format!("{}{}, {ago}", if ended { "Link ended, " } else { "" }, sent.place);
    let name = ui::truncating(SharedString::from(format!("cloud-file-name-{}", sent.path)), sent.name.clone()).text_color(if ended { palette::muted(cx) } else { palette::strong(cx) });
    let tile = ui::ItemMedia::icon(file_glyph(&sent.name), palette::hover(cx), palette::muted(cx)).size(px(ui::AVATAR_LG));
    let text = ui::col().flex_1().child(name).child(ui::line(line).text_size(ui::TEXT_DETAIL).line_height(ui::LINE_DETAIL).text_color(palette::muted(cx)));
    let kept = cloud.get(&sent.storage);
    let whose = kept.map(|kept| div().id(SharedString::from(format!("cloud-file-in-{}", sent.path))).tooltip(ui::Tooltip::text(format!("In {}", kept.title()))).child(logo(kept.provider(), ui::ICON_SM)));
    let end = ui::row().flex_none().gap_1p5().text_size(ui::TEXT_DETAIL).text_color(palette::muted(cx)).font_features(ui::tabular()).children(whose).child(room(sent.size));
    let file = sent.clone();
    dots_row(SharedString::from(format!("cloud-file-{}", sent.path)), ui::row().flex_1().gap_3().child(tile).child(text), Some(end.into_any_element()), move || file_menu(&file, ended), cx).min_h(px(ACCOUNT_ROW))
}

fn file_menu(sent: &Sent, ended: bool) -> Vec<Entry> {
    let (link, message, gone) = (sent.clone(), sent.clone(), sent.clone());
    let mut entries = vec![if ended {
        item("Make a new link", move |this, _, cx| this.relink_cloud_file(link.clone(), cx)).icon(Glyph::Link).entry()
    } else {
        item("Copy link", move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(link.url.clone()))).icon(Glyph::Copy).entry()
    }];
    if sent.message_id.is_some() {
        entries.push(item("Go to message", move |this, window, cx| this.go_to_cloud_message(&message, window, cx)).icon(Glyph::ArrowRight).entry());
    }
    entries.push(Entry::Separator);
    entries.push(item("Delete file", move |this, _, cx| this.ask_delete_cloud_file(gone.clone(), cx)).icon(Glyph::Trash).danger().entry());
    entries
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloud::{
        Bucket, Linked,
        kept::{Space, Trouble},
    };

    fn drive(id: &str, free: u64) -> Kept {
        Kept { id: id.into(), linked: Linked::GoogleDrive { config: id.into() }, name: Some(id.into()), space: Some(Space { total: 15 << 30, free: free << 30 }), trouble: None }
    }

    fn said(cloud: &Cloud) -> String {
        about(cloud, 0).into_iter().map(|(text, _)| text).collect()
    }

    #[test]
    fn the_line_says_what_the_next_file_may_be() {
        let bucket = Bucket { endpoint: String::new(), region: "us-east-1".into(), name: "clips".into(), access_key: "k".into(), public: None };
        let bucket = Kept { linked: Linked::S3(bucket), space: None, ..drive("s", 0) };
        let mut cloud = Cloud { storages: vec![drive("a", 9)], ..Default::default() };
        assert_eq!(said(&cloud), "Of 15 GB on Google Drive.");
        cloud.storages.push(drive("b", 4));
        assert_eq!(said(&cloud), "The biggest file you can send is 9 GB.");
        cloud.storages.push(bucket);
        assert_eq!(said(&cloud), "The biggest file you can send is 9 GB, or more to a bucket.");
        cloud.always = Some("b".into());
        assert_eq!(said(&cloud), "The biggest file you can send to the one you chose is 4 GB.");
        cloud.storages[1].trouble = Some(Trouble { why: Why::Full, said: String::new(), at: 0 });
        assert_eq!(said(&cloud), "1 of your storages can't take files right now. That includes the one you chose.");
    }

    #[test]
    fn a_file_wears_its_kind() {
        assert_eq!([file_glyph("a.mov"), file_glyph("a.flac"), file_glyph("a.png"), file_glyph("A.ZIP"), file_glyph("a")], [Glyph::VideoFill, Glyph::Music, Glyph::Image, Glyph::Archive, Glyph::File]);
    }
}
