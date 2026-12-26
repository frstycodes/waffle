// macOS: Waffle in the menu bar, as the Windows tray icon is: the waffle, or the mic and headphones while a call is
// muted or deafened, with the same menu. Off until turned on in Settings › Advanced.
use std::{cell::RefCell, sync::OnceLock};

use futures::{StreamExt, channel::mpsc};
use gpui_kit::App;
use objc2::{
    AllocAnyThread, define_class, msg_send,
    rc::Retained,
    runtime::{AnyClass, AnyObject, NSObject},
    sel,
};
use objc2_foundation::{NSData, NSSize, NSString};

use super::{CallState, act};
use crate::{Waffle, icons::Glyph};

const MARK: &str = include_str!("../../assets/brand/waffle-mark.svg");
const ICON_PT: f64 = 18.;
// NSVariableStatusItemLength.
const LENGTH: f64 = -1.;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Item {
    Open,
    Mute,
    Deafen,
    VoiceSettings,
    Updates,
    Quit,
}

impl Item {
    const ALL: [Item; 6] = [Item::Open, Item::Mute, Item::Deafen, Item::VoiceSettings, Item::Updates, Item::Quit];

    fn label(self, state: CallState) -> &'static str {
        match self {
            Item::Open => "Open Waffle",
            Item::Mute => state.mic_held.unwrap_or("Mute"),
            Item::Deafen => super::deafen_label(state),
            Item::VoiceSettings => "Open Voice & Video Settings",
            Item::Updates => "Check for Updates…",
            Item::Quit => "Quit Waffle",
        }
    }

    fn enabled(self, state: CallState) -> bool {
        !matches!((self, state.mic_held.is_some(), state.ears_held), (Item::Mute, true, _) | (Item::Deafen, _, true))
    }

    fn checked(self, state: CallState) -> bool {
        match self {
            Item::Mute => state.muted,
            Item::Deafen => state.deafened,
            _ => false,
        }
    }

    // A line above it.
    fn starts_group(self) -> bool {
        matches!(self, Item::Mute | Item::VoiceSettings | Item::Quit)
    }
}

static CLICKS: OnceLock<mpsc::UnboundedSender<Item>> = OnceLock::new();

thread_local! {
    // The status item and its menu's target, on the main thread that made them.
    static SHOWN: RefCell<Option<(Retained<AnyObject>, Retained<Target>)>> = const { RefCell::new(None) };
}

define_class!(
    // Where the menu's rows send their clicks; a row's tag is its place in `Item::ALL`.
    #[unsafe(super(NSObject))]
    #[name = "WaffleMenuBarTarget"]
    struct Target;

    impl Target {
        #[unsafe(method(picked:))]
        fn picked(&self, row: &AnyObject) {
            // SAFETY: the sender of a menu action is its NSMenuItem.
            let tag: isize = unsafe { msg_send![row, tag] };
            if let (Some(item), Some(clicks)) = (usize::try_from(tag).ok().and_then(|i| Item::ALL.get(i)), CLICKS.get()) {
                let _ = clicks.unbounded_send(*item);
            }
        }
    }
);

pub(super) fn show(on: bool, state: CallState, cx: &mut App) {
    if !on {
        if let Some((item, _)) = SHOWN.take() {
            // SAFETY: plain AppKit calls on the main thread, where gpui runs; the item came from this bar.
            unsafe {
                let bar: *mut AnyObject = msg_send![class("NSStatusBar"), systemStatusBar];
                let _: () = msg_send![bar, removeStatusItem: &*item];
            }
        }
        return;
    }
    listen(cx);
    SHOWN.with_borrow_mut(|shown| {
        // SAFETY: as above; every object is retained by the bar, the item or `SHOWN` before use ends.
        unsafe {
            let (item, target) = shown.get_or_insert_with(|| {
                let bar: *mut AnyObject = msg_send![class("NSStatusBar"), systemStatusBar];
                let item: Retained<AnyObject> = msg_send![bar, statusItemWithLength: LENGTH];
                (item, msg_send![Target::alloc(), init])
            });
            let button: *mut AnyObject = msg_send![&**item, button];
            if let (false, Some(image)) = (button.is_null(), image(state)) {
                let _: () = msg_send![button, setImage: &*image];
                let _: () = msg_send![button, setToolTip: &*NSString::from_str("Waffle")];
            }
            let _: () = msg_send![&**item, setMenu: &*menu(state, target)];
        }
    });
}

fn class(name: &str) -> &'static AnyClass {
    let name = std::ffi::CString::new(name).expect("a class name has no NUL");
    AnyClass::get(&name).expect("an AppKit class Waffle links")
}

fn face(state: CallState) -> Option<Glyph> {
    match (state.in_call, state.deafened || state.ears_held, state.muted || state.mic_held.is_some()) {
        (false, ..) => None,
        (true, true, _) => Some(Glyph::HeadphonesOff),
        (true, false, true) => Some(Glyph::MicOff),
        (true, false, false) => Some(Glyph::Mic),
    }
}

// Drawn from SVG as a template, so the bar inks it for its own light or dark. Its data is kept, not a bitmap.
fn image(state: CallState) -> Option<Retained<AnyObject>> {
    let svg = face(state).map_or_else(|| MARK.to_owned(), |glyph| glyph.svg().replace("currentColor", "black"));
    let data = NSData::with_bytes(svg.as_bytes());
    // SAFETY: NSImage reads the data while it's made; None when it can't.
    unsafe {
        let blank: *mut AnyObject = msg_send![class("NSImage"), alloc];
        let image: *mut AnyObject = msg_send![blank, initWithData: &*data];
        let image = Retained::from_raw(image)?;
        let _: () = msg_send![&*image, setSize: NSSize::new(ICON_PT, ICON_PT)];
        let _: () = msg_send![&*image, setTemplate: true];
        Some(image)
    }
}

// SAFETY: call on the main thread.
unsafe fn menu(state: CallState, target: &Target) -> Retained<AnyObject> {
    // SAFETY: the caller's; plain AppKit calls, each new object retained by the menu it's added to.
    unsafe {
        let menu: Retained<AnyObject> = msg_send![class("NSMenu"), new];
        let _: () = msg_send![&*menu, setAutoenablesItems: false];
        for (tag, item) in Item::ALL.into_iter().enumerate() {
            if item.starts_group() {
                let line: Retained<AnyObject> = msg_send![class("NSMenuItem"), separatorItem];
                let _: () = msg_send![&*menu, addItem: &*line];
            }
            let row: Retained<AnyObject> = msg_send![&*menu, addItemWithTitle: &*NSString::from_str(item.label(state)), action: sel!(picked:), keyEquivalent: &*NSString::from_str("")];
            let _: () = msg_send![&*row, setTarget: target];
            let _: () = msg_send![&*row, setTag: tag as isize];
            let _: () = msg_send![&*row, setEnabled: item.enabled(state)];
            let _: () = msg_send![&*row, setState: isize::from(item.checked(state))];
        }
        menu
    }
}

fn listen(cx: &mut App) {
    let (sender, mut clicks) = mpsc::unbounded();
    if CLICKS.set(sender).is_err() {
        return;
    }
    cx.spawn(async move |cx| {
        while let Some(item) = clicks.next().await {
            cx.update(|cx| match item {
                Item::Open => bring(None, cx),
                Item::Mute => act(cx, Waffle::toggle_mute),
                Item::Deafen => act(cx, Waffle::toggle_deafen),
                Item::VoiceSettings => bring(Some(crate::settings::Page::VoiceVideo), cx),
                Item::Updates => {
                    bring(None, cx);
                    crate::app_keys::update_main(cx, Waffle::check_for_updates);
                }
                Item::Quit => cx.quit(),
            });
        }
    })
    // lint-allow(detached-task): reads menu clicks for the life of the process; the sender is a static
    .detach();
}

// The main window forward, on `page` of Settings when there's one to open.
fn bring(page: Option<crate::settings::Page>, cx: &mut App) {
    let Some(main) = cx.try_global::<crate::restart::Main>().and_then(|m| m.0.upgrade()) else { return };
    cx.activate(true);
    let window = main.read(cx).main_window;
    window
        .update(cx, |_, window, cx| {
            window.activate_window();
            if let Some(page) = page.filter(|_| main.read(cx).me.is_some()) {
                main.update(cx, |this, cx| this.open_settings(page, window, cx));
            }
        })
        .ok();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_icon_follows_the_call() {
        let call = CallState { in_call: true, ..Default::default() };
        assert_eq!(face(CallState { muted: true, ..Default::default() }), None, "the waffle outside a call");
        assert_eq!(face(call), Some(Glyph::Mic));
        assert_eq!(face(CallState { muted: true, ..call }), Some(Glyph::MicOff));
        assert_eq!(face(CallState { muted: true, deafened: true, ..call }), Some(Glyph::HeadphonesOff));
        assert_eq!(face(CallState { mic_held: Some("Suppressed"), ..call }), Some(Glyph::MicOff));
    }

    #[test]
    fn what_a_moderator_holds_can_not_be_picked() {
        let held = CallState { in_call: true, mic_held: Some("Server Muted"), ..Default::default() };
        assert_eq!((Item::Mute.label(held), Item::Mute.enabled(held), Item::Deafen.enabled(held)), ("Server Muted", false, true));
        let held = CallState { ears_held: true, ..held };
        assert_eq!((Item::Deafen.label(held), Item::Deafen.enabled(held)), ("Server Deafened", false));
    }
}
