// The full profile, Discord's large dialog: the profile card on the left (banner, avatar, name, actions, bio,
// dates, roles, connections and your note), and on the right Activity, Mutual Friends and Mutual Servers tabs.
use gpui_kit::{
    AnyElement, Context, Div, SharedString, Window,
    div, px, uniform_list,
};

use super::*;
use crate::ui::Icon;
use crate::{
    mascot::Mood,
    ui::{RADIUS_LG, RowHeight},
};

// Discord's `user-profile-modal-v2` sizes: at most 962 by 800, 48px clear of the window on every side, and
// never shorter than 550 while the window allows it.
const MODAL_WIDTH: f32 = 962.;
const MODAL_HEIGHT: f32 = 800.;
const MODAL_MIN_HEIGHT: f32 = 550.;
const MODAL_CLEARANCE: f32 = 48.;
// The card column: 45.5% of the window less 43.68px (48 × 0.91), between 300 and 400.
const CARD_SHARE: f32 = 0.455;
const CARD_OFFSET: f32 = 43.68;
const CARD_MIN: f32 = 300.;
const CARD_MAX: f32 = 400.;
// The dialog's padding and the gutter between card and tabs; the card's own padding.
const PADDING: f32 = 32.;
const AVATAR_FULL: f32 = 120.;
// The status bubble's offsets inside the card: past the avatar, and up into the banner's foot.
const BUBBLE_FROM_AVATAR: f32 = 20.;
const BUBBLE_RISE: f32 = 8.;
// The banner picture behind the whole dialog, faded out by this depth.
const BACKDROP_DEPTH: f32 = 280.;
// A row in the mutual lists, and the face or tile it leads with.
const MUTUAL_ROW: f32 = 60.;
const MUTUAL_FACE_FULL: f32 = 40.;

// A mutual friend: who, their mark and their status.
type Mutual = (User, Option<crate::discord::Mark>, Option<(Option<crate::discord::Emoji>, String)>);

impl Waffle {
    pub(super) fn full_profile_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.start_wanted_note(window, cx);
        if self.profile_card.as_ref().zip(self.me.as_ref()).is_some_and(|(card, me)| card.full.is_some() && card.user.id == me.id) {
            self.edit_profile_in_place(window, cx);
        }
        let card = self.profile_card.as_ref()?;
        let tab = card.full?;
        let (hovered, on_hover) = ui::hover_state(SharedString::from(format!("full-profile-hover-{}", card.user.id)), window, cx);
        let profile = card.profile.clone().unwrap_or_default();
        let ink = Ink::new(profile.theme, cx);
        if card.gated {
            let gate = self.profile_gate(card, Ink::new(None, cx), cx);
            let backdrop = crate::overlays::backdrop("full-profile-backdrop", cx).child(crate::layout::title_drag_band());
            return Some(ui::Dialog::modal(backdrop, ui::Dialog::new("full-profile-gate", CARD_MAX, gate, window, cx), cx).into_any_element());
        }
        let viewport = window.viewport_size();
        let (vw, vh) = (f32::from(viewport.width), f32::from(viewport.height));
        let width = (vw - 2. * MODAL_CLEARANCE).min(MODAL_WIDTH);
        let height = (vh - 2. * MODAL_CLEARANCE).min(MODAL_HEIGHT).max(MODAL_MIN_HEIGHT.min(vh - 2. * ui::SURFACE_INSET));
        let card_width = (CARD_SHARE * vw - CARD_OFFSET).clamp(CARD_MIN, CARD_MAX);
        let dressing = self.dressing(card, super::Surface::Full, card_width, hovered, window, cx);
        let left = self.full_card(card, &profile, hovered, ink, cx).w(px(card_width)).flex_none().relative().children(dressing.effect);
        let left = ui::col().relative().flex_none().w(px(card_width)).children(dressing.back).child(left.flex_1()).children(dressing.front);
        let right = self.full_tabs(card, &profile, tab, ink, window, cx);
        let fill = match ink.border {
            Some(_) => ink.wash(),
            None => palette::surface(palette::Level::Page, cx).into(),
        };
        let backdrop_art = profile.banner.clone().map(|url| {
            let fade = palette::surface(palette::Level::Page, cx);
            ui::edge(div(), ui::top(ui::RADIUS_XL))
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .h(px(BACKDROP_DEPTH))
                .overflow_hidden()
                .child(gpui_kit::img(url).w_full().h(px(BACKDROP_DEPTH)).object_fit(gpui_kit::ObjectFit::Cover).opacity(0.3))
                .child(div().absolute().inset_0().bg(gpui_kit::linear_gradient(180., gpui_kit::linear_color_stop(fade.opacity(0.4), 0.), gpui_kit::linear_color_stop(fade, 1.))))
        });
        let close = ui::Button::close("full-profile-close").on_click(cx.listener(|this, _, _, cx| {
            this.dismiss_overlay(cx);
        }));
        let inner = div()
            .id("full-profile")
            .relative()
            .size_full()
            .squircle(ui::RADIUS_XL)
            .bg(fill)
            .on_hover(on_hover)
            .children((ink.border.is_none()).then_some(backdrop_art).flatten())
            .child(ui::row().relative().items_stretch().size_full().pt(px(PADDING)).pl(px(PADDING)).child(left).child(right))
            .child(ui::row().absolute().top_2().right_2().gap_2().child(close))
            .children(card.edit.is_some().then(|| self.profiles_bar(cx)).flatten());
        let body = inner;
        let avatar = card.avatar_full.then(|| avatar_viewer(&card.user, window, cx));
        let pop = self.card_popover(card, window, cx);
        let backdrop = crate::overlays::backdrop("full-profile-backdrop", cx).child(crate::layout::title_drag_band());
        // Unclipped, so a frame's top reaches past the dialog's edge, as Discord's does.
        let dialog = ui::Dialog::fixed("full-profile-dialog", width, height, body, cx);
        Some(div().absolute().inset_0().child(ui::Dialog::modal(backdrop, dialog, cx)).children(pop).children(avatar).into_any_element())
    }

    // The left card: header, then a scrolling body in Discord's order.
    fn full_card(&self, card: &ProfileCard, profile: &Profile, hovered: bool, ink: Ink, cx: &mut Context<Self>) -> Div {
        let radius = inner_radius(ink);
        let (banner, _) = banner(profile, ink, radius, self.banner_plays(false, hovered), BANNER_FULL, cx);
        let bubble = self.status_bubble_for(card, ink, cx).map(|bubble| {
            bubble.absolute().top(px(BANNER_FULL - BUBBLE_RISE)).left(px(PADDING + AVATAR_FULL + BUBBLE_FROM_AVATAR)).right_4()
        });
        let is_me = self.me.as_ref().is_some_and(|me| me.id == card.user.id);
        let (avatar_pen, banner_pen) = if is_me { self.in_place_pens(cx) } else { (None, None) };
        let banner = div().child(banner).when(banner_pen.is_some(), |b| {
            b.drag_over::<gpui_kit::ExternalPaths>(|style, _, _, _| style.opacity(0.7)).on_drop(cx.listener(|this, paths: &gpui_kit::ExternalPaths, _, cx| this.drop_profile_banner(paths, cx)))
        });
        let face = match self.in_place_face(AVATAR_FULL).filter(|_| is_me) {
            Some(face) => div().p(px(ui::avatar_ring(AVATAR_FULL))).rounded_full().bg(ink.top).child(face).into_any_element(),
            None => self.profile_face(card, AVATAR_FULL, hovered, ink, cx).into_any_element(),
        };
        let face = div().relative().child(face).children(avatar_pen.map(|pen| div().absolute().top_0().right_0().child(pen)));
        let header = ui::col()
            .relative()
            .flex_none()
            .child(banner)
            // lint-allow(raw-margin): the avatar pulls up over the banner's foot by half its size, which padding can't do.
            .child(ui::row().px(px(PADDING - ui::avatar_ring(AVATAR_FULL))).mt(px(-(AVATAR_FULL / 2. + ui::avatar_ring(AVATAR_FULL)))).child(face))
            .children(banner_pen.map(|pen| div().absolute().top_2().right_2().child(pen)))
            .children(super::card_toast(card, BANNER_FULL, cx))
            .children(bubble);
        let fields = is_me.then(|| self.in_place_fields(ink, cx)).flatten();
        let writing = fields.is_some();
        let connect = writing.then(|| self.add_connection_button());
        let names = card.names.iter().map(|n| identity_chip(&n.app_id, n.app_name.clone(), n.icon.clone(), n.username.clone(), ink).into_any_element()).collect();
        let sections = ui::col()
            .px(px(PADDING))
            .pt_1()
            .pb(px(PADDING))
            .gap_6()
            .child(fields.unwrap_or_else(|| self.clickable_name(card, profile, ink, cx)))
            .children(self.profile_pending(card, ink, cx))
            .children(self.relationship_notice(card, ink, cx))
            .children(self.private_notice(card, profile, ink))
            .children(self.full_buttons(card, profile, is_me, cx))
            .children(profile.bio.as_ref().filter(|_| !writing).map(|bio| bio_view(&card.user.id, bio, ink)))
            .children(self.member_since(card, profile, ink, cx).map(|row| full_section(if card.user.bot { "Created On" } else { "Member Since" }, row, ink)))
            .children(self.friends_since(card).map(|date| full_section("Friends Since", date, ink)))
            .children(self.roles_row(card, profile, false, ink, cx).map(|roles| full_section("Roles", roles, ink)))
            .children((!crate::streamer_mode::hides(crate::streamer_mode::Hide::Personal)).then(|| connection_list(&profile.connections, &profile.linked_apps, names, ink, cx)).flatten().map(|list| full_section("Connections", list, ink)))
            .children(connect.map(|connect| ui::row().child(connect)))
            .children(profile.app.as_ref().filter(|_| card.user.bot).and_then(|app| super::bot::app_links(app, cx)).map(|links| full_section("Links", links, ink)))
            .children(self.collection_row(profile, ink, cx))
            .children((!is_me && !crate::streamer_mode::hides(crate::streamer_mode::Hide::Personal)).then(|| self.note_section(card, profile, ink, cx)));
        // A block around the column: inside the full-height scroller, a flex column would squeeze its rows to fit.
        let body = ui::ScrollArea::new(div().id("full-profile-body").child(sections), &card.card_scroll);
        let card_fill = match ink.border {
            Some(_) => ink.wash(),
            None => palette::surface(palette::Level::Raised, cx).into(),
        };
        ui::edge(ui::col().min_h_0(), ui::top(RADIUS_LG)).bg(card_fill).shadow(ui::shadow_pop(cx)).child(header).child(ui::col().flex_1().min_h_0().child(body))
    }

    // Discord's row under the name: Message, the friend state, then More. Yours is Edit Profile.
    fn full_buttons(&self, card: &ProfileCard, profile: &Profile, is_me: bool, cx: &mut Context<Self>) -> Option<Div> {
        if self.relation(&card.user.id) == Some(Relation::Blocked) {
            return None;
        }
        if is_me {
            let place = card.guild_id.clone();
            let edit = ui::Button::new("full-profile-edit").child(Icon::new(Glyph::Pen).size(ui::ICON_MD)).child("Edit Profile").on_click(cx.listener({
                let place = place.clone();
                move |this, _, window, cx| match place.clone() {
                    Some(guild_id) => this.edit_server_profile(guild_id, window, cx),
                    None => this.edit_own_profile(ProfileTab::Main, window, cx),
                }
            }));
            let other = match &place {
                Some(_) => Some(("View Main Profile", None)),
                None => self.guild_id.clone().map(|id| ("View Per-server Profile", Some(id))),
            };
            let other = other.map(|(label, target)| {
                ui::Button::new("full-profile-other").variant(ui::ButtonVariant::Secondary).child(label).on_click(cx.listener(move |this, _, _, cx| {
                    let Some(me) = this.me.clone().filter(|_| !this.refuse_if_unsaved(cx)) else { return };
                    this.show_profile_in(me, target.clone(), gpui_kit::Point::default(), Some(FullTab::Activity), cx);
                }))
            });
            return Some(ui::row().flex_wrap().gap_2().child(edit).children(other));
        }
        let user = card.user.clone();
        let dm = user.id.clone();
        let add = profile.app.as_ref().filter(|_| user.bot).map(|app| self.app_buttons(app, cx)).unwrap_or_default();
        let message = ui::Button::new("full-profile-message").when(!add.is_empty(), |b| b.variant(ui::ButtonVariant::Secondary)).child(Icon::new(Glyph::ChatRound).size(ui::ICON_MD)).child("Message").on_click(cx.listener(move |this, _, window, cx| this.message_user(dm.clone(), window, cx)));
        let friend = self.friend_action(&user).map(|(glyph, label, next)| {
            let target = user.clone();
            let friend_click = cx.listener(move |this, event: &gpui_kit::ClickEvent, _, cx| this.friend_click(target.clone(), event.position(), cx));
            match next {
                // Add Friend and Accept say so; a settled state is its icon alone, named in its tooltip.
                Some(_) => ui::Button::new("full-profile-friend").variant(ui::ButtonVariant::Secondary).child(Icon::new(glyph).size(ui::ICON_MD)).child(label).on_click(friend_click).into_any_element(),
                None => ui::Button::new("full-profile-friend").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconSm).icon(glyph).tooltip_text(label).on_click(friend_click).into_any_element(),
            }
        });
        let more = self.more_button(card, false, ui::Button::new("full-profile-more").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconSm).icon(Glyph::More).tooltip_text("More"), cx);
        Some(ui::row().gap_2().children(add).child(message).children(friend).child(more))
    }

    // The right column: Discord's tab bar, then the chosen tab's list.
    fn full_tabs(&self, card: &ProfileCard, profile: &Profile, tab: FullTab, ink: Ink, _window: &mut Window, cx: &mut Context<Self>) -> Div {
        if crate::streamer_mode::hides(crate::streamer_mode::Hide::Personal) {
            let settings = ui::Button::new("full-profile-streamer").bg(palette::presence(crate::discord::Mark::Streaming)).text_color(gpui_kit::white()).child("Streamer Mode Enabled").on_click(cx.listener(|this, _, window, cx| {
                this.profile_card = None;
                this.open_setting("streamer-mode", window, cx);
            }));
            return ui::col().flex_1().min_h_0().justify_center().items_center().gap_4().child(crate::mascot::mascot_at("full-profile-hidden", Mood::Idle, 1., cx)).child(settings);
        }
        let is_me = self.me.as_ref().is_some_and(|me| me.id == card.user.id);
        let bot = card.user.bot;
        let tab = if bot && tab != FullTab::MutualServers { FullTab::DataAccess } else { tab };
        let mut tabs = match bot {
            true => vec![(FullTab::DataAccess, ui::Tab::new("Data Access"))],
            false => vec![(FullTab::Activity, ui::Tab::new("Activity"))],
        };
        let boarded = !bot && (is_me || profile.widgets.iter().any(super::board::drawn));
        if boarded {
            tabs.insert(0, (FullTab::Board, ui::Tab::new("Board")));
        }
        let tab = if tab == FullTab::Board && !boarded { FullTab::Activity } else { tab };
        if !is_me && !bot {
            tabs.push((FullTab::MutualFriends, ui::Tab::new(mutual_tab(profile.mutual_friend_count, "Mutual Friend"))));
        }
        if !is_me {
            tabs.push((FullTab::MutualServers, ui::Tab::new(mutual_tab(profile.mutual_server_count, "Mutual Server"))));
        }
        let selected = tabs.iter().position(|(t, _)| *t == tab).unwrap_or(0);
        let order: Vec<FullTab> = tabs.iter().map(|(t, _)| *t).collect();
        let items: Vec<ui::Tab> = tabs.into_iter().map(|(_, t)| t).collect();
        let this = cx.weak_entity();
        let strip = ui::Tabs::new("full-profile-tabs").variant(ui::TabsVariant::Line).tabs(&items).value(selected).on_value_change(move |i, _, cx| {
                let Some(&tab) = order.get(i) else { return };
                this.update(cx, |this, cx| {
                    if let Some(card) = this.profile_card.as_mut() {
                        card.full = Some(tab);
                    }
                    this.redraw_overlays(cx);
                })
                .ok();
            });
        let panel = match tab {
            FullTab::Board => self.board_tab(card, profile, is_me, ink, cx),
            FullTab::Activity => self.activity_tab(card, ink, cx),
            FullTab::MutualFriends => self.mutual_friends_tab(card, profile, cx),
            FullTab::MutualServers => self.mutual_servers_tab(card, cx),
            FullTab::DataAccess => self.data_access_tab(profile.app.as_ref(), ink),
        };
        ui::col().flex_1().min_w_0().min_h_0().pl(px(PADDING)).pr(px(PADDING)).gap_5().child(div().pr_8().child(strip)).child(panel.flex_1().min_h_0().pb_4())
    }

    // "Current activity", then "Recent activity" from their outbox, or Discord's empty line when there's neither.
    fn activity_tab(&self, card: &ProfileCard, ink: Ink, cx: &mut Context<Self>) -> Div {
        let cards = self.profile_activity_cards(card, super::activity::Fit::Wide, ink, cx);
        let recent = card.recent.as_deref().unwrap_or_default();
        if cards.is_empty() && recent.is_empty() {
            return self.no_activity(card, cx);
        }
        let is_me = self.me.as_ref().is_some_and(|me| me.id == card.user.id);
        let current = (!cards.is_empty()).then(|| section("Current activity", ui::col().gap_2().children(cards), ink));
        let rows: Vec<_> = recent.iter().map(|entry| self.recent_row(card, entry, is_me, ink, cx)).collect();
        let intro = (is_me && !self.prefs.recent_intro_seen).then(|| {
            let dismiss = ui::Button::new("recent-intro-dismiss").variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::Sm).child("Dismiss").on_click(cx.listener(|this, _, _, cx| {
                this.update_prefs(cx, |p| p.recent_intro_seen = true);
                this.redraw_overlays(cx);
            }));
            let more = ui::Button::new("recent-intro-more").variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::Sm).child("Learn more").on_click(|_, _, cx| crate::link_preview::open_web(RECENT_HELP, cx));
            ui::row().gap_2().text_size(ui::TEXT_XS).text_color(ink.muted).child(div().flex_1().min_w_0().child("You'll see your activity from the last 30 days here.")).child(more).child(dismiss)
        });
        let past = (!rows.is_empty()).then(|| section("Recent activity", ui::col().gap_2().children(intro).children(rows), ink));
        let list = ui::col().gap_6().children(current).children(past);
        ui::col().child(ui::ScrollArea::new(div().id("full-profile-activity").child(list), &card.tab_scroll))
    }

    // One game, show or track they had going lately: its art, its name, Discord's traits and how long ago. A click opens the
    // game or its link; the pointer over it brings React, Reply and the menu.
    fn recent_row(&self, card: &ProfileCard, entry: &crate::discord::RecentEntry, mine: bool, ink: Ink, cx: &mut Context<Self>) -> gpui_kit::Stateful<Div> {
        use crate::discord::RecentKind;
        let icon = entry.image.clone().or_else(|| entry.app_id.as_deref().and_then(|id| self.app_icon(id, cx)));
        let glyph = match entry.kind {
            RecentKind::Played | RecentKind::Launched => Glyph::Game,
            RecentKind::Watched => Glyph::Video,
            RecentKind::Listened => Glyph::Headphones,
            RecentKind::Status => Glyph::ChatRound,
        };
        let art = match icon {
            Some(url) => ui::media(url, ui::all(ui::RADIUS_SM)).size(px(RECENT_ART)).flex_none().object_fit(gpui_kit::ObjectFit::Cover).into_any_element(),
            None => ui::row().size(px(RECENT_ART)).flex_none().justify_center().squircle(ui::RADIUS_SM).bg(ink.tile).text_color(ink.muted).child(Icon::new(glyph).size(ui::ICON_XL)).into_any_element(),
        };
        let traits = [
            entry.first_time.then(|| (Glyph::GroupPlus, "New Player".to_owned())),
            entry.marathon_hours.map(|h| (Glyph::Clock, format!("{h}h Marathon"))),
            entry.streak_days.map(|d| (Glyph::Star, format!("{d}x Streak"))),
            super::snowflake_time(&entry.id).map(|at| (Glyph::Clock, when_line(entry.kind, at, chrono::Utc::now()))),
        ];
        let chips = traits.into_iter().flatten().map(|(glyph, text)| ui::row().gap_1().text_size(ui::TEXT_XS).text_color(ink.muted).child(Icon::new(glyph).size(ui::ICON_XS)).child(text));
        let facts = ui::col()
            .min_w_0()
            .flex_1()
            .gap_0p5()
            .child(ui::line(entry.title.clone()).text_size(ui::TEXT_SM).font_weight(gpui_kit::FontWeight::SEMIBOLD).text_color(ink.strong))
            .children(entry.subtitle.clone().map(|s| ui::line(s).text_size(ui::TEXT_XS).text_color(ink.text)))
            .child(ui::row().flex_wrap().gap_x_2().gap_y_0p5().children(chips));
        let group = SharedString::from(format!("recent-{}", entry.id));
        let toolbar = self.interaction_toolbar(card, super::Source::Activity(entry.title.clone()), group.clone(), ink, cx);
        let more = (!self.recent_menu(entry, mine).is_empty()).then(|| {
            let entry = entry.clone();
            ui::Button::new(SharedString::from(format!("recent-more-{}", entry.id))).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconXs).scope(ui::ButtonScope::Themed { rest: gpui_kit::transparent_black(), hover: ink.tile, ink: ink.muted, ink_hover: ink.strong }).icon(Glyph::More).tooltip_text("More")
                .on_press(cx.listener(move |this, event: &gpui_kit::ClickEvent, _, cx| {
                    cx.stop_propagation();
                    let entry = entry.clone();
                    this.open_live_menu(event.position(), move |this, _| this.recent_menu(&entry, mine), cx);
                }))
        });
        let open: Option<super::OnClick> = match (entry.kind, &entry.app_id, &entry.url) {
            (RecentKind::Played, Some(id), _) => {
                let (id, name) = (id.clone(), entry.title.clone());
                Some(std::rc::Rc::new(cx.listener(move |this, _: &gpui_kit::ClickEvent, _, cx| this.open_game_profile(id.clone(), name.clone(), cx))))
            }
            (RecentKind::Launched, Some(id), _) => {
                let id = id.clone();
                Some(std::rc::Rc::new(cx.listener(move |this, _: &gpui_kit::ClickEvent, _, cx| this.open_app_here(id.clone(), cx))))
            }
            (_, _, Some(url)) => {
                let url = url.clone();
                Some(std::rc::Rc::new(move |_: &gpui_kit::ClickEvent, _: &mut Window, cx: &mut gpui_kit::App| crate::link_preview::open_web(&url, cx)))
            }
            _ => None,
        };
        let hover = ink.strong.opacity(0.16);
        // lint-allow(custom-button): ui::Item is a list row in the palette's ink; this card wears the profile's themed ink.
        ui::row().id(SharedString::from(format!("recent-row-{}", entry.id))).group(group).p_3().gap_3().squircle(ui::RADIUS_LG).bg(ink.tile).child(art).child(facts).children(toolbar).children(more).when_some(open, |row, open| row.cursor_pointer().hover(move |s| s.bg(hover)).on_click(move |e, w, cx| open(e, w, cx)))
    }

    pub(super) fn fetch_recent_activity(&mut self, user_id: &str, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        if self.profile_card.as_ref().is_some_and(|c| c.recent.is_some()) {
            return;
        }
        let user_id = user_id.to_owned();
        cx.spawn(async move |this, cx| {
            let (recent, names) = futures::join!(client.recent_activity(&user_id), client.app_identities(&user_id));
            // A failure of either leaves its part of the profile out.
            let (recent, names) = (recent.unwrap_or_default(), names.unwrap_or_default());
            this.update(cx, |this, cx| {
                if let Some(card) = this.profile_card.as_mut().filter(|c| c.user.id == user_id) {
                    card.recent = Some(recent);
                    card.names = names;
                    this.redraw_overlays(cx);
                }
            })
            .ok();
        })
        // lint-allow(detached-task): ends when the request returns, and holds only a WeakEntity.
        .detach();
    }

    fn no_activity(&self, card: &ProfileCard, cx: &mut Context<Self>) -> Div {
        let is_me = self.me.as_ref().is_some_and(|me| me.id == card.user.id);
        if is_me {
            let connect = ui::Button::new("full-profile-connect").child("Connect Accounts").on_click(cx.listener(|this, _, window, cx| this.open_settings(crate::settings::Page::Connections, window, cx)));
            let add = ui::Button::new("full-profile-add-game").variant(ui::ButtonVariant::Secondary).child("Add Game").on_click(cx.listener(|this, _, window, cx| this.open_settings(crate::settings::Page::ActivityPrivacy, window, cx)));
            return ui::col().justify_center().child(ui::Empty::new("full-profile-no-activity", Mood::Idle, "You don't have any activity here", "Connect your accounts to share your in-game status and activity. You're in control of what you share.", cx).child(ui::row().gap_2().child(connect).child(add)));
        }
        let dm = card.user.id.clone();
        let say_hi = ui::Button::new("full-profile-say-hi").variant(ui::ButtonVariant::Secondary).child(Icon::new(Glyph::ChatRound).size(ui::ICON_MD)).child("Message").on_click(cx.listener(move |this, _, window, cx| this.message_user(dm.clone(), window, cx)));
        let heading = format!("{} doesn't have any activity to share here", card.user.name);
        ui::col().items_center().justify_center().child(ui::Empty::new("full-profile-no-activity", Mood::Idle, heading, pick(NO_ACTIVITY, &card.user.id), cx).child(say_hi))
    }

    fn mutual_friends_tab(&self, card: &ProfileCard, profile: &Profile, cx: &mut Context<Self>) -> Div {
        if profile.mutual_friends.is_empty() {
            return ui::col().justify_center().child(ui::Empty::new("full-profile-no-friends", Mood::Idle, "You don't have any friends in common", pick(NO_FRIENDS, &card.user.id), cx));
        }
        let people: Vec<Mutual> = profile.mutual_friends.iter().map(|u| (u.clone(), self.presences.read(cx).get(&u.id).map(|p| p.mark()), self.presence_line(u, cx))).collect();
        let surface = palette::surface(palette::Level::Page, cx);
        let this = cx.weak_entity();
        let list = uniform_list("full-profile-mutual-friends", people.len(), move |range, _, cx| {
            people[range]
                .iter()
                .map(|(user, mark, line)| {
                    let (this, target, menu_this, menu_user) = (this.clone(), user.clone(), this.clone(), user.clone());
                    let title = ui::row().gap_1().child(ui::line(user.name.clone())).children(user.tag.as_ref().map(|tag| super::tag_chip(tag, &format!("mutual-{}", user.id), this.clone())));
                    ui::Item::new(SharedString::from(format!("mutual-friend-{}", user.id)), user.name.clone(), cx)
                        .title_element(title)
                        .lead(decorated_avatar(&user.avatar, user.decoration.as_deref(), MUTUAL_FACE_FULL, *mark, surface))
                        .when_some(line.clone(), |r, (emoji, line)| r.subtitle(super::status_words(emoji.as_ref(), line)))
                        .height(RowHeight::Exact(MUTUAL_ROW))
                        .on_click(move |_, _, cx| {
                            this.update(cx, |this, cx| this.open_full_profile(target.clone(), FullTab::Activity, cx)).ok();
                        })
                        .on_mouse_down(gpui_kit::MouseButton::Right, move |event, _, cx| {
                            menu_this.update(cx, |this, cx| this.open_user_menu(menu_user.clone(), None, crate::user_menu::Surface::Generic, event.position, cx)).ok();
                        })
                })
                .collect()
        });
        ui::col().child(list.scroll_fade(ui::SCROLL_FADE).size_full())
    }

    fn mutual_servers_tab(&self, card: &ProfileCard, cx: &mut Context<Self>) -> Div {
        let servers = self.mutual_servers_in_order(card);
        if servers.is_empty() {
            let id = self.profile_card.as_ref().map(|c| c.user.id.clone()).unwrap_or_default();
            return ui::col().justify_center().child(ui::Empty::new("full-profile-no-servers", Mood::Idle, "You don't have any servers in common", pick(NO_SERVERS, &id), cx));
        }
        let this = cx.weak_entity();
        let list = uniform_list("full-profile-mutual-servers", servers.len(), move |range, _, cx| {
            servers[range]
                .iter()
                .map(|(id, name, icon, nick)| {
                    let (this, target, menu_this, menu_id) = (this.clone(), id.clone(), this.clone(), id.clone());
                    ui::Item::new(SharedString::from(format!("mutual-server-{id}")), name.clone(), cx)
                        .lead(ui::server_tile(icon.as_deref(), name, MUTUAL_FACE_FULL, cx))
                        .when_some(nick.clone(), |r, nick| r.subtitle(ui::line(nick)))
                        .height(RowHeight::Exact(MUTUAL_ROW))
                        .on_click(move |_, window, cx| {
                            this.update(cx, |this, cx| {
                                this.profile_card = None;
                                this.open_guild(Some(target.clone()), window, cx);
                            })
                            .ok();
                        })
                        .on_mouse_down(gpui_kit::MouseButton::Right, move |event, _, cx| {
                            menu_this.update(cx, |this, cx| this.open_server_menu(menu_id.clone(), event.position, false, cx)).ok();
                        })
                })
                .collect()
        });
        ui::col().child(list.scroll_fade(ui::SCROLL_FADE).size_full())
    }
}

// The full profile's sections: a muted heading over a 16px value, as Discord's.
pub(super) fn full_section(title: &'static str, content: impl IntoElement, ink: Ink) -> Div {
    ui::col().gap_1().child(div().text_size(ui::TEXT_SM).font_weight(gpui_kit::FontWeight::MEDIUM).text_color(ink.muted).child(title)).child(div().text_size(ui::TEXT_MD).text_color(ink.text).child(content))
}

// "Just started playing" within its first minutes, then "Played 3h ago".
fn when_line(kind: crate::discord::RecentKind, at: chrono::DateTime<chrono::Utc>, now: chrono::DateTime<chrono::Utc>) -> String {
    use crate::discord::RecentKind;
    if kind == RecentKind::Played && (now - at).num_minutes() < 5 {
        return "Just started playing".to_owned();
    }
    let verb = match kind {
        RecentKind::Played => "Played",
        RecentKind::Watched => "Watched",
        RecentKind::Listened => "Listened",
        RecentKind::Launched => "Played",
        RecentKind::Status => return ui::ago((now - at).num_milliseconds()),
    };
    format!("{verb} {}", ui::ago((now - at).num_milliseconds()))
}

const RECENT_HELP: &str = "https://support.discord.com/hc/en-us/articles/7931156448919";

// A Recent activity row's art.
const RECENT_ART: f32 = 60.;

// The tab's label: "No Mutual Friends" with none, else the count.
fn mutual_tab(n: usize, noun: &str) -> String {
    if n == 0 { format!("No {noun}s") } else { mutual_count(n, noun) }
}

// Discord draws one of these at random each time; this keeps one per person so a redraw doesn't change it.
fn pick(lines: &'static [&'static str], key: &str) -> &'static str {
    let n = key.bytes().fold(0usize, |acc, b| acc.wrapping_mul(31).wrapping_add(b as usize));
    lines[n % lines.len()]
}

const NO_ACTIVITY: &[&str] = &[
    "Looks like this profile is still a work in progress - send them a message to say hi!",
    "Profile under construction 🚧 - ask them about their plans for decorating",
    "No activity shared yet - drop them a friendly hello to start chatting",
    "Gaming console offline - they must be achievement hunting in secret",
    "So mysterious! ask them to tell you a secret",
];
const NO_FRIENDS: &[&str] = &[
    "No mutual friends yet - perfect time to make a new connection",
    "Join the same servers to meet more mutual friends 🤝",
    "Your friend networks are like separate galaxies - time for them to collide!",
    "Friendship multiverse detected - time for a crossover episode! 🎬",
];
const NO_SERVERS: &[&str] = &[
    "Time to impress them with your taste...drop an invite link to your favorite server",
    "No shared server = no shared emoji options...time to create a server for all your favorite memes together",
    "Join the same servers to unlock shared emotes and more VC channels to hang in",
    "Ask them to invite you to their favorite server so you can bond",
    "Shared server inventory: empty but full of potential ✨",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_labels_and_lines() {
        assert_eq!(mutual_tab(0, "Mutual Friend"), "No Mutual Friends");
        assert_eq!(mutual_tab(1, "Mutual Server"), "1 Mutual Server");
        assert_eq!(pick(NO_SERVERS, "8388608"), pick(NO_SERVERS, "8388608"));
        assert!(NO_FRIENDS.contains(&pick(NO_FRIENDS, "")));
        let now = chrono::Utc::now();
        assert_eq!(when_line(crate::discord::RecentKind::Played, now, now), "Just started playing");
        assert_eq!(when_line(crate::discord::RecentKind::Listened, now, now), "Listened 0s ago");
    }
}
