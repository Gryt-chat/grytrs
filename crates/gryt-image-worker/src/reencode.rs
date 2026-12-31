use image::codecs::avif::{AvifEncoder, ColorSpace};
use image::{ExtendedColorType, ImageEncoder, RgbaImage};

use crate::decode::{self, err};
use crate::{colour, pixels, webp_anim};

pub const MAX_QUARANTINE_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_ANIMATED_FRAMES: usize = 300;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Use {
    Upload,
    Banner,
    Avatar,
    Emoji,
    Preview,
    Background,
}

struct Profile {
    prefix: &'static str,
    cover: bool,
    width: u32,
    height: u32,
    animated_max: u32,
    thumb: Option<(u32, Option<u32>)>,
}

impl Use {
    pub const ALL: [Use; 6] = [Use::Upload, Use::Banner, Use::Avatar, Use::Emoji, Use::Preview, Use::Background];

    pub fn name(self) -> &'static str {
        match self {
            Use::Upload => "upload",
            Use::Banner => "banner",
            Use::Avatar => "avatar",
            Use::Emoji => "emoji",
            Use::Preview => "preview",
            Use::Background => "background",
        }
    }

    pub fn parse(s: &str) -> Option<Use> {
        Use::ALL.into_iter().find(|u| u.name() == s)
    }

    fn profile(self) -> Profile {
        match self {
            Use::Upload => Profile { prefix: "uploads", cover: false, width: 4096, height: 4096, animated_max: 1024, thumb: Some((320, None)) },
            Use::Banner => Profile { prefix: "banners", cover: false, width: 960, height: 1260, animated_max: 960, thumb: Some((480, None)) },
            Use::Avatar => Profile { prefix: "avatars", cover: true, width: 256, height: 256, animated_max: 256, thumb: Some((128, Some(128))) },
            Use::Emoji => Profile { prefix: "emojis", cover: false, width: 512, height: 128, animated_max: 512, thumb: None },
            Use::Preview => Profile { prefix: "link-previews", cover: false, width: 1280, height: 720, animated_max: 720, thumb: None },
            Use::Background => Profile { prefix: "backgrounds", cover: false, width: 2560, height: 1440, animated_max: 0, thumb: None },
        }
    }
}

pub fn use_of_key(key: &str) -> Option<Use> {
    [("quarantine/banners/", Use::Banner), ("quarantine/avatars/", Use::Avatar), ("quarantine/emojis/", Use::Emoji), ("quarantine/uploads/", Use::Upload), ("quarantine/link-previews/", Use::Preview), ("quarantine/backgrounds/", Use::Background)]
        .into_iter()
        .find(|(p, _)| key.starts_with(p))
        .map(|(_, u)| u)
}

pub fn output_keys(u: Use, file_id: &str, ext: &str, thumb_ext: &str) -> (String, String) {
    (format!("{}/{file_id}.{ext}", u.profile().prefix), format!("thumbnails/{file_id}.{thumb_ext}"))
}

#[derive(Debug)]
pub struct Reencoded {
    pub body: Vec<u8>,
    pub mime: &'static str,
    pub ext: &'static str,
    pub width: u32,
    pub height: u32,
    pub animated: bool,
    pub thumb: Option<Vec<u8>>,
    pub thumb_px: Option<u32>,
    pub colour: Option<String>,
    pub palette: Option<Vec<colour::Point>>,
}

// ravif's quality scale runs below sharp's: 75/85/90 here match the TS worker's sharp 50/60/75 in PSNR.
pub fn avif(img: &RgbaImage, quality: u8, effort: u8) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let enc = AvifEncoder::new_with_speed_quality(&mut out, 10u8.saturating_sub(effort).clamp(1, 10), quality).with_colorspace(ColorSpace::Bt709);
    enc.write_image(img.as_raw(), img.width(), img.height(), ExtendedColorType::Rgba8).map_err(err)?;
    Ok(out)
}

pub fn animated(mut frames: Vec<(RgbaImage, u32)>, u: Use) -> Result<Reencoded, String> {
    let body = webp_anim::encode(&frames)?;
    finish(body, frames.swap_remove(0).0, true, u)
}

fn finish(body: Vec<u8>, picture: RgbaImage, animated: bool, u: Use) -> Result<Reencoded, String> {
    let (width, height) = picture.dimensions();
    let colour = colour::dominant(&picture);
    let palette = matches!(u, Use::Preview | Use::Background).then(|| colour::palette(&picture));
    let thumb = u.profile().thumb;
    Ok(Reencoded {
        body,
        mime: if animated { "image/webp" } else { "image/avif" },
        ext: if animated { "webp" } else { "avif" },
        width,
        height,
        animated,
        thumb: thumb.map(|(tw, th)| avif(&pixels::fit(picture, tw, th, true, th.is_none()), 75, 2)).transpose()?,
        thumb_px: thumb.map(|(w, _)| w),
        colour,
        palette,
    })
}

pub fn reencode(bytes: &[u8], u: Use) -> Result<Reencoded, String> {
    if bytes.is_empty() || bytes.len() > MAX_QUARANTINE_BYTES {
        return Err("File is empty or too large to process".into());
    }
    let p = u.profile();
    let fmt = decode::format(bytes)?;
    let mut still = None;
    let mut frames = Vec::new();
    let animation = if p.animated_max > 0 { decode::frames(bytes, fmt)? } else { None };
    if let Some(mut it) = animation {
        let first = it.next().transpose()?;
        match it.next().transpose()? {
            // One WebP frame is a still to libvips, so its EXIF orientation counts.
            None if fmt == image::ImageFormat::WebP => {}
            None => still = first.map(|f| f.img),
            Some(second) => {
                let (bw, bh) = (p.width.min(p.animated_max), p.height.min(p.animated_max));
                let fit = |f: decode::Frame| (pixels::fit(f.img, bw, Some(bh), p.cover, !p.cover), f.delay_ms);
                frames.extend(first.into_iter().chain([second]).map(fit));
                for f in it.take(MAX_ANIMATED_FRAMES.saturating_sub(2)) {
                    frames.push(fit(f?));
                }
            }
        }
    }
    if !frames.is_empty() {
        return animated(frames, u);
    }
    let img = match still {
        Some(img) => img,
        None => {
            let mut s = decode::still(bytes, fmt, true)?;
            decode::to_srgb(&mut s.img, s.icc.as_deref());
            s.img
        }
    };
    let img = pixels::fit(img, p.width, Some(p.height), p.cover, !p.cover);
    finish(avif(&img, 85, 2)?, img, false, u)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut out = Vec::new();
        image::RgbImage::from_pixel(w, h, image::Rgb([200, 30, 30])).write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).unwrap();
        out
    }

    #[test]
    fn keys() {
        assert_eq!(use_of_key("quarantine/avatars/x"), Some(Use::Avatar));
        assert_eq!(use_of_key("uploads/x"), None);
        assert_eq!(use_of_key("quarantine/link-previews/x"), Some(Use::Preview));
        assert_eq!(use_of_key("quarantine/backgrounds/x"), Some(Use::Background));
        assert_eq!(output_keys(Use::Emoji, "f", "webp", "avif"), ("emojis/f.webp".into(), "thumbnails/f.avif".into()));
    }

    #[test]
    fn a_preview_fits_720p_without_growing() {
        let out = reencode(&png(1920, 1200), Use::Preview).unwrap();
        assert_eq!((out.mime, out.width, out.height, out.thumb.is_none()), ("image/avif", 1152, 720, true));
        assert_eq!(out.palette.unwrap()[0].colour, "#c81e1e");
        let small = reencode(&png(300, 200), Use::Preview).unwrap();
        assert_eq!((small.width, small.height), (300, 200));
        assert!(reencode(&png(300, 200), Use::Upload).unwrap().palette.is_none());
        let mut gif = Vec::new();
        let frames = (0..3).map(|_| image::Frame::new(image::RgbaImage::from_pixel(8, 8, image::Rgba([200, 30, 30, 255]))));
        image::codecs::gif::GifEncoder::new(&mut gif).encode_frames(frames).unwrap();
        let moving = reencode(&gif, Use::Preview).unwrap();
        assert_eq!((moving.mime, moving.animated, moving.palette.is_some()), ("image/webp", true, true));
    }

    #[test]
    fn avatar_is_cut_square() {
        let out = reencode(&png(300, 200), Use::Avatar).unwrap();
        assert_eq!((out.mime, out.width, out.height, out.thumb_px), ("image/avif", 256, 256, Some(128)));
        assert_eq!(out.colour.as_deref(), Some("#c81818"));
        let thumb = image::load_from_memory(&out.thumb.unwrap()).unwrap();
        assert_eq!((thumb.width(), thumb.height()), (128, 128));
    }

    #[test]
    fn refuses_what_it_cannot_read() {
        assert!(reencode(b"", Use::Upload).is_err());
        assert!(reencode(b"<svg xmlns='http://www.w3.org/2000/svg'/>", Use::Upload).unwrap_err().contains("svg"));
        let mut cut = png(64, 64);
        cut.truncate(cut.len() / 2);
        assert!(reencode(&cut, Use::Upload).is_err());
    }
}
