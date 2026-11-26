//! `colour.ts`: sharp's `stats().dominant`, a 16-bin-per-channel histogram with alpha ignored.

use image::RgbaImage;

/// The fullest bin's centre, as `#rrggbb`. Ties go to the first bin in libvips' scan order.
pub fn dominant(img: &RgbaImage) -> Option<String> {
    if img.width() == 0 || img.height() == 0 {
        return None;
    }
    let mut hist = vec![0u32; 16 * 16 * 16];
    for px in img.pixels() {
        let (r, g, b) = (usize::from(px[0] >> 4), usize::from(px[1] >> 4), usize::from(px[2] >> 4));
        hist[(g * 16 + r) * 16 + b] += 1;
    }
    let mut best = 0;
    for (i, &n) in hist.iter().enumerate() {
        if n > hist[best] {
            best = i;
        }
    }
    let (g, r, b) = (best / 256, best / 16 % 16, best % 16);
    Some(format!("#{:02x}{:02x}{:02x}", r * 16 + 8, g * 16 + 8, b * 16 + 8))
}

#[cfg(test)]
mod tests {
    #[test]
    fn bin_centre() {
        let img = image::RgbaImage::from_pixel(4, 4, image::Rgba([255, 0, 100, 0]));
        assert_eq!(super::dominant(&img).as_deref(), Some("#f80868"));
    }
}
