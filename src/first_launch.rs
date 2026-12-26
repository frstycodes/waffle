// The first launch of the redesign, once for everyone (design/rebrand/launch.html): the intro, then who you are, then the
// setup. Whoever has accounts on this computer meets them first; whoever is picked is caught by the dog and tossed into
// the setup's window as soon as Discord has let them in.
use std::{cell::Cell, time::{Duration, Instant}};

use bytes::Bytes;
use gpui_kit::{AnyElement, AnyView, Bounds, Context, Entity, FocusHandle, KeyDownEvent, Pixels, SharedString, StyleRefinement, Window, div, prelude::*, px};

use crate::{
    Status, Waffle,
    accounts::Account,
    auth,
    login::{self, Login, frame::{self, Entrance}},
    mascot::Mood,
    palette,
    settings::{
        Prefs,
        first_run::{Step, preview::Setting},
    },
};

mod accounts;
mod ease;
mod greeter;
mod intro;
mod letters;
mod runner;
mod scene;

pub(crate) use accounts::seated;
use accounts::Seat;
use greeter::Greeter;
use intro::Intro;

// Goes up when the whole of it should play for everyone again.
const CURRENT: u8 = 1;

const HELLO: &[u8] = include_bytes!("../assets/sounds/first_launch/hello.ogg");
const OPEN: &[u8] = include_bytes!("../assets/sounds/first_launch/open.ogg");

// With reduced motion, how long "Signing in" shows at least.
const STILL_HOLD: f32 = 0.4;
// Still not let in after this long, it says so and offers the way back.
const SLOW: Duration = Duration::from_secs(12);

// A start nobody sees (at login, minimized) leaves it for the next one, and a token from the environment is for testing.
pub fn due(prefs: &Prefs) -> bool {
    prefs.first_launch_seen < CURRENT && !crate::autostart::start_minimized() && std::env::var_os("DISCORD_TOKEN").is_none()
}

// A screenshot catches one moment: WAFFLE_INTRO_AT holds whatever is playing there.
fn held() -> Option<f32> {
    cfg!(feature = "shots").then(|| std::env::var("WAFFLE_INTRO_AT").ok()?.parse().ok()).flatten()
}

// Whether the app opens straight on an account, behind the splash.
pub fn opens_signed_in() -> bool {
    let prefs = Prefs::load();
    crate::accounts::startup_token(&prefs).is_some() && !due(&prefs)
}

// The sound the app opens on, after the last screen.
pub fn play_open() {
    crate::sounds::play_clip("first-launch-open".into(), Bytes::from_static(OPEN), 1.);
}

pub struct FirstLaunch {
    intro: Option<Entity<Intro>>,
    muted: bool,
    // The page has started coming up under the intro.
    page: bool,
    // Counts the pages shown, so each one's pieces come up once.
    visit: Option<usize>,
    // The accounts, rather than signing in.
    choosing: bool,
    // The account being signed in again.
    again: Option<Account>,
    // Accounts with no token left. At most the five there can be.
    // lint-allow(unbounded-growth): five accounts at most (accounts::MAX)
    signed_out: Vec<String>,
    // The account whose row asks before logging it out, and the one whose row is closing up.
    asking: Option<String>,
    closing: Option<String>,
    focus: FocusHandle,
    // Where the face that goes in is on the page.
    seat: Seat,
    greeter: Entity<Greeter>,
    mood: Cell<Mood>,
    going: Option<Going>,
}

// Someone on their way in.
struct Going {
    // The account picked; none for one just signed in to.
    who: Option<String>,
    // The page as it was when they went, which stays up until they're in.
    page: Login,
    // The face has been caught and held long enough, Discord has let them in, and both have been acted on.
    held: bool,
    ready: bool,
    entered: bool,
    slow: bool,
    tossed: Option<Instant>,
}

impl FirstLaunch {
    fn turn_page(&mut self) {
        self.visit = Some(self.visit.map_or(0, |visit| visit + 1));
        self.asking = None;
    }

    fn expired(&self, id: &str) -> bool {
        self.signed_out.iter().any(|out| out == id)
    }

    fn entrance(&self) -> Entrance {
        Entrance { framed: self.intro.is_none(), rise: self.visit }
    }
}

impl Waffle {
    pub(crate) fn begin_first_launch(&mut self, cx: &mut Context<Self>) {
        let signed_out = self.prefs.accounts.iter().filter(|account| matches!(auth::stored_token(&account.id), Ok(None))).map(|account| account.id.clone()).collect();
        let waffle = cx.entity().downgrade();
        let intro = cx.new(|cx| Intro::new(waffle, false, cx));
        self.first_launch = Some(self.new_first_launch(Some(intro), signed_out, cx));
        // Nobody is connected until they're picked; with no accounts here the QR code is ready by the time the intro ends.
        if self.choosing_account() {
            self.wait_for_a_choice(cx);
        } else {
            self.sign_in(cx);
        }
    }

    fn new_first_launch(&self, intro: Option<Entity<Intro>>, signed_out: Vec<String>, cx: &mut Context<Self>) -> FirstLaunch {
        FirstLaunch {
            page: intro.is_none(),
            intro,
            muted: false,
            visit: None,
            choosing: !self.prefs.accounts.is_empty(),
            again: None,
            signed_out,
            asking: None,
            closing: None,
            focus: cx.focus_handle(),
            seat: Seat::default(),
            greeter: cx.new(|_| Greeter::new()),
            mood: Cell::new(Mood::Idle),
            going: None,
        }
    }

    // The intro has the whole window: the page after it hasn't started coming up.
    pub(crate) fn intro_playing(&self) -> bool {
        self.first_launch.as_ref().is_some_and(|launch| !launch.page)
    }

    fn seat(&self) -> Bounds<Pixels> {
        self.first_launch.as_ref().map(|launch| launch.seat.get()).unwrap_or_default()
    }

    // Whether nobody is connected until someone is picked.
    fn choosing_account(&self) -> bool {
        self.first_launch.as_ref().is_some_and(|launch| launch.choosing)
    }

    fn mute_first_launch(&mut self, muted: bool) {
        if let Some(launch) = &mut self.first_launch {
            launch.muted = muted;
        }
    }

    // From the intro: the page may come up under it, or (`over`) it has gone.
    fn first_launch_page(&mut self, over: bool, cx: &mut Context<Self>) {
        let Some(launch) = &mut self.first_launch else { return };
        launch.page = true;
        launch.visit.get_or_insert(0);
        if over {
            launch.intro = None;
            self.focus_first_launch(cx);
        }
        // lint-allow(global-notify): the first launch fills the window; no column is drawn under it
        cx.notify();
    }

    // The keyboard goes to the page's first control once that's on screen.
    fn focus_first_launch(&self, cx: &mut Context<Self>) {
        let Some(focus) = self.first_launch.as_ref().map(|launch| launch.focus.clone()) else { return };
        let main = self.main_window;
        cx.defer(move |cx| {
            main.update(cx, |_, window, _| {
                window.on_next_frame(move |window, cx| {
                    window.focus(&focus, cx);
                    window.focus_next(cx);
                });
            })
            .ok();
        });
    }

    fn first_launch_turn(&mut self, choosing: bool, again: Option<Account>, cx: &mut Context<Self>) {
        let Some(launch) = &mut self.first_launch else { return };
        (launch.choosing, launch.again) = (choosing, again);
        launch.turn_page();
        self.focus_first_launch(cx);
        if choosing {
            self.wait_for_a_choice(cx);
        } else {
            self.sign_in(cx);
        }
    }

    // Signed out, with nothing being fetched to sign in with.
    fn wait_for_a_choice(&mut self, cx: &mut Context<Self>) {
        self._session = None;
        self.status = Status::SignedOut(Login::Preparing);
        // lint-allow(global-notify): the accounts fill the window; no column is drawn under them
        cx.notify();
    }

    // Goes in as one of the accounts here, or signs it in again where Discord has signed it out. `face` is where its
    // picture is on screen.
    fn pick_account(&mut self, account: Account, face: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(launch) = self.first_launch.as_ref().filter(|launch| launch.going.is_none()) else { return };
        let token = auth::stored_token(&account.id).ok().flatten().filter(|_| !launch.expired(&account.id));
        let Some(token) = token else { return self.first_launch_turn(false, Some(account), cx) };
        self.go_in(Some(account.id.clone()), Some(account.avatar.into()), face, cx);
        self.prefs.account = Some(account.id);
        self.launch_from_snapshot(window, cx);
        self.connect(token, cx);
    }

    // Signed in from the sign-in screen: a phone has said who it is, a password hasn't until Discord connects.
    pub(crate) fn first_launch_signed_in(&mut self, cx: &mut Context<Self>) {
        if self.first_launch.is_none() {
            return;
        }
        let Status::SignedOut(page) = &self.status else { return };
        let (face, at) = match page {
            Login::Scanned(user) => (Some(user.avatar.clone().into()), self.seat()),
            Login::Password(form) => (None, form.update(cx, |form, cx| form.enter(cx))),
            Login::Preparing | Login::Qr(_) | Login::Checking | Login::Failed(_) => (None, self.seat()),
        };
        self.go_in(None, face, at, cx);
    }

    fn go_in(&mut self, who: Option<String>, face: Option<SharedString>, at: Bounds<Pixels>, cx: &mut Context<Self>) {
        let page = match &self.status {
            Status::SignedOut(page) => page.clone(),
            Status::Connecting | Status::Online | Status::Reconnecting | Status::Stopped => Login::Preparing,
        };
        let Some(launch) = &mut self.first_launch else { return };
        launch.going = Some(Going { who, page, held: false, ready: false, entered: false, slow: false, tossed: None });
        launch.asking = None;
        launch.seat.set(at);
        let muted = launch.muted;
        self.begin_first_run(muted);
        if let Some(face) = face {
            self.catch_face(face, cx);
        }
        self.after(SLOW, cx, |this, cx| {
            if let Some(going) = this.first_launch.as_mut().and_then(|launch| launch.going.as_mut()).filter(|going| !going.entered) {
                going.slow = true;
                // What was here last time is enough to set up with; Discord can connect meanwhile.
                going.ready |= this.me.is_some();
                this.let_in(cx);
                cx.notify(); // lint-allow(global-notify): the first launch fills the window; no column is drawn under it
            }
        });
        cx.notify(); // lint-allow(global-notify): the first launch fills the window; no column is drawn under it
    }

    fn catch_face(&mut self, face: SharedString, cx: &mut Context<Self>) {
        let (still, at) = (cx.reduce_motion(), self.seat());
        let Some(launch) = &self.first_launch else { return };
        if !still {
            let (middle, r) = (at.center(), (f32::from(at.size.width).min(f32::from(at.size.height)) / 2.).max(1.));
            launch.greeter.update(cx, |greeter, cx| greeter.catch(face, (middle.x.into(), middle.y.into()), r, cx));
        }
        let held = if still { STILL_HOLD } else { greeter::HOP + greeter::HOLD };
        self.after(Duration::from_secs_f32(held), cx, |this, cx| {
            if let Some(going) = this.first_launch.as_mut().and_then(|launch| launch.going.as_mut()) {
                going.held = true;
                this.let_in(cx);
            }
        });
    }

    // Discord has let them in.
    pub(crate) fn first_launch_ready(&mut self, cx: &mut Context<Self>) {
        let Some(going) = self.first_launch.as_mut().and_then(|launch| launch.going.as_mut()).filter(|going| !going.ready) else { return };
        going.ready = true;
        // A password doesn't say whose it is, so the face only sets off now.
        let unseen = going.who.is_none() && !matches!(going.page, Login::Scanned(_));
        if let Some(me) = self.me.as_ref().filter(|_| unseen) {
            let face = me.avatar.clone().into();
            return self.catch_face(face, cx);
        }
        self.let_in(cx);
    }

    // Caught, held and connected: two barks and into the setup.
    fn let_in(&mut self, cx: &mut Context<Self>) {
        let still = cx.reduce_motion();
        let Some(launch) = &mut self.first_launch else { return };
        let Some(going) = launch.going.as_mut().filter(|going| going.held && going.ready && !going.entered) else { return };
        going.entered = true;
        if !launch.muted {
            crate::sounds::play_clip("first-launch-hello".into(), Bytes::from_static(HELLO), 1.);
        }
        launch.greeter.update(cx, |greeter, cx| greeter.bark(cx));
        self.update_prefs(cx, |prefs| prefs.first_launch_seen = CURRENT);
        if still {
            return self.end_first_launch(cx);
        }
        self.after(Duration::from_secs_f32(greeter::DUCK), cx, |this, cx| {
            let Some(going) = this.first_launch.as_mut().and_then(|launch| launch.going.as_mut()) else { return };
            going.tossed = Some(Instant::now());
            if held().is_none() {
                this.after(Duration::from_secs_f32(greeter::LANDED), cx, Self::end_first_launch);
            }
            cx.notify(); // lint-allow(global-notify): the setup starts coming up over the whole window
        });
    }

    fn end_first_launch(&mut self, cx: &mut Context<Self>) {
        self.first_launch = None;
        // lint-allow(global-notify): the setup takes the whole window over
        cx.notify();
    }

    // Signing in starts over: whoever was on their way in isn't any more.
    pub(crate) fn first_launch_came_back(&mut self, cx: &mut Context<Self>) {
        let Some(launch) = self.first_launch.as_mut().filter(|launch| launch.going.is_some()) else { return };
        launch.going = None;
        launch.turn_page();
        launch.greeter.update(cx, |greeter, _| greeter.drop_face());
        self.first_run = None;
    }

    // Discord refused the picked account's token: it stays in the list, to be signed in again.
    pub(crate) fn first_launch_refused(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(launch) = &mut self.first_launch else { return false };
        let Some(id) = launch.going.as_ref().and_then(|going| going.who.clone()) else { return false };
        if !launch.expired(&id) {
            launch.signed_out.push(id);
        }
        self.stop_going(cx);
        true
    }

    // Runs `then` a little later, if the app is still there.
    fn after(&self, wait: Duration, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, &mut Context<Self>) + 'static) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            this.update(cx, then).ok();
        })
        // lint-allow(detached-task): one timer of a few seconds, then it ends
        .detach();
    }

    pub(crate) fn render_first_launch(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let launch = self.first_launch.as_ref()?;
        // Cached over the whole window, so a frame of either redraws nothing else.
        let whole_window = StyleRefinement::default().absolute().inset_0();
        let intro = launch.intro.clone().map(|intro| AnyView::from(intro).cached(whole_window.clone()));
        let (greeter, focus) = (launch.greeter.clone(), launch.focus.clone());
        let tossed = launch.going.as_ref().and_then(|going| going.tossed);
        let page = palette::surface(palette::Level::Page, cx);
        // lint-allow(raw-floating): ui::Popover::floating places a card; this is the whole window
        let whole = div().id("first-launch").absolute().inset_0().overflow_hidden().bg(page);
        if !launch.page {
            return Some(whole.children(intro).into_any_element());
        }
        if let Some(at) = tossed {
            let t = held().unwrap_or(at.elapsed().as_secs_f32()).min(greeter::LANDED);
            window.request_animation_frame();
            let to = Setting::at(Step::Look, window);
            let fallen = greeter::fallen(t, to.edge, window);
            greeter.update(cx, |greeter, _| greeter.toss(t, to));
            let coming = self.first_run_arriving(fallen, window, cx);
            // The page they came from, on its way out over the questions.
            let left = 1. - (t / 0.18).min(1.);
            let leaving = (left > 0.).then(|| {
                let old = self.first_launch_body(Entrance::NONE, window, cx);
                div().absolute().top_0().left_0().h_full().w(px(frame::column_width(window))).overflow_hidden().opacity(left).child(old)
            });
            return Some(whole.occlude().child(coming).children(leaving).child(greeter).child(div().absolute().inset_0().occlude()).into_any_element());
        }
        let entrance = launch.entrance();
        let body = self.first_launch_body(entrance, window, cx);
        let keys = cx.listener(|this, event: &KeyDownEvent, window, cx| this.first_launch_key(event, window, cx));
        Some(whole.track_focus(&focus).on_key_down(keys).child(body).when(entrance.framed, |whole| whole.child(AnyView::from(greeter).cached(whole_window))).children(intro).into_any_element())
    }

    // The page itself: the accounts here, or signing in.
    fn first_launch_body(&mut self, entrance: Entrance, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(launch) = &self.first_launch else { return div().into_any_element() };
        if launch.choosing {
            return self.accounts_page(entrance, window, cx);
        }
        let page = match (&launch.going, &self.status) {
            (Some(going), _) => going.page.clone(),
            (None, Status::SignedOut(page)) => page.clone(),
            (None, Status::Connecting | Status::Online | Status::Reconnecting | Status::Stopped) => Login::Preparing,
        };
        let (away, greeter) = (launch.going.is_some(), launch.greeter.clone());
        let mood = login::mood(&page, window, cx);
        // Told only of a change: reading the dog here would redraw the page on every frame of it.
        if launch.mood.replace(mood) != mood {
            greeter.update(cx, |greeter, _| greeter.mood = mood);
        }
        let look = login::Look { words: self.sign_in_words(), back: self.back_to_accounts(cx), entrance, dog: false, seat: launch.seat.clone(), away };
        login::render(&page, look, &self.updates.status, window, cx)
    }

    // Why it's asking, where it isn't the usual reason.
    pub(crate) fn sign_in_words(&self) -> login::Words {
        let Some(launch) = &self.first_launch else { return login::Words::default() };
        match &launch.again {
            Some(account) => login::Words { title: format!("Sign in again, {}", login::first_name(&account.name)).into(), why: "Discord signed this account out. Your servers and friends are all still there.".into() },
            None if !self.prefs.accounts.is_empty() => login::Words { title: "Add another account".into(), why: "Sign in to Discord with it. You can switch between accounts whenever you like.".into() },
            None => login::Words::default(),
        }
    }

    // The way to the password form and back keeps the page still.
    pub(crate) fn settle_first_launch(&mut self) {
        if let Some(launch) = &mut self.first_launch {
            launch.visit = None;
        }
    }
}

// The first row's face, as the page draws it in a 1200 by 760 window: its left, top, right and bottom.
#[cfg(debug_assertions)]
const DEMO_FACE: (f32, f32, f32, f32) = (46., 228., 90., 272.);

#[cfg(debug_assertions)]
impl Waffle {
    // A moment of it for the demo scenes: `intro`, or a page with these accounts, `signed_out` of them signed out.
    pub(crate) fn demo_first_launch(&mut self, intro: bool, signed_out: Vec<String>, cx: &mut Context<Self>) {
        let waffle = cx.entity().downgrade();
        let intro = intro.then(|| cx.new(|cx| Intro::new(waffle, true, cx)));
        self.first_launch = Some(self.new_first_launch(intro, signed_out, cx));
        self.wait_for_a_choice(cx);
    }

    // Goes in as the first of them, as if Discord had just answered (or, not `ready`, hadn't yet).
    pub(crate) fn demo_go_in(&mut self, ready: bool, cx: &mut Context<Self>) {
        let Some(first) = self.prefs.accounts.first().cloned() else { return };
        self.go_in(Some(first.id), Some(first.avatar.into()), Bounds::from_corners(gpui_kit::point(px(DEMO_FACE.0), px(DEMO_FACE.1)), gpui_kit::point(px(DEMO_FACE.2), px(DEMO_FACE.3))), cx);
        if ready {
            self.first_launch_ready(cx);
        }
    }
}
