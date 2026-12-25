//! Away from the computer: Idle after ten minutes without input, "AFK" (so your phone gets the notifications) a
//! minute or so in, and the voice channel you left yourself in. One timer reads the system's idle time; nothing is
//! redrawn unless the answer changes.
use std::time::Duration;

use gpui_kit::{Context, Task};

use crate::{Waffle, part::Column};

const SAMPLE: Duration = Duration::from_secs(10);
const IDLE_AFTER: u64 = 10 * 60 * 1000;
// Idle this long, a call you aren't streaming or watching in is left.
const LEAVE_CALL_AFTER: u64 = 5 * 60 * 60 * 1000;
const STAGE_CHANNEL: u8 = 13;

#[derive(Default)]
pub(crate) struct Idle {
    watch: Watch,
    now: Away,
    // The move to the server's AFK channel was tried for this absence.
    moved: bool,
    timer: Option<Task<()>>,
    #[cfg(debug_assertions)]
    held: bool,
    // Puts your status back to Online when the time chosen for it is up.
    pub(crate) status_end: Option<Task<()>>,
}

impl Idle {
    pub(crate) fn is_idle(&self) -> bool {
        self.now.since > 0
    }

    pub(crate) fn is_afk(&self) -> bool {
        self.now.afk
    }

    // When you were last here, in Unix milliseconds; 0 while you are.
    pub(crate) fn since(&self) -> u64 {
        self.now.since
    }

    pub(crate) fn set_afk_timeout(&mut self, secs: u32) {
        self.watch.afk_after = u64::from(secs) * 1000;
    }

    // A demo scene doesn't follow whoever is at this computer: a long absence would leave its call.
    #[cfg(debug_assertions)]
    pub(crate) fn hold(&mut self) {
        self.held = true;
    }

    #[cfg(debug_assertions)]
    pub(crate) fn pretend_away(&mut self) {
        self.now = Away { since: 1, afk: true };
    }
}

// All times are Unix milliseconds.
struct Watch {
    last: u64,
    // When the screen locked. Until there's input after it, you're away however recent the last input was.
    held: Option<u64>,
    locked: bool,
    // Discord's "AFK timeout" setting; 0 means always.
    afk_after: u64,
}

impl Default for Watch {
    fn default() -> Self {
        Self { last: 0, held: None, locked: false, afk_after: 60_000 }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Away {
    // 0 while you're here.
    since: u64,
    afk: bool,
}

impl Watch {
    // `input`: when the system last saw any, None where it can't say (then you're never away).
    fn sample(&mut self, now: u64, input: Option<u64>, locked: bool) -> Away {
        if locked && !self.locked {
            self.held = Some(now);
        }
        self.locked = locked;
        let seen = input.unwrap_or(now);
        if self.held.is_none_or(|held| seen > held) {
            self.last = self.last.max(seen);
            self.held = None;
        }
        self.judge(now)
    }

    // Something only you being here explains: you're speaking.
    fn active(&mut self, now: u64) -> Away {
        self.last = now;
        self.held = None;
        self.judge(now)
    }

    fn judge(&self, now: u64) -> Away {
        let quiet = now.saturating_sub(self.last);
        let idle = quiet > IDLE_AFTER || self.locked;
        let afk = self.afk_after == 0 || self.held.is_some() || self.locked || quiet > self.afk_after.min(IDLE_AFTER);
        Away { since: if idle { self.last.max(1) } else { 0 }, afk }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum InVoice {
    Stay,
    Leave,
    Move(String),
}

#[derive(Clone, Copy)]
struct Seat<'a> {
    channel: &'a str,
    stage: bool,
    // Sharing a screen, or watching someone's.
    streaming: bool,
    // The server's AFK channel and its timeout in milliseconds.
    afk: Option<(&'a str, u64)>,
}

fn in_voice(quiet: u64, seat: &Seat<'_>) -> InVoice {
    if seat.streaming {
        return InVoice::Stay;
    }
    if quiet > LEAVE_CALL_AFTER {
        return InVoice::Leave;
    }
    match seat.afk {
        Some((afk, after)) if afk != seat.channel && after > 0 && quiet > after && !seat.stage => InVoice::Move(afk.to_owned()),
        _ => InVoice::Stay,
    }
}

impl Waffle {
    pub(crate) fn watch_idle(&mut self, cx: &mut Context<Self>) {
        if self.idle.timer.is_some() {
            return;
        }
        self.idle.timer = Some(cx.spawn(async move |this, cx| {
            while this.update(cx, |this, cx| this.sample_idle(cx)).is_ok() {
                cx.background_executor().timer(SAMPLE).await;
            }
        }));
    }

    pub(crate) fn sample_idle(&mut self, cx: &mut Context<Self>) {
        #[cfg(debug_assertions)]
        if self.idle.held {
            return;
        }
        let now = crate::store::now_ms();
        let away = self.idle.watch.sample(now, platform::quiet().map(|quiet| now.saturating_sub(quiet)), platform::locked());
        self.away_changed(away, cx);
        if self.idle.is_idle() {
            self.idle_in_voice(now, cx);
        } else {
            self.idle.moved = false;
        }
    }

    // You're speaking, so you're here whatever the keyboard says.
    pub(crate) fn heard_you(&mut self, cx: &mut Context<Self>) {
        let away = self.idle.watch.active(crate::store::now_ms());
        self.away_changed(away, cx);
    }

    fn away_changed(&mut self, away: Away, cx: &mut Context<Self>) {
        if away == self.idle.now {
            return;
        }
        let shown = self.live_status();
        self.idle.now = away;
        self.publish_presence();
        if shown != self.live_status() {
            self.redraw(Column::Nav, cx);
        }
    }

    fn idle_in_voice(&mut self, now: u64, cx: &mut Context<Self>) {
        let Some(call) = &self.call else { return };
        let guild = call.guild_id.as_ref().and_then(|id| self.guilds.iter().find(|g| &g.id == id));
        let afk = guild.and_then(|g| Some((g.afk_channel_id.as_deref()?, u64::from(g.afk_timeout) * 1000)));
        let seat = Seat { channel: &call.channel.id, stage: call.channel.raw_type == STAGE_CHANNEL, streaming: call.sharing.is_some() || call.watching.iter().any(|w| !w.ended()), afk };
        match in_voice(now.saturating_sub(self.idle.since()), &seat) {
            InVoice::Stay => {}
            InVoice::Leave => self.leave_voice(cx),
            InVoice::Move(to) if !self.idle.moved => {
                self.idle.moved = true;
                let to = guild.and_then(|g| Some((g.id.clone(), g.channels.iter().find(|c| c.id == to)?.clone())));
                if let Some((guild_id, channel)) = to {
                    self.enter_voice(Some(guild_id), channel, cx);
                }
            }
            InVoice::Move(_) => {}
        }
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use objc2_core_foundation::{CFDictionary, CFNumber, CFRetained, CFString, CFType};

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventSourceSecondsSinceLastEventType(state: i32, kind: u32) -> f64;
        fn CGSessionCopyCurrentDictionary() -> *mut CFDictionary<CFString, CFType>;
    }

    const COMBINED_SESSION: i32 = 0;
    const ANY_INPUT: u32 = !0;

    // Milliseconds since any key, click or pointer move.
    pub fn quiet() -> Option<u64> {
        // SAFETY: takes two plain values and returns a number.
        let secs = unsafe { CGEventSourceSecondsSinceLastEventType(COMBINED_SESSION, ANY_INPUT) };
        (secs.is_finite() && secs >= 0.).then_some((secs * 1000.) as u64)
    }

    pub fn locked() -> bool {
        // SAFETY: a Copy function: the dictionary it returns, if any, is ours to release.
        let session = unsafe { std::ptr::NonNull::new(CGSessionCopyCurrentDictionary()).map(|d| CFRetained::from_raw(d)) };
        let flag = session.and_then(|s| s.get(&CFString::from_static_str("CGSSessionScreenIsLocked")));
        flag.is_some_and(|flag| match flag.downcast_ref::<objc2_core_foundation::CFBoolean>() {
            Some(on) => on.as_bool(),
            None => flag.downcast_ref::<CFNumber>().and_then(|n| n.as_i32()) == Some(1),
        })
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use windows::Win32::{
        System::{
            StationsAndDesktops::{CloseDesktop, DESKTOP_CONTROL_FLAGS, DESKTOP_SWITCHDESKTOP, OpenInputDesktop},
            SystemInformation::GetTickCount,
        },
        UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
    };

    pub fn quiet() -> Option<u64> {
        let mut last = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        // SAFETY: `last` is a valid, sized LASTINPUTINFO for the length of the call.
        let read = unsafe { GetLastInputInfo(&mut last) }.as_bool();
        // Both count milliseconds in 32 bits and wrap together, every 49 days.
        read.then(|| u64::from(unsafe { GetTickCount() }.wrapping_sub(last.dwTime)))
    }

    // The lock screen has a desktop of its own, which this process may not open.
    pub fn locked() -> bool {
        // SAFETY: the handle, when one comes back, is closed straight away.
        unsafe {
            match OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_SWITCHDESKTOP) {
                Ok(desktop) => {
                    let _ = CloseDesktop(desktop);
                    false
                }
                Err(_) => true,
            }
        }
    }
}

// GAP: Linux has no one way to ask (X11's screensaver extension, or each Wayland compositor's own), so you never go
// idle there.
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod platform {
    pub fn quiet() -> Option<u64> {
        None
    }

    pub fn locked() -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: u64 = 1_000_000_000;
    const MINUTE: u64 = 60_000;

    fn here(at: u64) -> Watch {
        let mut watch = Watch::default();
        watch.sample(at, Some(at), false);
        watch
    }

    #[test]
    fn afk_comes_first_then_idle_and_input_ends_both() {
        let mut watch = here(START);
        assert_eq!(watch.sample(START + MINUTE / 2, Some(START), false), Away::default());
        assert_eq!(watch.sample(START + 2 * MINUTE, Some(START), false), Away { since: 0, afk: true });
        assert_eq!(watch.sample(START + 11 * MINUTE, Some(START), false), Away { since: START, afk: true }, "idle counts from the last input");
        let back = START + 12 * MINUTE;
        assert_eq!(watch.sample(back, Some(back), false), Away::default());
    }

    #[test]
    fn a_locked_screen_is_away_until_input_after_it() {
        let mut watch = here(START);
        assert_eq!(watch.sample(START + 1000, Some(START), true), Away { since: START, afk: true });
        let unlocked = watch.sample(START + 2000, Some(START), false);
        assert_eq!(unlocked, Away { since: 0, afk: true }, "unlocked, but nothing touched since");
        assert_eq!(watch.sample(START + 4000, Some(START + 3000), false), Away::default());
    }

    #[test]
    fn a_system_that_cant_say_never_idles_you() {
        let mut watch = here(START);
        assert_eq!(watch.sample(START + 60 * MINUTE, None, false), Away::default());
    }

    #[test]
    fn speaking_counts_as_being_here() {
        let mut watch = here(START);
        watch.sample(START + 11 * MINUTE, Some(START), false);
        assert_eq!(watch.active(START + 11 * MINUTE), Away::default());
        assert_eq!(watch.sample(START + 11 * MINUTE + 1, Some(START), false), Away::default(), "an older input doesn't undo it");
    }

    #[test]
    fn the_afk_timeout_follows_the_setting_but_never_passes_idle() {
        let mut watch = here(START);
        watch.afk_after = 60 * MINUTE;
        assert!(watch.sample(START + 11 * MINUTE, Some(START), false).afk);
        watch.afk_after = 0;
        assert!(watch.sample(START, Some(START), false).afk);
    }

    #[test]
    fn idle_in_voice_moves_to_the_afk_channel_then_leaves() {
        let seat = Seat { channel: "lounge", stage: false, streaming: false, afk: Some(("afk", 15 * MINUTE)) };
        assert_eq!(in_voice(14 * MINUTE, &seat), InVoice::Stay);
        assert_eq!(in_voice(16 * MINUTE, &seat), InVoice::Move("afk".into()));
        assert_eq!(in_voice(16 * MINUTE, &Seat { channel: "afk", ..seat }), InVoice::Stay);
        assert_eq!(in_voice(16 * MINUTE, &Seat { stage: true, ..seat }), InVoice::Stay);
        assert_eq!(in_voice(301 * MINUTE, &Seat { afk: None, ..seat }), InVoice::Leave);
        assert_eq!(in_voice(301 * MINUTE, &Seat { streaming: true, ..seat }), InVoice::Stay, "a stream keeps the call");
    }
}
