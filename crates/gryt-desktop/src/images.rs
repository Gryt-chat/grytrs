use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, LazyLock, Mutex, OnceLock};

use gpui::{Image, ImageFormat};

const CAP: usize = 4 * 1024 * 1024;

type Held = Arc<Mutex<HashMap<String, Option<Arc<Image>>>>>;

pub struct Images {
    held: Held,
    asked: Mutex<HashSet<String>>,
    unreadable: Arc<Mutex<HashMap<String, usize>>>,
    tx: Sender<String>,
}

static LOCAL: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Default::default);

pub fn allow_local(path: &str) {
    LOCAL.lock().expect("images").insert(path.to_string());
}

fn local_allowed(url: &str) -> bool {
    LOCAL.lock().expect("images").contains(url)
}

pub fn cache() -> &'static Images {
    static IMAGES: OnceLock<Images> = OnceLock::new();
    IMAGES.get_or_init(Images::new)
}

fn is_avif(content_type: &str, bytes: &[u8]) -> bool {
    content_type.split(';').next().unwrap_or("").trim() == "image/avif"
        || (bytes.len() > 12 && &bytes[4..8] == b"ftyp" && matches!(&bytes[8..12], b"avif" | b"avis"))
}

fn avif_as_pam(bytes: &[u8]) -> Option<Vec<u8>> {
    let picture = image::load_from_memory_with_format(bytes, image::ImageFormat::Avif)
        .map_err(|e| eprintln!("image    avif: {e}"))
        .ok()?
        .into_rgba8();
    let mut pam = format!("P7\nWIDTH {}\nHEIGHT {}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n", picture.width(), picture.height()).into_bytes();
    pam.extend_from_slice(picture.as_raw());
    Some(pam)
}

fn format_of(content_type: &str, bytes: &[u8]) -> Option<ImageFormat> {
    let mime = content_type.split(';').next().unwrap_or("").trim();
    let by_mime = match mime {
        "image/png" => Some(ImageFormat::Png),
        "image/jpeg" | "image/jpg" => Some(ImageFormat::Jpeg),
        "image/webp" => Some(ImageFormat::Webp),
        "image/gif" => Some(ImageFormat::Gif),
        "image/svg+xml" => Some(ImageFormat::Svg),
        "image/bmp" => Some(ImageFormat::Bmp),
        _ => None,
    };
    if by_mime.is_some() {
        return by_mime;
    }
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(ImageFormat::Png)
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some(ImageFormat::Jpeg)
    } else if bytes.starts_with(b"GIF8") {
        Some(ImageFormat::Gif)
    } else if bytes.len() > 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some(ImageFormat::Webp)
    } else if bytes.starts_with(b"<svg") || bytes.starts_with(b"<?xml") {
        Some(ImageFormat::Svg)
    } else {
        None
    }
}

impl Images {
    fn new() -> Self {
        let held: Held = Arc::new(Mutex::new(HashMap::new()));
        let unreadable: Arc<Mutex<HashMap<String, usize>>> = Arc::new(Mutex::new(HashMap::new()));
        let (tx, rx) = channel::<String>();
        let into = held.clone();
        let count = unreadable.clone();
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("runtime");
            while let Ok(url) = rx.recv() {
                let got = match url.strip_prefix(crate::sealed_files::PREFIX) {
                    Some(file_id) => rt.block_on(crate::sealed_files::fetch(file_id)),
                    None if local_allowed(&url) => std::fs::read(&url)
                        .map(|body| gryt_core::http::Response { status: 200, content_type: String::new(), retry_after: None, location: None, body })
                        .map_err(|e| gryt_core::http::Error(e.to_string())),
                    None => rt.block_on(gryt_core::http::get(&url, CAP)),
                };
                let image = match got {
                    Ok(r) if r.status == 200 && is_avif(&r.content_type, &r.body) => match avif_as_pam(&r.body) {
                        Some(pam) => Some(Arc::new(Image::from_bytes(ImageFormat::Pnm, pam))),
                        None => {
                            *count.lock().expect("images").entry("image/avif".into()).or_insert(0) += 1;
                            None
                        }
                    },
                    Ok(r) if r.status == 200 => {
                        let format = format_of(&r.content_type, &r.body);
                        if format.is_none() {
                            let mime = r
                                .content_type
                                .split(';')
                                .next()
                                .unwrap_or("")
                                .trim()
                                .to_string();
                            *count.lock().expect("images").entry(mime).or_insert(0) += 1;
                        }
                        format.map(|format| Arc::new(Image::from_bytes(format, r.body)))
                    }
                    Ok(r) => {
                        eprintln!("image    {} for {url}", r.status);
                        None
                    }
                    Err(e) => {
                        eprintln!("image    {e} for {url}");
                        None
                    }
                };
                into.lock().expect("images").insert(url, image);
                crate::wake();
            }
        });
        Self { held, asked: Mutex::new(HashSet::new()), unreadable, tx }
    }

    pub fn unreadable(&self) -> Vec<(String, usize)> {
        let mut out: Vec<(String, usize)> = self
            .unreadable
            .lock()
            .expect("images")
            .iter()
            .map(|(k, v)| (k.clone(), *v))
            .collect();
        out.sort_by(|a, b| b.1.cmp(&a.1));
        out
    }

    pub fn state(&self, url: &str) -> Option<&'static str> {
        let held = self.held.lock().expect("images");
        held.get(url).map(|slot| match slot {
            Some(image) => image.format.mime_type(),
            None => "failed",
        })
    }

    pub fn put(&self, url: &str, image: Arc<Image>) {
        self.held.lock().expect("images").insert(url.to_string(), Some(image));
    }

    pub fn loaded(&self) -> usize {
        self.held.lock().expect("images").len()
    }

    pub fn get(&self, url: &str) -> Option<Arc<Image>> {
        if let Some(slot) = self.held.lock().expect("images").get(url) {
            return slot.clone();
        }
        if self.asked.lock().expect("images").insert(url.to_string()) {
            let _ = self.tx.send(url.to_string());
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_avif_thumbnail_decodes_to_the_pixels_another_decoder_reads() {
        let bytes = include_bytes!("../testdata/avatar-thumb.avif");
        assert!(is_avif("", bytes));
        let pam = avif_as_pam(bytes).expect("decodes");
        let picture = image::load_from_memory_with_format(&pam, image::ImageFormat::Pnm).expect("PAM reads back").into_rgba8();
        assert_eq!(picture.dimensions(), (128, 128));
        for (x, y, want) in [(0, 0, [18, 19, 24]), (64, 64, [150, 143, 247]), (127, 127, [18, 19, 24]), (10, 100, [18, 19, 24])] {
            let got = picture.get_pixel(x, y).0;
            for c in 0..3 {
                assert!((got[c] as i32 - want[c]).abs() <= 2, "({x},{y}) {got:?} against {want:?}");
            }
            assert_eq!(got[3], 255);
        }
    }

    #[test]
    fn only_paths_the_app_staged_are_read_from_disk() {
        assert!(!local_allowed("/dev/zero"));
        allow_local("/tmp/staged.png");
        assert!(local_allowed("/tmp/staged.png"));
        assert!(!local_allowed("/tmp/other.png"));
    }

    #[test]
    fn the_content_type_picks_the_format() {
        assert_eq!(format_of("image/png", &[]), Some(ImageFormat::Png));
        assert_eq!(
            format_of("image/jpeg; charset=binary", &[]),
            Some(ImageFormat::Jpeg)
        );
        assert_eq!(format_of("text/plain", &[]), None);
    }

    #[test]
    fn magic_bytes_cover_a_server_that_does_not_say() {
        assert_eq!(
            format_of("application/octet-stream", b"\x89PNG\r\n\x1a\n rest"),
            Some(ImageFormat::Png)
        );
        assert_eq!(
            format_of("", &[0xff, 0xd8, 0xff, 0xe0]),
            Some(ImageFormat::Jpeg)
        );
        assert_eq!(format_of("", b"RIFF1234WEBPVP8 "), Some(ImageFormat::Webp));
        assert_eq!(format_of("", b"not an image"), None);
    }
}
