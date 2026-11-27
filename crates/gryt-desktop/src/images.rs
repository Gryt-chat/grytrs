//! Avatars and thumbnails, fetched once and held by URL.
//!
//! GPUI can load a remote image from a URI, but only through the `HttpClient`
//! the app installs, and the default one refuses every request. Installing
//! Zed's would mean reqwest and a second TLS stack, so the fetch goes through
//! `gryt_core::http` instead, on one background thread, and GPUI is handed the
//! bytes.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, OnceLock};

use gpui::{Image, ImageFormat};

/// An avatar is a thumbnail. 4 MB is far more than one needs and still small
/// enough that a wrong URL cannot eat the machine.
const CAP: usize = 4 * 1024 * 1024;

type Held = Arc<Mutex<HashMap<String, Option<Arc<Image>>>>>;

pub struct Images {
    /// None means it was asked for and did not come back, so it is not asked
    /// for again. A missing key means nobody has asked.
    held: Held,
    asked: Mutex<HashSet<String>>,
    /// Media types that came back and could not be decoded, with how many
    /// files each. Shown in the settings panel rather than only logged: a
    /// client quietly drawing initials for every avatar looks like a client
    /// with no avatars.
    unreadable: Arc<Mutex<HashMap<String, usize>>>,
    tx: Sender<String>,
}

/// One cache for the process, because it is keyed by URL and there is one app.
pub fn cache() -> &'static Images {
    static IMAGES: OnceLock<Images> = OnceLock::new();
    IMAGES.get_or_init(Images::new)
}

fn is_avif(content_type: &str, bytes: &[u8]) -> bool {
    content_type.split(';').next().unwrap_or("").trim() == "image/avif"
        || (bytes.len() > 12 && &bytes[4..8] == b"ftyp" && matches!(&bytes[8..12], b"avif" | b"avis"))
}

/// GPUI has no AVIF format. dav1d decodes it once, and the pixels go on as PAM, a header in
/// front of raw RGBA that GPUI's Netpbm path copies without decompressing anything.
fn avif_as_pam(bytes: &[u8]) -> Option<Vec<u8>> {
    let picture = image::load_from_memory_with_format(bytes, image::ImageFormat::Avif)
        .map_err(|e| eprintln!("image    avif: {e}"))
        .ok()?
        .into_rgba8();
    let mut pam = format!("P7\nWIDTH {}\nHEIGHT {}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n", picture.width(), picture.height()).into_bytes();
    pam.extend_from_slice(picture.as_raw());
    Some(pam)
}

/// The format from the Content-Type, falling back to the magic bytes. A server
/// that says `application/octet-stream` is common enough to be worth handling.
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
            // One at a time: a chat page asks for a dozen avatars at once and
            // they are all on the same server.
            while let Ok(url) = rx.recv() {
                let got = match url.strip_prefix(crate::sealed_files::PREFIX) {
                    Some(file_id) => rt.block_on(crate::sealed_files::fetch(file_id)),
                    // A file staged in the composer, not sent yet.
                    None if url.starts_with('/') => std::fs::read(&url)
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
                // The window only redraws when told, and a picture arriving
                // is a change to what it shows.
                crate::wake();
            }
        });
        Self { held, asked: Mutex::new(HashSet::new()), unreadable, tx }
    }

    /// Media types that arrived and could not be decoded, with a count each,
    /// worst first.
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

    /// The image if it is here. The first call for a URL asks for it and
    /// answers None, so the caller draws its fallback and the redraw the
    /// fetch wakes has the picture.
    /// What a fetch came to, without asking for one: the format GPUI got, `"failed"`, or none yet.
    pub fn state(&self, url: &str) -> Option<&'static str> {
        let held = self.held.lock().expect("images");
        held.get(url).map(|slot| match slot {
            Some(image) => image.format.mime_type(),
            None => "failed",
        })
    }

    /// A picture made here rather than fetched, such as the crop dialog's preview.
    pub fn put(&self, url: &str, image: Arc<Image>) {
        self.held.lock().expect("images").insert(url.to_string(), Some(image));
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

    /// A thumbnail a dev server wrote, against the pixels sharp (libheif and libaom) reads from it.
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
