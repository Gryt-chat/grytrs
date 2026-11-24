//! `syncGoogleFonts` for the desktop: the faces a theme names and this machine lacks are fetched
//! from Google as TrueType, kept on disk, and handed to GPUI. Only while the setting is on.

use std::collections::HashSet;
use std::sync::atomic::Ordering;
use std::sync::{LazyLock, Mutex};

use gryt_core::theme::google_fonts as gf;

/// The families asked for last, so a theme that doesn't change asks once.
static WANTED: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// Font files fetched and not yet given to GPUI, with the families they're for.
static READY: Mutex<Vec<(Vec<String>, Vec<Vec<u8>>)>> = Mutex::new(Vec::new());
/// Families given to GPUI from Google this run, lower-cased.
pub static FETCHED: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Default::default);

fn cache(url: &str) -> Option<std::path::PathBuf> {
    // FNV-1a, so a file keeps its name between runs.
    let hash = url.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
    Some(crate::local_store::config_base()?.join("gryt-rs").join("fonts").join(format!("{hash:016x}.ttf")))
}

fn fetch(families: Vec<String>) {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
    // One family at a time, so one Google refuses doesn't stop the rest loading.
    let mut css = String::new();
    for family in &families {
        let ask = |weights| rt.block_on(gryt_core::http::get(&gf::css_url(family, weights), 1024 * 1024));
        let answer = match ask(true) {
            Ok(r) if r.status == 400 => ask(false),
            other => other,
        };
        match answer {
            Ok(r) if r.status == 200 => css.push_str(&String::from_utf8_lossy(&r.body)),
            Ok(r) => eprintln!("fonts    Google answered {} for {family}", r.status),
            Err(e) => eprintln!("fonts    {e}"),
        }
    }
    let mut files = Vec::new();
    for u in gf::font_urls(&css) {
        let path = cache(&u);
        if let Some(bytes) = path.as_ref().and_then(|p| std::fs::read(p).ok()) {
            files.push(bytes);
            continue;
        }
        match rt.block_on(gryt_core::http::get(&u, 16 * 1024 * 1024)) {
            Ok(r) if r.status == 200 => {
                if let Some(p) = &path {
                    crate::mls_desktop::write(p, &r.body);
                }
                files.push(r.body);
            }
            _ => eprintln!("fonts    couldn't fetch a face of {}", families.join(", ")),
        }
    }
    READY.lock().expect("fonts").push((families, files));
    crate::wake();
}

/// Each frame: asks for what the theme now names, and hands over what has arrived.
pub fn sync(window: &mut gpui::Window, cx: &mut gpui::App) {
    let arrived = std::mem::take(&mut *READY.lock().expect("fonts"));
    if !arrived.is_empty() {
        for (families, files) in arrived {
            let faces = files.into_iter().map(std::borrow::Cow::Owned).collect();
            if let Err(e) = cx.text_system().add_fonts(faces) {
                eprintln!("fonts    {e}");
                continue;
            }
            FETCHED.lock().expect("fonts").extend(families.iter().map(|f| f.to_lowercase()));
        }
        crate::appearance::know_fonts(window.text_system().all_font_names());
        cx.refresh_windows();
    }
    if !crate::appearance::GOOGLE_FONTS.load(Ordering::Relaxed) {
        return;
    }
    let fetched = FETCHED.lock().expect("fonts").clone();
    let wanted: Vec<String> = gf::families(&crate::appearance::theme_stacks())
        .into_iter()
        .filter(|f| !fetched.contains(&f.to_lowercase()) && !crate::appearance::on_machine(f))
        .collect();
    let mut last = WANTED.lock().expect("fonts");
    if wanted.is_empty() || *last == wanted {
        return;
    }
    *last = wanted.clone();
    std::thread::spawn(move || fetch(wanted));
}
