use crate::card_colour::to_fixed;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Oklch {
    pub l: f64,
    pub c: f64,
    pub h: f64,
}

fn srgb_to_linear(c: f64) -> f64 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn linear_to_srgb(c: f64) -> f64 {
    if c <= 0.0031308 { 12.92 * c } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

fn clamp01(v: f64) -> f64 {
    v.max(0.0).min(1.0)
}

fn round(v: f64) -> f64 {
    (v + 0.5).floor()
}

pub fn hex_to_rgb(hex: &str) -> [f64; 3] {
    let h = hex.replacen('#', "", 1);
    let full: String = if h.chars().count() == 3 { h.chars().flat_map(|c| [c, c]).collect() } else { h };
    let part = |i: usize| full.get(i..i + 2).and_then(|p| u8::from_str_radix(p, 16).ok()).map_or(f64::NAN, |v| v as f64 / 255.0);
    [part(0), part(2), part(4)]
}

pub fn rgb_to_hex(rgb: [f64; 3]) -> String {
    let mut out = String::from("#");
    for c in rgb {
        out += &format!("{:02x}", round(clamp01(c) * 255.0) as u8);
    }
    out
}

pub fn hex_to_oklch(hex: &str) -> Oklch {
    let [r0, g0, b0] = hex_to_rgb(hex).map(srgb_to_linear);
    let l = (0.4122214708 * r0 + 0.5363325363 * g0 + 0.0514459929 * b0).cbrt();
    let m = (0.2119034982 * r0 + 0.6806995451 * g0 + 0.1073969566 * b0).cbrt();
    let s = (0.0883024619 * r0 + 0.2817188376 * g0 + 0.6299787005 * b0).cbrt();
    let big_l = 0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s;
    let a = 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s;
    let b = 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s;
    Oklch { l: big_l, c: a.hypot(b), h: ((b.atan2(a) * 180.0) / std::f64::consts::PI + 360.0) % 360.0 }
}

pub fn oklch_to_hex(k: Oklch) -> String {
    let a = k.c * ((k.h * std::f64::consts::PI) / 180.0).cos();
    let b = k.c * ((k.h * std::f64::consts::PI) / 180.0).sin();
    let l3 = (k.l + 0.3963377774 * a + 0.2158037573 * b).powf(3.0);
    let m3 = (k.l - 0.1055613458 * a - 0.0638541728 * b).powf(3.0);
    let s3 = (k.l - 0.0894841775 * a - 1.291485548 * b).powf(3.0);
    rgb_to_hex([
        linear_to_srgb(clamp01(4.0767416621 * l3 - 3.3077115913 * m3 + 0.2309699292 * s3)),
        linear_to_srgb(clamp01(-1.2684380046 * l3 + 2.6097574011 * m3 - 0.3413193965 * s3)),
        linear_to_srgb(clamp01(-0.0041960863 * l3 - 0.7034186147 * m3 + 1.707614701 * s3)),
    ])
}

const HUE_L: [f64; 8] = [0.195, 0.24, 0.27, 0.3, 0.33, 0.37, 0.43, 0.52];
const HUE_C: [f64; 8] = [0.014, 0.026, 0.04, 0.052, 0.062, 0.072, 0.084, 0.1];

pub fn hue_scale(solid: &str, solid_hover: &str) -> Vec<String> {
    let h = hex_to_oklch(solid).h;
    let mut steps: Vec<String> = HUE_L.iter().zip(HUE_C).map(|(&l, c)| oklch_to_hex(Oklch { l, c, h })).collect();
    steps.push(solid.into());
    steps.push(solid_hover.into());
    let l10 = hex_to_oklch(solid_hover).l;
    let l11 = (l10 + 0.04).max(0.84).min(0.95);
    let l12 = (l11 + 0.06).max(0.93).min(0.98);
    steps.push(oklch_to_hex(Oklch { l: l11, c: 0.11, h }));
    steps.push(oklch_to_hex(Oklch { l: l12, c: 0.055, h }));
    steps
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Anchors {
    pub bg: String,
    pub surface: String,
    pub surface_raised: String,
    pub border: String,
    pub muted: String,
    pub text: String,
}

const NEUTRAL_L: [f64; 12] = [0.187, 0.231, 0.245, 0.268, 0.289, 0.31, 0.355, 0.425, 0.52, 0.57, 0.627, 0.908];
const NEUTRAL_C: [f64; 12] = [0.011, 0.014, 0.016, 0.019, 0.022, 0.024, 0.026, 0.026, 0.02, 0.012, 0.0, 0.008];
const LIGHT_NEUTRAL_L: [f64; 12] = [0.962, 1.0, 0.978, 0.952, 0.928, 0.898, 0.855, 0.79, 0.66, 0.61, 0.48, 0.25];
const LIGHT_NEUTRAL_C: [f64; 12] = [0.006, 0.0, 0.004, 0.007, 0.01, 0.013, 0.016, 0.018, 0.016, 0.014, 0.012, 0.014];

fn neutrals(a: &Anchors, ls: &[f64; 12], cs: &[f64; 12]) -> Vec<String> {
    let k = hex_to_oklch(&a.border);
    // A pure grey border's hue is float noise (about 90°, yellow), so its steps stay grey.
    let (h, grey) = (k.h, k.c < 1e-4);
    (0..12)
        .map(|i| match i {
            0 => a.bg.clone(),
            1 => a.surface.clone(),
            2 => a.surface_raised.clone(),
            5 => a.border.clone(),
            10 => a.muted.clone(),
            11 => a.text.clone(),
            _ => oklch_to_hex(Oklch { l: ls[i], c: if grey { 0.0 } else { cs[i] }, h }),
        })
        .collect()
}

pub fn neutral_scale(a: &Anchors) -> Vec<String> {
    neutrals(a, &NEUTRAL_L, &NEUTRAL_C)
}

pub fn neutral_scale_light(a: &Anchors) -> Vec<String> {
    neutrals(a, &LIGHT_NEUTRAL_L, &LIGHT_NEUTRAL_C)
}

pub fn alpha_scale(scale: &[String], background: &str) -> Vec<String> {
    let bg = hex_to_rgb(background);
    scale
        .iter()
        .map(|hex| {
            let target = hex_to_rgb(hex);
            let mut alpha: f64 = 0.0;
            for i in 0..3 {
                let (t, b) = (target[i], bg[i]);
                if t > b {
                    alpha = alpha.max(if b < 1.0 { (t - b) / (1.0 - b) } else { 0.0 });
                } else if t < b {
                    alpha = alpha.max(if b > 0.0 { (b - t) / b } else { 0.0 });
                }
            }
            if alpha < 1e-6 {
                return "transparent".into();
            }
            let overlay = rgb_to_hex([0, 1, 2].map(|i| clamp01(bg[i] + (target[i] - bg[i]) / alpha)));
            let [r, g, b] = hex_to_rgb(&overlay).map(|c| round(c * 255.0) as i64);
            format!("rgb({r} {g} {b} / {}%)", to_fixed(alpha * 100.0, 1))
        })
        .collect()
}

const LIGHT_HUE_L: [f64; 8] = [0.975, 0.955, 0.93, 0.905, 0.878, 0.845, 0.795, 0.72];
const LIGHT_HUE_C: [f64; 8] = [0.012, 0.024, 0.038, 0.05, 0.062, 0.074, 0.09, 0.11];

pub fn hue_scale_light(solid: &str) -> Vec<String> {
    let k = hex_to_oklch(solid);
    let mut steps: Vec<String> = LIGHT_HUE_L.iter().zip(LIGHT_HUE_C).map(|(&l, c)| oklch_to_hex(Oklch { l, c, h: k.h })).collect();
    steps.push(solid.into());
    steps.push(oklch_to_hex(Oklch { l: (k.l - 0.07).max(0.0), c: k.c, h: k.h }));
    steps.push(oklch_to_hex(Oklch { l: 0.46, c: 0.15, h: k.h }));
    steps.push(oklch_to_hex(Oklch { l: 0.33, c: 0.1, h: k.h }));
    steps
}

fn luminance(hex: &str) -> f64 {
    let [r, g, b] = hex_to_rgb(hex).map(srgb_to_linear);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

pub fn contrast(a: &str, b: &str) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

pub const TEXT_CONTRAST: f64 = 4.5;

// WCAG AA for text: moves the colour's lightness away from the backgrounds until it reads on all of them.
pub fn readable(fg: &str, backgrounds: &[&str]) -> String {
    let worst = |hex: &str| backgrounds.iter().map(|b| contrast(hex, b)).fold(f64::INFINITY, f64::min);
    if worst(fg) >= TEXT_CONTRAST {
        return fg.into();
    }
    let k = hex_to_oklch(fg);
    let dark = backgrounds.iter().map(|b| hex_to_oklch(b).l).sum::<f64>() / backgrounds.len().max(1) as f64 <= 0.6;
    let mut best = (worst(fg), fg.to_string());
    for i in 1..=100 {
        let l = if dark { k.l + 0.01 * f64::from(i) } else { k.l - 0.01 * f64::from(i) };
        if !(0.0..=1.0).contains(&l) {
            break;
        }
        let hex = oklch_to_hex(Oklch { l, c: k.c, h: k.h });
        let w = worst(&hex);
        if w > best.0 {
            best = (w, hex);
        }
        if best.0 >= TEXT_CONTRAST {
            break;
        }
    }
    best.1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_grey_border_keeps_every_neutral_step_grey() {
        let a = Anchors { bg: "#191919".into(), surface: "#191919".into(), surface_raised: "#232324".into(), border: "#353535".into(), muted: "#8e8e93".into(), text: "#f5f5f7".into() };
        for i in [3, 4, 6, 7, 8, 9] {
            let [r, g, b] = hex_to_rgb(&neutral_scale(&a)[i]).map(|c| round(c * 255.0) as i64);
            assert!(r == g && g == b, "step {} is {r} {g} {b}", i + 1);
        }
    }
}
