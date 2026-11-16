//! `readableRoleColor` from `memberGroups.ts`: a role's colour pulled into a
//! lightness band the theme can read, its chroma capped. The TSX does it as
//! CSS, `oklch(from <colour> clamp(...) min(c, 0.16) h)`; this is that maths.

/// `READABLE_BAND`, measured against `--gryt-neutral-4`.
const DARK: (f64, f64) = (0.68, 0.95);
const LIGHT: (f64, f64) = (0.0, 0.48);
const MAX_CHROMA: f64 = 0.16;

fn to_linear(c: f64) -> f64 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn to_srgb(c: f64) -> f64 {
    if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

/// `#rrggbb` as OKLCH: lightness, chroma, hue in degrees.
pub fn oklch(rgb: u32) -> (f64, f64, f64) {
    let ch = |shift: u32| to_linear(((rgb >> shift) & 0xff) as f64 / 255.0);
    let (r, g, b) = (ch(16), ch(8), ch(0));
    let l = (0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b).cbrt();
    let m = (0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b).cbrt();
    let s = (0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b).cbrt();
    let big_l = 0.210_454_255_3 * l + 0.793_617_785 * m - 0.004_072_046_8 * s;
    let a = 1.977_998_495_1 * l - 2.428_592_205 * m + 0.450_593_709_9 * s;
    let bb = 0.025_904_037_1 * l + 0.782_771_766_2 * m - 0.808_675_766 * s;
    let hue = bb.atan2(a).to_degrees().rem_euclid(360.0);
    (big_l, (a * a + bb * bb).sqrt(), hue)
}

/// OKLCH back to `#rrggbb`, each channel clipped to the sRGB range.
pub fn from_oklch(big_l: f64, c: f64, hue: f64) -> u32 {
    let (a, b) = (c * hue.to_radians().cos(), c * hue.to_radians().sin());
    let l = (big_l + 0.396_337_777_4 * a + 0.215_803_757_3 * b).powi(3);
    let m = (big_l - 0.105_561_345_8 * a - 0.063_854_172_8 * b).powi(3);
    let s = (big_l - 0.089_484_177_5 * a - 1.291_485_548 * b).powi(3);
    let r = 4.076_741_662_1 * l - 3.307_711_591_3 * m + 0.230_969_929_2 * s;
    let g = -1.268_438_004_6 * l + 2.609_757_401_1 * m - 0.341_319_396_5 * s;
    let bl = -0.004_196_086_3 * l - 0.703_418_614_7 * m + 1.707_614_701 * s;
    let byte = |v: f64| (to_srgb(v).clamp(0.0, 1.0) * 255.0).round() as u32;
    (byte(r) << 16) | (byte(g) << 8) | byte(bl)
}

/// The clamped OKLCH, before it goes back to sRGB.
pub fn band(rgb: u32, dark: bool) -> (f64, f64, f64) {
    let (lo, hi) = if dark { DARK } else { LIGHT };
    let (l, c, h) = oklch(rgb);
    (l.clamp(lo, hi), c.min(MAX_CHROMA), h)
}

pub fn readable(rgb: u32, dark: bool) -> u32 {
    let (l, c, h) = band(rgb, dark);
    from_oklch(l, c, h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_in_gamut() {
        for rgb in [0x968ff8, 0x4ade80, 0x123456, 0xffffff, 0x000000] {
            let (l, c, h) = oklch(rgb);
            assert_eq!(from_oklch(l, c, h), rgb, "{rgb:06x}");
        }
    }

    #[test]
    fn a_light_colour_already_in_the_band_keeps_its_lightness() {
        let (l, _, _) = band(0xf8d17f, true);
        assert!((l - oklch(0xf8d17f).0).abs() < 1e-9);
    }
}
