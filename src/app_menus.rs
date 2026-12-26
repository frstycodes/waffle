// The macOS menu bar. Its shortcuts come from the key bindings, so a menu and its key can't disagree.
use gpui_kit::{App, Menu, MenuItem, OsAction, SystemMenuType, Window, actions, component::input};

use crate::{
    Waffle,
    app_keys::{AddServer, OpenSettings, Quit, ResetZoom, Restart, ZoomIn, ZoomOut},
    shortcuts::{GetHelp, NewGroup, OpenQuickSwitcher, ToggleCombos},
};

actions!(waffle, [CheckForUpdates, HideWaffle, HideOthers, ShowAll, Minimize, ZoomWindow, ToggleFullScreen]);

pub(crate) fn init(cx: &mut App) {
    cx.on_action(|_: &CheckForUpdates, cx| crate::app_keys::update_main(cx, Waffle::check_for_updates));
    cx.on_action(|_: &HideWaffle, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.on_action(|_: &Minimize, cx| front_window(cx, |window| window.minimize_window()));
    cx.on_action(|_: &ZoomWindow, cx| front_window(cx, |window| window.zoom_window()));
    cx.on_action(|_: &ToggleFullScreen, cx| front_window(cx, |window| window.toggle_fullscreen()));
    cx.bind_keys([
        gpui_kit::KeyBinding::new("cmd-h", HideWaffle, None),
        gpui_kit::KeyBinding::new("cmd-alt-h", HideOthers, None),
        gpui_kit::KeyBinding::new("cmd-m", Minimize, None),
        gpui_kit::KeyBinding::new("ctrl-cmd-f", ToggleFullScreen, None),
    ]);
    cx.set_menus(menus());
}

// The action's window is checked out of the app while the action runs, so what it asks for waits until it's back.
fn front_window(cx: &mut App, act: fn(&mut Window)) {
    cx.defer(move |cx| {
        let Some(window) = cx.active_window() else { return };
        window.update(cx, |_, window, _| act(window)).ok();
    });
}

fn menus() -> Vec<Menu> {
    let line = MenuItem::separator;
    vec![
        Menu::new("Waffle").items([
            MenuItem::action("Check for Updates\u{2026}", CheckForUpdates),
            line(),
            MenuItem::action("Settings\u{2026}", OpenSettings),
            line(),
            MenuItem::os_submenu("Services", SystemMenuType::Services),
            line(),
            MenuItem::action("Hide Waffle", HideWaffle),
            MenuItem::action("Hide Others", HideOthers),
            MenuItem::action("Show All", ShowAll),
            line(),
            MenuItem::action("Restart Waffle", Restart),
            MenuItem::action("Quit Waffle", Quit),
        ]),
        Menu::new("File").items([MenuItem::action("Create or Join a Server", AddServer), MenuItem::action("Create a Private Group", NewGroup), line(), MenuItem::action("Find or Start a Conversation", OpenQuickSwitcher)]),
        Menu::new("Edit").items([
            MenuItem::os_action("Undo", input::Undo, OsAction::Undo),
            MenuItem::os_action("Redo", input::Redo, OsAction::Redo),
            line(),
            MenuItem::os_action("Cut", input::Cut, OsAction::Cut),
            MenuItem::os_action("Copy", input::Copy, OsAction::Copy),
            MenuItem::os_action("Paste", input::Paste, OsAction::Paste),
            MenuItem::os_action("Select All", input::SelectAll, OsAction::SelectAll),
        ]),
        Menu::new("View").items([
            MenuItem::action("Actual Size", ResetZoom),
            MenuItem::action("Zoom In", ZoomIn),
            MenuItem::action("Zoom Out", ZoomOut),
            line(),
            MenuItem::action("Toggle Full Screen", ToggleFullScreen),
        ]),
        Menu::new("Window").items([MenuItem::action("Minimize", Minimize), MenuItem::action("Zoom", ZoomWindow)]),
        Menu::new("Help").items([MenuItem::action("Discord Help", GetHelp), MenuItem::action("Keyboard Combos", ToggleCombos)]),
    ]
}
