//! `@gryt/ui`'s `memberCard/colour.ts`: the member card's colours, worked out
//! from what the member picked. `tests/card_colour_matches_gryt.rs` holds it
//! to what Gryt's own file gives for 26 picks.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Oklch {
    pub l: f64,
    pub c: f64,
    pub h: f64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pick {
    pub gradient: bool,
    pub c1: String,
    pub c2: String,
    pub angle: i64,
}

fn channels(hex: &str) -> [f64; 3] {
    let at = |i: usize| u8::from_str_radix(hex.get(i..i + 2).unwrap_or("00"), 16).unwrap_or(0) as f64 / 255.0;
    [at(1), at(3), at(5)]
}

fn to_linear(v: f64) -> f64 {
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

/// sRGB hex to OKLCH.
pub fn oklch(hex: &str) -> Oklch {
    let c = channels(hex).map(to_linear);
    let l = (0.4122214708 * c[0] + 0.5363325363 * c[1] + 0.0514459929 * c[2]).cbrt();
    let m = (0.2119034982 * c[0] + 0.6806995451 * c[1] + 0.1073969566 * c[2]).cbrt();
    let s = (0.0883024619 * c[0] + 0.2817188376 * c[1] + 0.6299787005 * c[2]).cbrt();
    let big_l = 0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s;
    let a = 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s;
    let b = 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s;
    let mut h = b.atan2(a) * 180.0 / std::f64::consts::PI;
    if h < 0.0 {
        h += 360.0;
    }
    Oklch { l: big_l, c: (a * a + b * b).sqrt(), h }
}

/// OKLCH to sRGB, clipped to the gamut, still linear.
pub fn ok_to_rgb(l: f64, c: f64, h: f64) -> [f64; 3] {
    let a = c * (h * std::f64::consts::PI / 180.0).cos();
    let b = c * (h * std::f64::consts::PI / 180.0).sin();
    let lc = (l + 0.3963377774 * a + 0.2158037573 * b).powi(3);
    let mc = (l - 0.1055613458 * a - 0.0638541728 * b).powi(3);
    let sc = (l - 0.0894841775 * a - 1.291485548 * b).powi(3);
    [
        4.0767416621 * lc - 3.3077115913 * mc + 0.2309699292 * sc,
        -1.2684380046 * lc + 2.6097574011 * mc - 0.3413193965 * sc,
        -0.0041960863 * lc - 0.7034186147 * mc + 1.707614701 * sc,
    ]
    .map(|v| v.clamp(0.0, 1.0))
}

/// WCAG relative luminance of a linear sRGB triple.
pub fn lum(rgb: &[f64; 3]) -> f64 {
    0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2]
}

pub fn contrast(y1: f64, y2: f64) -> f64 {
    (y1.max(y2) + 0.05) / (y1.min(y2) + 0.05)
}

/// `Math.round`.
fn js_round(n: f64) -> i64 {
    (n + 0.5).floor() as i64
}

pub fn hex_of(rgb: &[f64; 3]) -> String {
    let mut out = String::from("#");
    for &v in rgb {
        let x = if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
        out.push_str(&format!("{:02x}", js_round(x.clamp(0.0, 1.0) * 255.0)));
    }
    out
}

/// `top` over `under` at `alpha`, blended in sRGB as a browser composites it.
pub fn blend(under: &str, top: &str, alpha: f64) -> String {
    let (a, b) = (channels(under), channels(top));
    hex_of(&[0, 1, 2].map(|i| to_linear(a[i] * (1.0 - alpha) + b[i] * alpha)))
}

pub fn lum_of(hex: &str) -> f64 {
    lum(&channels(hex).map(to_linear))
}

/// `Number.prototype.toFixed`: a tie rounds up, where Rust's own rounds to
/// even, so it's worked out on the exact decimal value.
pub fn to_fixed(x: f64, digits: usize) -> String {
    if x < 0.0 {
        let s = to_fixed(-x, digits);
        return if s.chars().all(|c| c == '0' || c == '.') { s } else { format!("-{s}") };
    }
    let exact = format!("{x:.80}");
    let (int, frac) = exact.split_once('.').unwrap_or((&exact, ""));
    let mut digits_vec: Vec<u8> = int.bytes().chain(frac.bytes().take(digits)).map(|b| b - b'0').collect();
    if frac.as_bytes().get(digits).is_some_and(|b| *b >= b'5') {
        let mut i = digits_vec.len();
        loop {
            if i == 0 {
                digits_vec.insert(0, 1);
                break;
            }
            i -= 1;
            if digits_vec[i] == 9 {
                digits_vec[i] = 0;
            } else {
                digits_vec[i] += 1;
                break;
            }
        }
    }
    let s: String = digits_vec.iter().map(|d| (d + b'0') as char).collect();
    if digits == 0 {
        return s;
    }
    let (a, b) = s.split_at(s.len() - digits);
    format!("{a}.{b}")
}

/// A number as JavaScript prints it in a string, for the chroma constants.
fn js_num(x: f64) -> String {
    format!("{x}")
}

/// The game band lays the ink over the card at this strength.
pub const BAND_OVERLAY: f64 = 0.07;
/// Muted small text at 4.5:1, with room for a pattern over the card.
pub const CARD_CONTRAST_TARGET: f64 = 5.0;
/// Muted text on the game band, which has no pattern under it.
pub const BAND_CONTRAST_TARGET: f64 = 4.6;

/// `CARD_INKS`: (ink, muted) as OKLCH lightness and chroma.
const DARK_INKS: [[f64; 2]; 2] = [[0.2, 0.02], [0.38, 0.03]];
const LIGHT_INKS: [[f64; 2]; 2] = [[0.99, 0.005], [0.86, 0.02]];

#[derive(Debug, Clone, Copy)]
struct Settled {
    l: f64,
    moved: f64,
    y: f64,
}

struct End {
    hex: String,
    s: Settled,
}

/// `settle`: moves one colour's lightness a step at a time until `ok` passes.
fn settle(k: Oklch, dark: bool, ok: &dyn Fn(&str) -> bool, from: f64) -> End {
    let mut l = from;
    let c = k.c.min(0.2);
    for _ in 0..100 {
        if ok(&hex_of(&ok_to_rgb(l, c, k.h))) {
            break;
        }
        l = if dark { (l + 0.01).min(0.995) } else { (l - 0.01).max(0.02) };
    }
    let rgb = ok_to_rgb(l, c, k.h);
    End { hex: hex_of(&rgb), s: Settled { l, moved: (l - k.l).abs(), y: lum(&rgb) } }
}

#[derive(Debug, Clone, PartialEq)]
pub struct FullColours {
    pub dark: bool,
    pub hue: i64,
    pub ink: String,
    pub muted: String,
    pub bg: String,
    pub mid: String,
    pub raw: String,
    pub worst: f64,
    pub ends: [String; 2],
    pub ink_hex: String,
    pub muted_hex: String,
}

/// `fullColours`: the whole card in the member's colours, with whichever ink
/// moves the pick least.
pub fn full_colours(col: &Pick) -> FullColours {
    let k1 = oklch(&col.c1);
    let k2 = oklch(if col.gradient { &col.c2 } else { &col.c1 });
    let h = if k1.c < 0.02 && k2.c >= 0.02 { k2.h } else { k1.h };
    let try_ink = |dark: bool| {
        let d = if dark { DARK_INKS } else { LIGHT_INKS };
        let ink_hex = hex_of(&ok_to_rgb(d[0][0], d[0][1], h));
        let muted_y = lum(&ok_to_rgb(d[1][0], d[1][1], h));
        let ok = |hex: &str| {
            contrast(lum_of(hex), muted_y) >= CARD_CONTRAST_TARGET
                && contrast(lum_of(&blend(hex, &ink_hex, BAND_OVERLAY)), muted_y) >= BAND_CONTRAST_TARGET
        };
        let mut a = settle(k1, dark, &ok, k1.l);
        let mut b = settle(k2, dark, &ok, k2.l);
        // A gradient's middle is a colour too; nudge both ends until it passes.
        let mut i = 0;
        while i < 100 && !ok(&blend(&a.hex, &b.hex, 0.5)) {
            let step = if dark { 0.01 } else { -0.01 };
            a = settle(k1, dark, &|_| true, (a.s.l + step).clamp(0.02, 0.995));
            b = settle(k2, dark, &|_| true, (b.s.l + step).clamp(0.02, 0.995));
            i += 1;
        }
        a.s.moved = (a.s.l - k1.l).abs();
        b.s.moved = (b.s.l - k2.l).abs();
        let cost = a.s.moved + b.s.moved;
        (dark, a, b, cost, d)
    };
    let pick_d = try_ink(true);
    let pick_l = try_ink(false);
    let (dark, a, b, _, d) = if pick_d.3 <= pick_l.3 { pick_d } else { pick_l };
    let css = |v: [f64; 2]| format!("oklch({}% {} {})", to_fixed(v[0] * 100.0, 1), js_num(v[1]), to_fixed(h, 1));
    let muted_y = lum(&ok_to_rgb(d[1][0], d[1][1], h));
    let mid = blend(&a.hex, &b.hex, 0.5);
    let (bg, raw) = if col.gradient {
        (
            format!("linear-gradient({}deg, {}, {})", col.angle, a.hex, b.hex),
            format!("linear-gradient({}deg, {}, {})", col.angle, col.c1, col.c2),
        )
    } else {
        (format!("linear-gradient({}, {})", a.hex, a.hex), format!("linear-gradient({}, {})", col.c1, col.c1))
    };
    FullColours {
        dark,
        hue: js_round(h),
        ink: css(d[0]),
        muted: css(d[1]),
        bg,
        mid: if col.gradient { mid.clone() } else { a.hex.clone() },
        raw,
        worst: contrast(a.s.y, muted_y).min(contrast(b.s.y, muted_y)).min(contrast(lum_of(&mid), muted_y)),
        ink_hex: hex_of(&ok_to_rgb(d[0][0], d[0][1], h)),
        muted_hex: hex_of(&ok_to_rgb(d[1][0], d[1][1], h)),
        ends: [a.hex, b.hex],
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct BandColours {
    pub hue: i64,
    pub base: String,
    pub band_bg: String,
    pub band: String,
    pub ink: String,
    pub btn_ink: String,
    pub pat: String,
    pub band_l: [f64; 2],
    pub dark_ink: bool,
}

fn band_css(k: Oklch, l: f64) -> String {
    format!("oklch({}% {} {})", to_fixed(l * 100.0, 1), to_fixed(k.c.min(0.2), 3), to_fixed(k.h, 1))
}

/// `bandColours`: colour on the banner and band only. Dark ink from L 0.62,
/// the band held about 4.5:1.
pub fn band_colours(col: &Pick) -> BandColours {
    let c2 = if col.gradient { &col.c2 } else { &col.c1 };
    let (k1, k2) = (oklch(&col.c1), oklch(c2));
    let dark = (k1.l + k2.l) / 2.0 >= 0.62;
    let clamp = |l: f64| if dark { l.max(0.74) } else { l.min(0.5) };
    let (b1, b2) = (band_css(k1, clamp(k1.l)), band_css(k2, clamp(k2.l)));
    let h1 = to_fixed(k1.h, 1);
    let raw_dark = (k1.l + k2.l) / 2.0 >= 0.6;
    BandColours {
        hue: js_round(if k1.c < 0.02 && k2.c >= 0.02 { k2.h } else { k1.h }),
        base: if col.gradient {
            format!("linear-gradient({}deg, {}, {})", col.angle, col.c1, c2)
        } else {
            format!("linear-gradient({}, {})", col.c1, col.c1)
        },
        band_bg: if col.gradient { format!("linear-gradient({}deg, {}, {})", col.angle, b1, b2) } else { b1.clone() },
        band: if col.gradient { format!("color-mix(in oklab, {b1}, {b2})") } else { b1.clone() },
        ink: if dark { format!("oklch(20% 0.02 {h1})") } else { format!("oklch(98.5% 0.008 {h1})") },
        btn_ink: b1,
        pat: if raw_dark { format!("oklch(20% 0.02 {h1} / 0.28)") } else { format!("oklch(98% 0.01 {h1} / 0.3)") },
        band_l: [clamp(k1.l), clamp(k2.l)],
        dark_ink: dark,
    }
}

/// `owlGradient`: the owl's tile colour into a darker step of it.
pub fn owl_gradient(hex: &str) -> Pick {
    let k = oklch(hex);
    Pick { gradient: true, c1: hex.to_string(), c2: hex_of(&ok_to_rgb((k.l - 0.14).max(0.05), k.c, k.h)), angle: 160 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn to_fixed_rounds_ties_up() {
        assert_eq!(to_fixed(0.25, 1), "0.3");
        assert_eq!(to_fixed(99.95, 1), "100.0");
        assert_eq!(to_fixed(20.000000000000004, 1), "20.0");
        assert_eq!(to_fixed(0.0, 3), "0.000");
        assert_eq!(to_fixed(359.99, 1), "360.0");
    }
}
