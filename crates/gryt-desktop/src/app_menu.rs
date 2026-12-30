use gryt_core::lang::tr;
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
        if crate::linking::holds_quit() {
            return;
        }
        crate::tray::stop();
        cx.quit();
    });
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.on_action(|_: &About, _| about_panel());
    cx.on_action(|_: &Minimize, cx| on_window(cx, |w| w.minimize_window()));
    cx.on_action(|_: &Zoom, cx| on_window(cx, |w| w.zoom_window()));
    use crate::composer::{Copy, Cut, Paste, Redo, SelectAll, Undo};
    cx.set_menus([
        Menu::new("Gryt").items([
            MenuItem::action(tr("About Gryt"), About),
            MenuItem::separator(),
            MenuItem::os_submenu(tr("Services"), SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action(tr("Hide Gryt"), Hide),
            MenuItem::action(tr("Hide Others"), HideOthers),
            MenuItem::action(tr("Show All"), ShowAll),
            MenuItem::separator(),
            MenuItem::action(tr("Quit Gryt"), Quit),
        ]),
        Menu::new(tr("Edit")).items([
            MenuItem::os_action(tr("Undo"), Undo, OsAction::Undo),
            MenuItem::os_action(tr("Redo"), Redo, OsAction::Redo),
            MenuItem::separator(),
            MenuItem::os_action(tr("Cut"), Cut, OsAction::Cut),
            MenuItem::os_action(tr("Copy"), Copy, OsAction::Copy),
            MenuItem::os_action(tr("Paste"), Paste, OsAction::Paste),
            MenuItem::os_action(tr("Select All"), SelectAll, OsAction::SelectAll),
        ]),
        // macOS puts its own Enter Full Screen (⌃⌘F) in a menu named View.
        Menu::new(tr("View")),
        Menu::new(tr("Window")).items([MenuItem::action(tr("Minimize"), Minimize), MenuItem::action(tr("Zoom"), Zoom)]),
    ]);
}

fn on_window(cx: &mut App, f: impl FnOnce(&mut gpui::Window)) {
    if let Some(handle) = cx.active_window().or_else(|| cx.windows().into_iter().next()) {
        let _ = handle.update(cx, |_, window, _| f(window));
    }
}

fn about_panel() {
    #[cfg(target_os = "macos")]
    if let Some(mtm) = objc2::MainThreadMarker::new() {
        objc2_app_kit::NSApplication::sharedApplication(mtm).orderFrontStandardAboutPanel(None);
    }
}
