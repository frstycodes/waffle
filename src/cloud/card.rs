//! The card in place of a cloud link's text: what the file is and where it comes from, and its download, which runs and
//! ends inside Waffle. Nothing is asked of the storage before Download is pressed.
use std::{collections::HashMap, path::PathBuf, sync::{Arc, atomic::Ordering::Relaxed}, time::{Duration, Instant}};

use gpui_kit::{AnyElement, AnyView, App, AppContext as _, Context, Entity, FontWeight, Global, IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled, Task, WeakEntity, Window, div, prelude::FluentBuilder as _, px};

use super::{fetch::{Progress, fetch}, kept::now, logo::logo, rate::Rate, saving, shared::{SharedFile, is_page, split}};
use crate::{Waffle, attachments::FileKind, chat::format_size, discord::Message, palette::Level, part::Column, ui::prelude::*};

// The size of an upload's card, whose place it takes once sent.
const CARD: (f32, f32) = (432., 66.);
// Nothing says a video's shape before it plays; it's fitted inside.
const PLAYER_SHAPE: f32 = 16. / 9.;
const TILE: f32 = 40.;
const TICK: Duration = Duration::from_millis(200);
#[cfg(target_os = "macos")]
const SHOW_SAVED: &str = "Show in Finder";
#[cfg(not(target_os = "macos"))]
const SHOW_SAVED: &str = "Show in Explorer";

/// The downloads started since Waffle opened, by link.
#[derive(Default)]
struct Downloads(HashMap<String, Entity<Download>>);

impl Global for Downloads {}

enum Phase {
    Fetching,
    Saving,
    Saved(PathBuf),
    Failed(String),
}

struct Download {
    file: SharedFile,
    phase: Phase,
    progress: Arc<Progress>,
    rate: Rate,
    // Kept through a failure, so trying again carries on.
    part: Option<PathBuf>,
    // Dropping it stops the download.
    task: Option<Task<()>>,
    // The bytes and the wait last drawn.
    drawn: Option<(u64, bool)>,
    waffle: WeakEntity<Waffle>,
}

// Stops the work on tokio's side when the card lets go of it.
struct Stopping(tokio::task::AbortHandle);

impl Drop for Stopping {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// What `content` says besides the files it has cards for.
pub(crate) fn text(content: &str) -> String {
    split(content).0
}

/// Whether an embed repeats a file that has a card.
pub(crate) fn covers(message: &Message, embed_url: Option<&str>) -> bool {
    embed_url.is_some_and(is_page) && !split(&message.content).1.is_empty()
}

pub(crate) fn cards(message: &Message, this: &WeakEntity<Waffle>, cx: &App) -> Vec<AnyElement> {
    let (_, files) = split(&message.content);
    let downloads = cx.try_global::<Downloads>();
    let card = |(i, file): (usize, SharedFile)| match downloads.and_then(|all| all.0.get(&file.url)) {
        Some(download) => AnyView::from(download.clone()).cached(StyleRefinement::default().w_full().max_w(px(CARD.0)).h(px(CARD.1))).into_any_element(),
        None => waiting(&format!("{}-{i}", message.id), message, file, this.clone(), cx),
    };
    let with_player = |(i, file): (usize, SharedFile)| {
        let player = crate::video::shared_player(&player_key(message, &file), cx);
        let card = card((i, file));
        let Some(player) = player else { return card };
        // A height of its own: one that follows the width is measured from the whole row's, before `max_w`.
        let player = div().w_full().h(px(CARD.0 / PLAYER_SHAPE)).child(player);
        ui::col().w_full().max_w(px(CARD.0)).gap_2().child(player).child(card).into_any_element()
    };
    files.into_iter().enumerate().map(with_player).collect()
}

fn player_key(message: &Message, file: &SharedFile) -> String {
    format!("{} {}", message.id, file.url)
}

fn day(at: i64) -> String {
    chrono::DateTime::from_timestamp(at, 0).map(|at| at.with_timezone(&chrono::Local).format("%B %-d").to_string()).unwrap_or_default()
}

fn action(id: &str, glyph: Glyph, tip: &'static str) -> ui::Button {
    ui::Button::new(SharedString::from(id.to_owned())).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconSm).icon(glyph).tooltip_text(tip)
}

// Not asked for yet, or too late to.
fn waiting(id: &str, message: &Message, file: SharedFile, this: WeakEntity<Waffle>, cx: &App) -> AnyElement {
    let ended = file.ended(now());
    // What matters most comes first: a long address can cut off the rest.
    let status = match file.until.map(day) {
        Some(day) if ended => format!("Link ended {day} · {}", file.from()),
        Some(day) => format!("{} · Link ends {day} · {}", file.size, file.from()),
        None => format!("{} · {}", file.size, file.from()),
    };
    let plays = !ended && crate::video::kind::is_video(&file.name, "", 0) && !crate::video::has_player(&player_key(message, &file), cx);
    let play = plays.then(|| {
        let (message, file, this) = (message.clone(), file.clone(), this.clone());
        action(&format!("cloud-play-{id}"), Glyph::Play, "Play").on_click(move |_, _, cx: &mut App| {
            cx.stop_propagation();
            play(&message, &file, &this, cx);
        })
    });
    let button = (!ended).then(|| {
        let file = file.clone();
        action(&format!("cloud-download-{id}"), Glyph::Download, "Download").on_click(move |_, _, cx: &mut App| {
            cx.stop_propagation();
            start(file.clone(), this.clone(), cx);
        })
    });
    div().w_full().max_w(px(CARD.0)).h(px(CARD.1)).child(frame(id, &file, status, false, None, button.map(|button| ui::row().flex_none().gap_1().children(play).child(button).into_any_element()), cx)).into_any_element()
}

fn frame(id: &str, file: &SharedFile, status: String, failed: bool, fraction: Option<f32>, actions: Option<AnyElement>, cx: &App) -> gpui_kit::Div {
    let kind = FileKind::of(std::path::Path::new(&file.name));
    let tile = ui::row().size(px(TILE)).flex_none().justify_center().squircle(ui::RADIUS_XS).bg(palette::surface(Level::Raised, cx)).text_color(palette::muted(cx)).child(Icon::new(kind.glyph()).size(ui::ICON_XL));
    let line = |key: &str, text: String| ui::truncating(SharedString::from(format!("cloud-{key}-{id}")), text);
    let ink = if failed { palette::danger_ink(cx) } else { palette::muted(cx) };
    let body = ui::col()
        .flex_1()
        .gap_1p5()
        .child(div().min_w_0().text_size(ui::TEXT_SM).font_weight(FontWeight::MEDIUM).text_color(palette::strong(cx)).child(line("name", file.name.clone())))
        .child(ui::row().gap_1p5().text_size(ui::TEXT_XS).text_color(ink).child(logo(file.provider(), ui::ICON_SM)).child(div().flex_1().min_w_0().child(line("status", status))))
        .when_some(fraction, |body, fraction| body.child(ui::Progress::new(fraction).thin()));
    ui::panel(cx).size_full().p_3().child(ui::row().size_full().gap_3().child(tile).child(body).children(actions))
}

pub(crate) fn start(file: SharedFile, waffle: WeakEntity<Waffle>, cx: &mut App) {
    let url = file.url.clone();
    if cx.default_global::<Downloads>().0.contains_key(&url) {
        return;
    }
    let download = cx.new(|cx| {
        let mut download = Download { file, phase: Phase::Fetching, progress: Arc::default(), rate: Rate::default(), part: None, task: None, drawn: None, waffle: waffle.clone() };
        download.fetch(cx);
        download
    });
    cx.default_global::<Downloads>().0.insert(url, download);
    redraw(&waffle, cx);
}

/// Plays a video from its link, in a player over its card.
pub(crate) fn play(message: &Message, file: &SharedFile, waffle: &WeakEntity<Waffle>, cx: &mut App) {
    crate::video::play_shared(player_key(message, file), file, cx);
    // Its row grows by the player.
    waffle.update(cx, |this, _| _ = this.message_mut(&message.channel_id, &message.id)).ok();
    redraw(waffle, cx);
}

// The message's row swaps one kind of card for the other.
fn redraw(waffle: &WeakEntity<Waffle>, cx: &mut App) {
    waffle
        .update(cx, |this, cx| {
            this.redraw_main(cx);
            this.redraw(Column::Panel, cx);
        })
        .ok();
}

impl Download {
    fn fetch(&mut self, cx: &mut Context<Self>) {
        (self.phase, self.rate) = (Phase::Fetching, Rate::default());
        let (file, progress, part) = (self.file.clone(), self.progress.clone(), self.part.clone());
        progress.waiting.store(false, Relaxed);
        self.task = Some(cx.spawn(async move |this, cx| {
            let named = format!("{}.part", saving::safe_name(&file.name));
            let part = match part {
                Some(part) => Ok(part),
                None => cx.background_executor().spawn(async move { saving::reserve_download(&named) }).await,
            };
            let part = match part {
                Ok(part) => part,
                Err(e) => return this.update(cx, |this, cx| this.end(Phase::Failed(format!("Couldn't save it: {}", saving::why(&e))), cx)).unwrap_or(()),
            };
            this.update(cx, |this, _| this.part = Some(part.clone())).ok();
            let (name, to) = (file.name.clone(), part.clone());
            let running = crate::discord::runtime().spawn(async move { fetch(&file, &to, &progress).await });
            let _stopping = Stopping(running.abort_handle());
            let mut running = std::pin::pin!(running);
            let result = loop {
                let tick = std::pin::pin!(cx.background_executor().timer(TICK));
                match futures::future::select(running.as_mut(), tick).await {
                    futures::future::Either::Left((result, _)) => break result.unwrap_or_else(|e| Err(e.to_string())),
                    futures::future::Either::Right(_) => this.update(cx, |this, cx| this.tick(cx)).unwrap_or(()),
                }
            };
            if let Err(why) = result {
                return this.update(cx, |this, cx| this.end(Phase::Failed(why), cx)).unwrap_or(());
            }
            this.update(cx, |this, cx| this.end(Phase::Saving, cx)).ok();
            let saved = cx.background_executor().spawn(async move {
                let to = saving::reserve_download(&name)?;
                if let Err(e) = std::fs::rename(&part, &to) {
                    std::fs::remove_file(&to).ok();
                    return Err(e.into());
                }
                saving::mark_downloaded(&to);
                Ok::<_, anyhow::Error>(to)
            });
            let phase = match saved.await {
                Ok(to) => Phase::Saved(to),
                Err(e) => Phase::Failed(format!("Couldn't save it: {}", saving::why(&e))),
            };
            this.update(cx, |this, cx| this.end(phase, cx)).ok();
        }));
        cx.notify();
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        let before = self.rate.label().map(str::to_owned);
        let done = self.progress.done.load(Relaxed);
        self.rate.sample(done, Instant::now());
        let shown = (done, self.progress.waiting.load(Relaxed));
        if self.drawn != Some(shown) || self.rate.label() != before.as_deref() {
            self.drawn = Some(shown);
            cx.notify();
        }
    }

    fn end(&mut self, phase: Phase, cx: &mut Context<Self>) {
        self.phase = phase;
        cx.notify();
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        self.task = None;
        if let Some(part) = self.part.take() {
            // lint-allow(detached-task): deletes one file, then ends
            cx.background_spawn(async move { std::fs::remove_file(part).ok() }).detach();
        }
        let (url, waffle) = (self.file.url.clone(), self.waffle.clone());
        cx.defer(move |cx| {
            cx.default_global::<Downloads>().0.remove(&url);
            redraw(&waffle, cx);
        });
    }

    fn status(&self) -> String {
        let done = self.progress.done.load(Relaxed);
        match &self.phase {
            Phase::Fetching if self.progress.waiting.load(Relaxed) => "Reconnecting…".into(),
            Phase::Fetching if done == 0 => format!("Asking {} for it…", self.file.from()),
            Phase::Fetching => {
                let speed = self.rate.label().map(|speed| format!(" · {speed}")).unwrap_or_default();
                format!("{} of {}{speed}", format_size(done), self.total().map_or_else(|| self.file.size.clone(), format_size))
            }
            Phase::Saving => "Saving…".into(),
            Phase::Saved(_) => format!("{} · In your Downloads", self.total().map_or_else(|| self.file.size.clone(), format_size)),
            Phase::Failed(why) => why.clone(),
        }
    }

    fn total(&self) -> Option<u64> {
        Some(self.progress.total.load(Relaxed)).filter(|total| *total > 0)
    }

    fn actions(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let id = cx.entity_id();
        let id = |what: &str| format!("cloud-{what}-{id}");
        let pair = |a: ui::Button, b: ui::Button| Some(ui::row().flex_none().gap_1().child(a).child(b).into_any_element());
        match &self.phase {
            Phase::Fetching => Some(
                action(&id("cancel"), Glyph::X, "Cancel download")
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.cancel(cx);
                    }))
                    .into_any_element(),
            ),
            Phase::Saving => None,
            Phase::Saved(path) => {
                let (open, show) = (path.clone(), path.clone());
                let open = ui::Button::new(SharedString::from(id("open"))).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).child("Open").on_click(move |_, _, cx: &mut App| {
                    cx.stop_propagation();
                    cx.open_with_system(&open);
                });
                pair(open, action(&id("show"), Glyph::Folder, SHOW_SAVED).on_click(move |_, _, cx: &mut App| {
                    cx.stop_propagation();
                    cx.reveal_path(&show);
                }))
            }
            Phase::Failed(_) => {
                let url = self.file.url.clone();
                let link = action(&id("link"), Glyph::Link, "Open the link in your browser").on_click(move |_, _, cx: &mut App| {
                    cx.stop_propagation();
                    crate::link_preview::open_web(&url, cx);
                });
                pair(
                    action(&id("again"), Glyph::Retry, "Try again").on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.fetch(cx);
                    })),
                    link,
                )
            }
        }
    }
}

impl Render for Download {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("CloudDownload");
        let fraction = match self.phase {
            Phase::Fetching => Some(self.total().map_or(0., |total| self.progress.done.load(Relaxed) as f32 / total as f32)),
            _ => None,
        };
        let actions = self.actions(cx);
        frame(&cx.entity_id().to_string(), &self.file, self.status(), matches!(self.phase, Phase::Failed(_)), fraction, actions, cx)
    }
}

/// Puts the files of `content` in each state, for the demo: the first waits, then one downloads, one is saved, one failed.
pub(crate) fn pose(content: &str, waffle: &WeakEntity<Waffle>, cx: &mut App) {
    const TOTAL: u64 = 3_435_973_837;
    let poses = [(Phase::Fetching, TOTAL / 3), (Phase::Saved("/nowhere/a.zip".into()), TOTAL), (Phase::Failed("It isn't there any more, or it isn't shared.".into()), 0)];
    for (file, (phase, done)) in split(content).1.into_iter().skip(1).zip(poses) {
        let progress = Arc::new(Progress::default());
        progress.done.store(done, Relaxed);
        progress.total.store(TOTAL, Relaxed);
        let (url, waffle) = (file.url.clone(), waffle.clone());
        let download = cx.new(|_| Download { file, phase, progress, rate: Rate::at(12_900_000.), part: None, task: None, drawn: None, waffle });
        cx.default_global::<Downloads>().0.insert(url, download);
    }
}
