//! Each person's owl, drawn once from `gryt_core::owl` and kept.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

fn cache() -> &'static Mutex<HashMap<String, Arc<gpui::Image>>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Arc<gpui::Image>>>> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}

/// A server's generated icon: DiceBear's Planets, seeded on its name.
pub fn for_server(name: &str) -> Arc<gpui::Image> {
    let mut held = cache().lock().expect("owl cache");
    held.entry(format!("server:{name}"))
        .or_insert_with(|| {
            Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Svg, gryt_core::planets::svg(name).into_bytes()))
        })
        .clone()
}

/// The owl for this nickname, or nothing for a blank one.
pub fn for_name(nickname: &str) -> Option<Arc<gpui::Image>> {
    let seed = gryt_core::owl::avatar_seed(nickname)?;
    let mut held = cache().lock().expect("owl cache");
    Some(
        held.entry(seed.clone())
            .or_insert_with(|| {
                let svg = gryt_core::owl::svg(&seed, 256);
                Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Svg, svg.into_bytes()))
            })
            .clone(),
    )
}
