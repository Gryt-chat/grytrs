use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, AtomicU8, Ordering};
use std::sync::OnceLock;

use futures_lite::StreamExt;
use zbus::fdo;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

use super::{rules, Command, Item};

const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const ITEM_PATH: &str = "/StatusNotifierItem";
const MENU_PATH: &str = "/MenuBar";

static CONN: OnceLock<zbus::Connection> = OnceLock::new();
static REVISION: AtomicU32 = AtomicU32::new(1);
static ASK: AtomicU8 = AtomicU8::new(0);
const HIDE: u8 = 1;
const SHOW: u8 = 2;

type Pixmap = Vec<(i32, i32, Vec<u8>)>;

fn pixmap(name: &str) -> Pixmap {
    let Ok(picture) = image::load_from_memory(super::png(name)) else { return Vec::new() };
    let rgba = picture.to_rgba8();
    let argb = rgba.pixels().flat_map(|p| [p[3], p[0], p[1], p[2]]).collect();
    vec![(rgba.width() as i32, rgba.height() as i32, argb)]
}

struct Sni;

#[zbus::interface(name = "org.kde.StatusNotifierItem")]
impl Sni {
    #[zbus(property)]
    fn category(&self) -> &str {
        "Communications"
    }
    #[zbus(property)]
    fn id(&self) -> &str {
        "chat.gryt.rs"
    }
    #[zbus(property)]
    fn title(&self) -> &str {
        "Gryt"
    }
    #[zbus(property)]
    fn status(&self) -> &str {
        "Active"
    }
    #[zbus(property)]
    fn icon_name(&self) -> &str {
        ""
    }
    #[zbus(property)]
    fn icon_pixmap(&self) -> Pixmap {
        pixmap(rules::icon(&super::state()))
    }
    #[zbus(property)]
    fn tool_tip(&self) -> (String, Pixmap, String, String) {
        (String::new(), Vec::new(), rules::tooltip(&super::state()), String::new())
    }
    #[zbus(property)]
    fn item_is_menu(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn menu(&self) -> OwnedObjectPath {
        OwnedObjectPath::try_from(MENU_PATH).expect("menu path")
    }
    fn activate(&self, _x: i32, _y: i32) {
        super::run(Some(Command::ToggleWindow));
    }
    // KDE hands the tray click's token over before Activate.
    fn provide_xdg_activation_token(&self, token: String) {
        *crate::ACTIVATION_TOKEN.lock().expect("token") = Some(token);
    }
}

fn props(item: &Item) -> HashMap<&'static str, Value<'static>> {
    let mut p = HashMap::new();
    match item {
        Item::Separator => {
            p.insert("type", Value::from("separator"));
        }
        Item::Label(text) => {
            // dbusmenu reads a single underscore as a mnemonic.
            p.insert("label", Value::from(text.replace('_', "__")));
            p.insert("enabled", Value::from(false));
        }
        Item::Action { label, checked, .. } => {
            p.insert("label", Value::from(label.replace('_', "__")));
            if let Some(on) = checked {
                p.insert("toggle-type", Value::from("checkmark"));
                p.insert("toggle-state", Value::from(*on as i32));
            }
        }
    }
    p
}

fn items() -> Vec<Item> {
    rules::menu(&super::state(), super::window_visible())
}

struct Menu;

#[zbus::interface(name = "com.canonical.dbusmenu")]
impl Menu {
    #[zbus(property)]
    fn version(&self) -> u32 {
        3
    }
    #[zbus(property)]
    fn text_direction(&self) -> &str {
        "ltr"
    }
    #[zbus(property)]
    fn status(&self) -> &str {
        "normal"
    }
    #[zbus(property)]
    fn icon_theme_path(&self) -> Vec<String> {
        Vec::new()
    }

    fn get_layout(&self, parent_id: i32, _depth: i32, _names: Vec<String>) -> (u32, (i32, HashMap<&'static str, Value<'static>>, Vec<Value<'static>>)) {
        let revision = REVISION.load(Ordering::Relaxed);
        let all = items();
        if parent_id != 0 {
            let p = (parent_id as usize).checked_sub(1).and_then(|i| all.get(i)).map(props).unwrap_or_default();
            return (revision, (parent_id, p, Vec::new()));
        }
        let children = all.iter().enumerate().map(|(i, item)| Value::from((i as i32 + 1, props(item), Vec::<Value>::new()))).collect();
        (revision, (0, HashMap::from([("children-display", Value::from("submenu"))]), children))
    }

    fn get_group_properties(&self, ids: Vec<i32>, _names: Vec<String>) -> Vec<(i32, HashMap<&'static str, Value<'static>>)> {
        let all = items();
        ids.into_iter().filter_map(|id| (id as usize).checked_sub(1).and_then(|i| all.get(i)).map(|item| (id, props(item)))).collect()
    }

    fn get_property(&self, id: i32, name: String) -> fdo::Result<OwnedValue> {
        let all = items();
        let p = (id as usize).checked_sub(1).and_then(|i| all.get(i)).map(props).unwrap_or_default();
        p.get(name.as_str()).and_then(|v| v.try_to_owned().ok()).ok_or_else(|| fdo::Error::InvalidArgs(name))
    }

    fn event(&self, id: i32, event_id: String, _data: OwnedValue, _timestamp: u32) {
        if event_id != "clicked" {
            return;
        }
        let picked = (id as usize).checked_sub(1).and_then(|i| items().get(i).cloned());
        if let Some(Item::Action { command, .. }) = picked {
            super::run(Some(command));
        }
    }

    fn event_group(&self, events: Vec<(i32, String, OwnedValue, u32)>) -> Vec<i32> {
        for (id, event_id, data, timestamp) in events {
            self.event(id, event_id, data, timestamp);
        }
        Vec::new()
    }

    fn about_to_show(&self, _id: i32) -> bool {
        true
    }

    fn about_to_show_group(&self, _ids: Vec<i32>) -> (Vec<i32>, Vec<i32>) {
        (Vec::new(), Vec::new())
    }
}

async fn register(conn: &zbus::Connection) -> bool {
    let name = conn.unique_name().map(|n| n.to_string()).unwrap_or_default();
    let done = conn.call_method(Some(WATCHER), "/StatusNotifierWatcher", Some(WATCHER), "RegisterStatusNotifierItem", &name).await;
    if let Err(e) = &done {
        eprintln!("tray     no StatusNotifierWatcher: {e}");
    }
    done.is_ok()
}

async fn run() -> zbus::Result<()> {
    let conn = zbus::connection::Builder::session()?.serve_at(ITEM_PATH, Sni)?.serve_at(MENU_PATH, Menu)?.build().await?;
    let _ = CONN.set(conn.clone());
    let bus = fdo::DBusProxy::new(&conn).await?;
    let mut owners = bus.receive_name_owner_changed_with_args(&[(0, WATCHER)]).await?;
    if register(&conn).await {
        super::RUNNING.store(true, Ordering::Relaxed);
        println!("tray     up");
    }
    while let Some(change) = owners.next().await {
        let up = change.args().is_ok_and(|a| a.new_owner().is_some()) && register(&conn).await;
        super::RUNNING.store(up, Ordering::Relaxed);
        println!("tray     watcher {}", if up { "up" } else { "gone" });
    }
    Ok(())
}

pub fn start() {
    std::thread::spawn(|| {
        if let Err(e) = futures_lite::future::block_on(run()) {
            eprintln!("tray     no session bus: {e}");
        }
    });
}

pub fn changed() {
    let Some(conn) = CONN.get().cloned() else { return };
    let revision = REVISION.fetch_add(1, Ordering::Relaxed) + 1;
    let emitter = conn.clone();
    emitter
        .executor()
        .spawn(
            async move {
                let sni = "org.kde.StatusNotifierItem";
                let _ = conn.emit_signal(None::<()>, ITEM_PATH, sni, "NewIcon", &()).await;
                let _ = conn.emit_signal(None::<()>, ITEM_PATH, sni, "NewToolTip", &()).await;
                let _ = conn.emit_signal(None::<()>, MENU_PATH, "com.canonical.dbusmenu", "LayoutUpdated", &(revision, 0i32)).await;
            },
            "tray signals",
        )
        .detach();
}

pub fn hide() {
    ASK.store(HIDE, Ordering::Relaxed);
    super::VISIBLE.store(false, Ordering::Relaxed);
    crate::wake();
}

pub fn toggle() {
    if super::VISIBLE.load(Ordering::Relaxed) {
        hide();
    } else {
        ASK.store(SHOW, Ordering::Relaxed);
        crate::wake();
    }
}

pub fn apply(window: &mut gpui::Window) {
    match ASK.swap(0, Ordering::Relaxed) {
        HIDE => window.hide_window(),
        SHOW => {
            crate::activate(window);
            super::VISIBLE.store(true, Ordering::Relaxed);
        }
        _ if window.is_window_active() => super::VISIBLE.store(true, Ordering::Relaxed),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_items_carry_dbusmenu_properties() {
        let check = props(&Item::Action { label: "Mute".into(), command: Command::ToggleMute, checked: Some(true) });
        assert_eq!(check.get("toggle-type"), Some(&Value::from("checkmark")));
        assert_eq!(check.get("toggle-state"), Some(&Value::from(1i32)));
        assert_eq!(props(&Item::Separator).get("type"), Some(&Value::from("separator")));
        let label = props(&Item::Label("Voice \u{2014} my_server".into()));
        assert_eq!((label.get("label"), label.get("enabled")), (Some(&Value::from("Voice \u{2014} my__server")), Some(&Value::from(false))));
    }

    #[test]
    fn the_pixmap_is_argb() {
        let p = pixmap("tray-live");
        assert_eq!(p[0].2.len(), (p[0].0 * p[0].1 * 4) as usize);
    }
}
