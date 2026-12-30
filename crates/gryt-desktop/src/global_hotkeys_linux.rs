use gryt_core::lang::tr;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{channel, Sender};
use std::sync::{Mutex, OnceLock};

use ashpd::desktop::global_shortcuts::{GlobalShortcuts, NewShortcut};
use ashpd::desktop::Session;
use futures_lite::future::block_on;
use futures_lite::StreamExt;

const IDS: [&str; 5] = ["mute", "deafen", "disconnect", "push-to-talk", "push-to-mute"];
static WANTED: Mutex<Vec<String>> = Mutex::new(Vec::new());
static WAKE: OnceLock<Sender<()>> = OnceLock::new();
static MISSING: Mutex<bool> = Mutex::new(false);

fn description(i: usize) -> &'static str {
    match i {
        3 => tr(gryt_core::push_to_talk::ROW_TITLE),
        4 => tr(gryt_core::push_to_talk::MUTE_ROW_TITLE),
        _ => tr(gryt_core::hotkeys::ACTIONS[i].1),
    }
}

fn shortcuts(combos: &[String]) -> Vec<NewShortcut> {
    combos
        .iter()
        .enumerate()
        .filter(|(i, c)| *i < IDS.len() && !c.is_empty())
        .map(|(i, c)| NewShortcut::new(IDS[i], description(i)).preferred_trigger(gryt_core::hotkeys::xdg_trigger(c).as_deref()))
        .collect()
}

pub fn set(combos: &[String]) {
    *WANTED.lock().expect("hotkeys") = combos.to_vec();
    if let Some(wake) = WAKE.get() {
        let _ = wake.send(());
    }
}

pub fn missing() -> bool {
    *MISSING.lock().expect("hotkeys")
}

fn fire(id: &str, down: bool) {
    if crate::hotkeys::listening().is_some() || crate::ptt_modal::open() {
        return;
    }
    let Some(i) = IDS.iter().position(|known| *known == id) else { return };
    super::EVENTS.lock().expect("hotkeys").push((i, down));
    crate::wake();
}

fn set_running(on: bool) {
    if super::RUNNING.swap(on, Ordering::Relaxed) != on {
        super::CHANGED.store(true, Ordering::Relaxed);
        crate::wake();
    }
}

async fn portal() -> Result<GlobalShortcuts, String> {
    const DESKTOP: &str = "org.freedesktop.portal.Desktop";
    let conn = ashpd::zbus::Connection::session().await.map_err(|e| e.to_string())?;
    let bus = ashpd::zbus::fdo::DBusProxy::new(&conn).await.map_err(|e| e.to_string())?;
    let running = bus.name_has_owner(DESKTOP.try_into().expect("bus name")).await.unwrap_or(false);
    if !running && !bus.list_activatable_names().await.unwrap_or_default().iter().any(|n| n.as_str() == DESKTOP) {
        return Err(format!("{DESKTOP} isn't on the session bus"));
    }
    if let Err(e) = ashpd::register_host_app_with_connection(conn.clone(), "chat.gryt.rs".parse().expect("app id")).await {
        eprintln!("hotkeys  the portal didn't take the app id: {e}");
    }
    GlobalShortcuts::with_connection(conn).await.map_err(|e| e.to_string())
}

async fn bind(portal: &GlobalShortcuts, combos: &[String]) -> ashpd::Result<(Session<GlobalShortcuts>, Vec<String>)> {
    let session = portal.create_session(Default::default()).await?;
    let bound = portal.bind_shortcuts(&session, &shortcuts(combos), None, Default::default()).await?.response()?;
    Ok((session, bound.shortcuts().iter().map(|b| format!("{}={}", b.id(), b.trigger_description())).collect()))
}

pub fn start() {
    let (wake, woken) = channel();
    if WAKE.set(wake).is_err() {
        return;
    }
    std::thread::spawn(move || {
        let portal = match block_on(portal()) {
            Ok(p) => p,
            Err(e) => {
                eprintln!("hotkeys  no GlobalShortcuts portal: {e}");
                *MISSING.lock().expect("hotkeys") = true;
                super::CHANGED.store(true, Ordering::Relaxed);
                crate::wake();
                return;
            }
        };
        let (Ok(mut down), Ok(mut up)) = (block_on(portal.receive_activated()), block_on(portal.receive_deactivated())) else { return };
        std::thread::spawn(move || block_on(async { while let Some(a) = down.next().await { fire(a.shortcut_id(), true) } }));
        std::thread::spawn(move || block_on(async { while let Some(d) = up.next().await { fire(d.shortcut_id(), false) } }));
        let mut session: Option<Session<GlobalShortcuts>> = None;
        let mut bound_for: Option<Vec<String>> = None;
        loop {
            // Waits out a burst, so the startup bindings and the push-to-talk mode a frame later bind once.
            std::thread::sleep(std::time::Duration::from_millis(500));
            while woken.try_recv().is_ok() {}
            let combos = WANTED.lock().expect("hotkeys").clone();
            if bound_for.as_ref() != Some(&combos) {
                if let Some(old) = session.take() {
                    let _ = block_on(old.close());
                }
                set_running(false);
                if !shortcuts(&combos).is_empty() {
                    match block_on(bind(&portal, &combos)) {
                        Ok((s, bound)) => {
                            println!("hotkeys  portal bound {}", bound.join(" "));
                            set_running(!bound.is_empty());
                            session = Some(s);
                        }
                        Err(e) => eprintln!("hotkeys  the portal refused the shortcuts: {e}"),
                    }
                }
                bound_for = Some(combos);
            }
            if woken.recv().is_err() {
                return;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_set_combos_are_bound() {
        let combos = ["Ctrl+KeyM", "", "Mouse4", "", "Ctrl+Shift+Space"].map(String::from);
        let bound = super::shortcuts(&combos);
        assert_eq!(bound.len(), 3);
        let text = format!("{bound:?}");
        assert!(text.contains("\"mute\"") && text.contains("CTRL+m") && text.contains("\"disconnect\"") && text.contains("CTRL+SHIFT+space"));
    }
}
