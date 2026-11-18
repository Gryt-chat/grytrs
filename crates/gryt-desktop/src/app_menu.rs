//! The menu bar Gryt has on macOS, which is Electron's default since Gryt sets none of its own:
//! the app menu, Edit, View and Window. Left out are what only a web page has (Reload, the
//! developer tools, page zoom) and Undo/Redo, which the composer doesn't have.

use gpui::{actions, App, KeyBinding, Menu, MenuItem, OsAction, SystemMenuType};

actions!(gryt_app, [About, Quit, Hide, HideOthers, ShowAll, Minimize, Zoom]);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-h", Hide, None),
        KeyBinding::new("alt-cmd-h", HideOthers, None),
        KeyBinding::new("cmd-m", Minimize, None),
    ]);
}

pub fn install(cx: &mut App) {
    cx.on_action(|_: &Quit, cx| {
        crate::tray::stop();
        cx.quit();
    });
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.on_action(|_: &About, _| about_panel());
    cx.on_action(|_: &Minimize, cx| on_window(cx, |w| w.minimize_window()));
    cx.on_action(|_: &Zoom, cx| on_window(cx, |w| w.zoom_window()));
    use crate::composer::{Copy, Cut, Paste, SelectAll};
    cx.set_menus([
        Menu::new("Gryt").items([
            MenuItem::action("About Gryt", About),
            MenuItem::separator(),
            MenuItem::os_submenu("Services", SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action("Hide Gryt", Hide),
            MenuItem::action("Hide Others", HideOthers),
            MenuItem::action("Show All", ShowAll),
            MenuItem::separator(),
            MenuItem::action("Quit Gryt", Quit),
        ]),
        Menu::new("Edit").items([
            MenuItem::os_action("Cut", Cut, OsAction::Cut),
            MenuItem::os_action("Copy", Copy, OsAction::Copy),
            MenuItem::os_action("Paste", Paste, OsAction::Paste),
            MenuItem::os_action("Select All", SelectAll, OsAction::SelectAll),
        ]),
        // macOS puts its own Enter Full Screen (⌃⌘F) in a menu named View.
        Menu::new("View"),
        Menu::new("Window").items([MenuItem::action("Minimize", Minimize), MenuItem::action("Zoom", Zoom)]),
    ]);
}

fn on_window(cx: &mut App, f: impl FnOnce(&mut gpui::Window)) {
    if let Some(handle) = cx.active_window().or_else(|| cx.windows().into_iter().next()) {
        let _ = handle.update(cx, |_, window, _| f(window));
    }
}

/// `role: "about"`: the standard panel with the app's name, version and icon.
fn about_panel() {
    #[cfg(target_os = "macos")]
    if let Some(mtm) = objc2::MainThreadMarker::new() {
        objc2_app_kit::NSApplication::sharedApplication(mtm).orderFrontStandardAboutPanel(None);
    }
}
