use std::collections::HashMap;
use std::sync::{Arc, LazyLock};

use gpui::{Image, ImageFormat};
use gryt_core::dm_theme_art::PICTURES;

pub use gryt_core::dm_theme_art::PREFIX;

static IMAGES: LazyLock<HashMap<String, Arc<Image>>> = LazyLock::new(|| {
    let webp = |bytes: &[u8]| Arc::new(Image::from_bytes(ImageFormat::Webp, bytes.to_vec()));
    PICTURES.into_iter().flat_map(|(file, whole, small)| [(format!("/art/{file}"), webp(whole)), (format!("/thumbs/{file}"), webp(small))]).collect()
});

pub fn image(path: &str) -> Option<Arc<Image>> {
    IMAGES.get(path).cloned()
}
