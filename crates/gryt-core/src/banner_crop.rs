//! `bannerCrop.ts`: the profile banner's crop frame, as zoom over "cover" and the
//! picture's top-left in frame pixels, and which uploads get cropped at all.

/// The card's 320 by 164 at 3x, the box the server and media worker use too.
pub const BANNER_W: f64 = 960.0;
pub const BANNER_H: f64 = 492.0;
pub const MAX_ZOOM: f64 = 4.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Crop {
    pub zoom: f64,
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SourceRect {
    pub sx: f64,
    pub sy: f64,
    pub sw: f64,
    pub sh: f64,
}

/// `Math.min`: a NaN on either side wins, which `f64::min` would drop.
fn min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.min(b)
    }
}

fn max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}

/// The scale at which the picture just covers the frame.
pub fn cover_scale(img_w: f64, img_h: f64, frame_w: f64, frame_h: f64) -> f64 {
    max(frame_w / img_w, frame_h / img_h)
}

/// Zoom at least 1, and no edge of the picture pulled inside the frame.
pub fn clamp_crop(c: Crop, img_w: f64, img_h: f64, frame_w: f64, frame_h: f64) -> Crop {
    let zoom = min(MAX_ZOOM, max(1.0, c.zoom));
    let s = cover_scale(img_w, img_h, frame_w, frame_h) * zoom;
    Crop { zoom, x: min(0.0, max(frame_w - img_w * s, c.x)), y: min(0.0, max(frame_h - img_h * s, c.y)) }
}

/// Centred at cover.
pub fn initial_crop(img_w: f64, img_h: f64, frame_w: f64, frame_h: f64) -> Crop {
    let s = cover_scale(img_w, img_h, frame_w, frame_h);
    Crop { zoom: 1.0, x: (frame_w - img_w * s) / 2.0, y: (frame_h - img_h * s) / 2.0 }
}

/// Zooms about a frame point, so what's under the cursor stays under it.
#[allow(clippy::too_many_arguments)]
pub fn zoom_about(c: Crop, next_zoom: f64, px: f64, py: f64, img_w: f64, img_h: f64, frame_w: f64, frame_h: f64) -> Crop {
    let zoom = min(MAX_ZOOM, max(1.0, next_zoom));
    let k = zoom / c.zoom;
    clamp_crop(Crop { zoom, x: px - (px - c.x) * k, y: py - (py - c.y) * k }, img_w, img_h, frame_w, frame_h)
}

/// The part of the source picture the frame shows, in source pixels.
pub fn source_rect(c: Crop, img_w: f64, img_h: f64, frame_w: f64, frame_h: f64) -> SourceRect {
    let s = cover_scale(img_w, img_h, frame_w, frame_h) * c.zoom;
    SourceRect { sx: -c.x / s, sy: -c.y / s, sw: frame_w / s, sh: frame_h / s }
}

/// `isStillPicture`: PNG, JPEG and still WebP get cropped. `head` is the file's
/// first 21 bytes or fewer. `File.type` arrives lowercased, so this lowercases too.
pub fn is_still_picture(mime: &str, head: &[u8]) -> bool {
    let mime = mime.to_ascii_lowercase();
    if mime == "image/png" || mime == "image/jpeg" {
        return true;
    }
    if mime != "image/webp" {
        return false;
    }
    // Only VP8X can be animated, and it says so in its flags.
    head.get(12..16) != Some(b"VP8X") || head.get(20).copied().unwrap_or(0) & 0x02 == 0
}
