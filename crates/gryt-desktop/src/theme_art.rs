use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use gpui::{Image, ImageFormat};
use gryt_core::dm_theme::DmTheme;
use gryt_core::http::{Error, Response};
use gryt_core::packs::{self, Server};

pub use gryt_core::dm_theme_art::PREFIX;

static PREVIEWS: LazyLock<Mutex<HashMap<String, Arc<Image>>>> = LazyLock::new(Default::default);
// The id of the theme the open chat wears when it isn't your own, and the server it was met on.
static MET: Mutex<Option<(String, Server)>> = Mutex::new(None);
static CHANGED: LazyLock<Mutex<HashMap<String, Instant>>> = LazyLock::new(Default::default);
static NEW_INDEX: AtomicBool = AtomicBool::new(false);

pub fn open() {
    if let Some(root) = crate::local_store::root() {
        packs::open_client(&root.join("gryt-rs").join("packs"));
    }
}

fn arrived() {
    NEW_INDEX.store(true, Ordering::Relaxed);
    crate::wake();
}

pub fn look_for_new() {
    packs::refresh_soon(packs::HOUR, arrived);
}

pub fn sync(cx: &mut gpui::App) {
    if NEW_INDEX.swap(false, Ordering::Relaxed) {
        crate::appearance::refresh();
        cx.refresh_windows();
    }
    packs::refresh_soon(packs::DAY, arrived);
}

pub fn met(theme: Option<&DmTheme>, own: bool, s: &crate::Shared) {
    if theme.is_some_and(gryt_core::dm_theme_art::unheard_of) {
        look_for_new();
    }
    *MET.lock().expect("met theme") = theme.filter(|_| !own).map(|d| (d.id.clone(), Server { host: s.host.clone(), secure: s.secure, access: s.file_access.clone() }));
}

fn server_for(url: &str) -> Option<Server> {
    let met = MET.lock().expect("met theme");
    let (id, server) = met.as_ref()?;
    let file = url.rsplit('/').next()?;
    (file.strip_prefix(id.as_str()).is_some_and(|side| side.starts_with("-light.") || side.starts_with("-dark."))).then(|| server.clone())
}

pub fn server_changed(host: &str) {
    CHANGED.lock().expect("server themes").insert(host.into(), Instant::now());
}

// Everybody online sees a server's new theme at once, so they spread out over ten seconds.
pub fn hold_back(url: &str) -> Duration {
    let Some(server) = server_for(url) else { return Duration::ZERO };
    let changed = CHANGED.lock().expect("server themes").get(&server.host).is_some_and(|at| at.elapsed() < Duration::from_secs(10));
    if changed { Duration::from_millis(crate::now_ms() as u64 % 10_000) } else { Duration::ZERO }
}

pub fn preview(url: &str) -> Option<Arc<Image>> {
    let file = packs::current().file(url)?;
    let mut held = PREVIEWS.lock().expect("theme previews");
    if let Some(image) = held.get(&file.sha256) {
        return Some(image.clone());
    }
    let image = Arc::new(Image::from_bytes(ImageFormat::Webp, gryt_core::dm_theme_art::preview(url, &file.sha256)?.into_owned()));
    held.insert(file.sha256.clone(), image.clone());
    Some(image)
}

pub async fn fetch(url: &str) -> Result<Response, Error> {
    let body = packs::picture(url, server_for(url).as_ref()).await.map_err(Error)?;
    Ok(Response { status: 200, content_type: "image/webp".into(), retry_after: None, location: None, body })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_theme_somebody_else_picked_is_asked_of_its_server() {
        let mut s = crate::Shared { host: "chat.example".into(), ..Default::default() };
        s.file_access = gryt_core::files::Access::Token("tok".into());
        let dunes = gryt_core::dm_theme::of_preset(gryt_core::dm_theme::preset("dunes").unwrap());
        let host = |url: &str| server_for(url).map(|s| s.host);
        met(Some(&dunes), false, &s);
        assert_eq!(host("theme-art:/art/dunes-dark.webp").as_deref(), Some("chat.example"));
        assert_eq!(host("theme-art:/thumbs/dunes-light.webp").as_deref(), Some("chat.example"));
        assert_eq!(host("theme-art:/art/whale-dark.webp"), None);
        assert_eq!(hold_back("theme-art:/art/dunes-dark.webp"), Duration::ZERO);
        server_changed("chat.example");
        assert!(hold_back("theme-art:/art/dunes-dark.webp") < Duration::from_secs(10));
        assert_eq!(hold_back("theme-art:/art/whale-dark.webp"), Duration::ZERO);
        met(Some(&dunes), true, &s);
        assert_eq!(host("theme-art:/art/dunes-dark.webp"), None);
    }
}
