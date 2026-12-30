use crate::lang::{Msg, msg};
use serde_json::{json, Value};

use crate::card_pattern::{self, Draw};
use crate::theme::document::Palette;
use crate::theme::presets::Preset;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owl {
    Solid,
    Outline,
    Glass,
}

impl Owl {
    pub const ALL: [(Owl, Msg); 3] = [(Owl::Solid, msg("Solid")), (Owl::Outline, msg("Outline")), (Owl::Glass, msg("Glass"))];

    fn key(self) -> &'static str {
        match self {
            Owl::Solid => "solid",
            Owl::Outline => "outline",
            Owl::Glass => "glass",
        }
    }

    fn from_key(k: &str) -> Owl {
        match k {
            "outline" => Owl::Outline,
            "glass" => Owl::Glass,
            _ => Owl::Solid,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Spec {
    pub owl: Owl,
    pub tile: [String; 2],
    pub body: String,
    pub face: String,
    pub wing: String,
    pub eye: String,
    pub pattern: String,
    pub ink: String,
    pub ink_alpha: f64,
    pub pattern_scale: f64,
    pub frost: f64,
    pub fill: f64,
    pub refraction: f64,
    pub corners: f64,
}

pub const STYLES: [(&str, Msg); 8] = [
    ("flat", msg("Flat")),
    ("night", msg("Night")),
    ("light", msg("Light")),
    ("gradient", msg("Gradient")),
    ("inverse", msg("Inverse")),
    ("outline", msg("Outline")),
    ("sunset", msg("Sunset")),
    ("glass", msg("Glass")),
];

pub const SWATCHES: [(&str, Msg); 6] =
    [("tile0", msg("Background top")), ("tile1", msg("Background bottom")), ("body", msg("Owl")), ("face", msg("Face")), ("wing", msg("Wings")), ("eye", msg("Eyes"))];

fn rgb(hex: &str) -> [f64; 3] {
    let h = hex.trim_start_matches('#');
    let at = |i: usize| h.get(i..i + 2).and_then(|s| u8::from_str_radix(s, 16).ok()).unwrap_or(0) as f64 / 255.0;
    if h.len() == 3 {
        let one = |i: usize| h.get(i..i + 1).and_then(|s| u8::from_str_radix(&s.repeat(2), 16).ok()).unwrap_or(0) as f64 / 255.0;
        return [one(0), one(1), one(2)];
    }
    [at(0), at(2), at(4)]
}

fn hex(c: [f64; 3]) -> String {
    let b = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", b(c[0]), b(c[1]), b(c[2]))
}

pub fn mix(a: &str, b: &str, t: f64) -> String {
    let (a, b) = (rgb(a), rgb(b));
    hex([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t])
}

fn pick(p: &Palette, key: &str, or: &str) -> String {
    hex(rgb(p.get(key).filter(|v| v.starts_with('#')).map_or(or, |v| v.as_str())))
}

impl Spec {
    pub fn from_style(style: &str, preset: &Preset) -> Spec {
        let h = &preset.theme.hue;
        let d = &preset.theme.dark;
        let accent = pick(h, "accent", "#7c6cff");
        let light = pick(h, "accentLight", &mix(&accent, "#ffffff", 0.4));
        let second = pick(h, "secondary", &accent);
        let bg = pick(d, "bg", &mix(&accent, "#000000", 0.85));
        let base = |tile: [String; 2], body: String, face: String, wing: String, eye: String| Spec {
            owl: Owl::Solid,
            tile,
            body,
            face,
            wing,
            eye,
            pattern: "none".into(),
            ink: "#ffffff".into(),
            ink_alpha: 0.12,
            pattern_scale: 4.0,
            frost: 0.3,
            fill: 0.2,
            refraction: 0.5,
            corners: APPLE_CORNERS,
        };
        match style {
            "night" => base([bg.clone(), bg.clone()], accent.clone(), light, second, bg),
            "light" => {
                let tile = mix(&accent, "#ffffff", 0.86);
                base([tile.clone(), tile], accent.clone(), mix(&accent, "#ffffff", 0.4), mix(&accent, "#000000", 0.15), mix(&accent, "#000000", 0.7))
            }
            "gradient" => base(
                [accent.clone(), second],
                mix(&accent, "#ffffff", 0.86),
                "#ffffff".into(),
                mix(&accent, "#ffffff", 0.7),
                mix(&accent, "#000000", 0.65),
            ),
            "inverse" => {
                let owl = mix(&accent, "#000000", 0.78);
                base([accent.clone(), accent], owl.clone(), mix(&owl, "#ffffff", 0.08), mix(&owl, "#000000", 0.35), light)
            }
            "outline" => Spec { owl: Owl::Outline, ..base([bg.clone(), bg], accent, light.clone(), second, light) },
            "sunset" => {
                let owl = mix(&accent, "#000000", 0.82);
                let eye = pick(h, "secondaryLight", "#ffffff");
                base([second, mix(&accent, "#000000", 0.55)], owl.clone(), mix(&owl, "#ffffff", 0.1), mix(&owl, "#000000", 0.3), eye)
            }
            "glass" => Spec {
                owl: Owl::Glass,
                pattern: "waves-1".into(),
                ink: light.clone(),
                ink_alpha: 0.4,
                ..base([mix(&accent, "#000000", 0.45), mix(&second, "#000000", 0.8)], accent.clone(), light, second, mix(&accent, "#000000", 0.9))
            },
            _ => {
                let tile = mix(&accent, "#000000", 0.7);
                base([tile.clone(), tile.clone()], accent.clone(), mix(&accent, "#ffffff", 0.2), mix(&accent, "#000000", 0.2), tile)
            }
        }
    }

    pub fn swatch(&self, key: &str) -> &str {
        match key {
            "tile0" => &self.tile[0],
            "tile1" => &self.tile[1],
            "face" => &self.face,
            "wing" => &self.wing,
            "eye" => &self.eye,
            "ink" => &self.ink,
            _ => &self.body,
        }
    }

    pub fn set_swatch(&mut self, key: &str, value: &str) {
        let v = hex(rgb(value));
        match key {
            "tile0" => self.tile[0] = v,
            "tile1" => self.tile[1] = v,
            "face" => self.face = v,
            "wing" => self.wing = v,
            "eye" => self.eye = v,
            "ink" => self.ink = v,
            _ => self.body = v,
        }
    }

    pub fn to_json(&self) -> Value {
        json!({
            "owl": self.owl.key(), "tile": self.tile, "body": self.body, "face": self.face, "wing": self.wing,
            "eye": self.eye, "pattern": self.pattern, "ink": self.ink, "inkAlpha": self.ink_alpha, "patternScale": self.pattern_scale,
            "frost": self.frost, "fill": self.fill, "refraction": self.refraction, "corners": self.corners,
        })
    }

    pub fn from_json(v: &Value) -> Option<Spec> {
        let s = |k: &str| v[k].as_str().filter(|c| c.starts_with('#')).map(|c| hex(rgb(c)));
        Some(Spec {
            owl: Owl::from_key(v["owl"].as_str().unwrap_or("solid")),
            tile: [v["tile"][0].as_str().map(|c| hex(rgb(c)))?, v["tile"][1].as_str().map(|c| hex(rgb(c)))?],
            body: s("body")?,
            face: s("face")?,
            wing: s("wing")?,
            eye: s("eye")?,
            pattern: v["pattern"].as_str().filter(|p| pattern_known(p)).unwrap_or("none").to_string(),
            ink: s("ink").unwrap_or_else(|| "#ffffff".into()),
            ink_alpha: v["inkAlpha"].as_f64().unwrap_or(0.12).clamp(0.0, 1.0),
            pattern_scale: v["patternScale"].as_f64().unwrap_or(4.0).clamp(1.0, 12.0),
            frost: v["frost"].as_f64().unwrap_or(0.3).clamp(0.0, 1.0),
            fill: v["fill"].as_f64().unwrap_or(0.2).clamp(0.0, 1.0),
            refraction: v["refraction"].as_f64().unwrap_or(0.5).clamp(0.0, 1.0),
            corners: v["corners"].as_f64().unwrap_or(APPLE_CORNERS).clamp(0.0, 1.0),
        })
    }

    pub fn key(&self) -> String {
        self.to_json().to_string()
    }
}

pub fn patterns() -> Vec<&'static str> {
    let mut all = vec!["none", "dots", "weave", "contours"];
    all.extend(card_pattern::tiles().iter().map(|t| t.id.as_str()));
    all
}

fn pattern_known(id: &str) -> bool {
    matches!(id, "none" | "dots" | "weave" | "contours") || card_pattern::tile(id).is_some()
}

const BODY: &str = "M117.45 677.727C120.743 664.113 120.36 602.152 119.637 587.363C108.168 353.556 283.596 184.2 515.449 191.21C628.229 194.622 718.768 215.015 802.396 299.432C910.784 408.844 908.561 532.939 906.96 674.973C980.416 846.971 995.413 1003.44 928.604 1184.1C909.952 1234.53 867.051 1304.75 824.991 1339.24C790.453 1359.89 755.156 1380.9 714.224 1385.74C709.786 1397.930 708.22 1406.2 698.584 1414.62C671.044 1416.11 672.356 1412.41 650.517 1432.58C636.333 1434.54 635.588 1434.81 621.437 1424.16C619.727 1422.87 618.028 1421.55 616.348 1420.22C586.972 1422.33 583.755 1428.57 567.16 1401.62L461.79 1401.57C430.607 1447.05 435.866 1402.27 392.078 1431.99C375.144 1433.23 354.006 1420.75 337.187 1415.75C321.629 1411.12 319.352 1403.15 312.868 1388.28C259.874 1377.86 241.992 1355.86 203.048 1339.89C155.686 1305.18 114.107 1232 94.36 1178.04C30.9054 1004.63 43.665 843.414 117.45 677.727Z";
const FACE: &str = "M644.863 353C728.718 353 797.231 400.641 801.761 483.172H802C802 484.836 801.984 486.498 801.956 488.16C801.985 489.397 802 490.638 802 491.882C802 500.32 801.331 508.603 800.045 516.68C796.951 543.102 790.208 569.026 779.963 593.702C765.414 628.744 744.09 660.584 717.207 687.404C690.325 714.224 658.411 735.499 623.287 750.014C588.163 764.529 550.518 772 512.5 772C474.482 772 436.837 764.529 401.713 750.014C366.589 735.499 334.675 714.224 307.793 687.404C280.91 660.584 259.586 628.744 245.037 593.702C234.792 569.026 228.048 543.103 224.955 516.681C223.668 508.604 223 500.321 223 491.882C223 490.638 223.015 489.397 223.044 488.16C223.015 486.498 223 484.836 223 483.172H223.239C227.769 400.641 296.282 353 380.137 353C435.721 353 509.197 384.119 512.5 384.119C515.803 384.119 589.279 353 644.863 353Z";
const WING_L: &str = "M117.45 677.728C148.478 736.742 188.64 787.208 219.025 842.528C286.593 965.554 281.984 1131.04 239.787 1261.69C231.441 1286.49 220.568 1319.3 203.048 1339.89C155.686 1305.18 114.107 1232 94.36 1178.04C30.9054 1004.63 43.665 843.414 117.45 677.728Z";
const WING_R: &str = "M906.96 674.972C980.417 846.97 995.414 1003.44 928.605 1184.1C909.953 1234.53 867.051 1304.74 824.992 1339.24C737.388 1214.12 737.93 956.855 814.166 829.785C845.783 777.085 880.299 731.645 906.96 674.972Z";
const EYE_L: &str = "M351.43 445.189C379.259 435.201 409.911 449.686 419.866 477.529C429.817 505.372 415.293 536.009 387.442 545.929C359.639 555.83 329.07 541.337 319.137 513.545C309.2 485.75 323.652 455.159 351.43 445.189Z";
const EYE_R: &str = "M637.617 445.204C665.591 435.093 696.445 449.712 706.342 477.765C716.239 505.817 701.39 536.563 673.265 546.251C645.44 555.834 615.095 541.175 605.303 513.42C595.511 485.664 609.94 455.207 637.617 445.204Z";
const BEAK: &str = "M512.359 573.191C572.603 573.544 536.569 640.612 516.085 676.829C514.504 679.626 510.416 679.514 508.945 676.658C490.115 640.101 452.322 573.191 512.359 573.191Z";

const OWL: &str = "translate(112 112) scale(0.78125)";
// How far the corner curve runs into the sides: 0 is a plain rounded corner, 0.6 matches Apple's icons.
pub const APPLE_CORNERS: f64 = 0.6;
// macOS draws its icon tile 824 wide with a 185.4 corner, so 22.5% of the side.
const TILE_RADIUS: f64 = 180.0;

// Smoothed corner as Figma describes it: an arc in the middle, eased into each side by two cubics.
fn corner(smoothing: f64) -> [f64; 6] {
    let (r, s) = (TILE_RADIUS, smoothing.clamp(0.0, 1.0));
    let p = (1.0 + s) * r;
    let arc = (90.0 * (1.0 - s)).to_radians();
    let l = (arc / 2.0).sin() * r * std::f64::consts::SQRT_2;
    let alpha = (std::f64::consts::FRAC_PI_2 - arc) / 2.0;
    let beta = (45.0 * s).to_radians();
    let c = r * (alpha / 2.0).tan() * beta.cos();
    let d = c * beta.tan();
    let b = ((p - l - c - d) / 3.0).max(0.0);
    [2.0 * b, b, c, d, l, p]
}

fn tile_path(smoothing: f64) -> String {
    let [a, b, c, d, l, p] = corner(smoothing);
    let (lo, hi, r) = (112.0, 912.0, TILE_RADIUS);
    let (ab, abc, bc) = (a + b, a + b + c, b + c);
    format!(
        "<path d='M{:.2} {lo}c{a:.2} 0 {ab:.2} 0 {abc:.2} {d:.2}a{r} {r} 0 0 1 {l:.2} {l:.2}c{d:.2} {c:.2} {d:.2} {bc:.2} {d:.2} {abc:.2}\
         L{hi} {:.2}c0 {a:.2} 0 {ab:.2} {:.2} {abc:.2}a{r} {r} 0 0 1 {:.2} {l:.2}c{:.2} {d:.2} {:.2} {d:.2} {:.2} {d:.2}\
         L{:.2} {hi}c{:.2} 0 {:.2} 0 {:.2} {:.2}a{r} {r} 0 0 1 {:.2} {:.2}c{:.2} {:.2} {:.2} {:.2} {:.2} {:.2}\
         L{lo} {:.2}c0 {:.2} 0 {:.2} {d:.2} {:.2}a{r} {r} 0 0 1 {l:.2} {:.2}c{c:.2} {:.2} {bc:.2} {:.2} {abc:.2} {:.2}Z'/>",
        hi - p,
        hi - p, -d, -l, -c, -bc, -abc,
        lo + p, -a, -ab, -abc, -d, -l, -l, -d, -c, -d, -bc, -d, -abc,
        lo + p, -a, -ab, -abc, -l, -d, -d, -d,
    )
}

fn svg(size: u32, corners: f64, defs: &str, body: &str) -> String {
    let tile = tile_path(corners);
    format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{size}' height='{size}' viewBox='0 0 1024 1024'>\
         <defs><clipPath id='icon-clip'>{tile}</clipPath>\
         <linearGradient id='icon-tile' x1='0' y1='0' x2='0' y2='1'><stop offset='0' stop-color='{{T0}}'/><stop offset='1' stop-color='{{T1}}'/></linearGradient>\
         {defs}</defs>{body}</svg>"
    )
}

fn pattern_svg(spec: &Spec) -> String {
    if spec.pattern == "none" {
        return String::new();
    }
    let d = Draw {
        ink: spec.ink.clone(),
        alpha: spec.ink_alpha,
        scale: spec.pattern_scale,
        rotate: 0.0,
        fade: "none",
        seed: 1,
        stroke: None,
        tile: card_pattern::tile(&spec.pattern),
        mark: None,
    };
    let layers = card_pattern::pattern_layers(&spec.pattern, &d, &spec.body, &spec.body, &spec.tile[1]);
    let Some(inner) = layers.image.as_deref().and_then(card_pattern::svg_from_url) else { return String::new() };
    let inner = inner.replacen("<svg xmlns='http://www.w3.org/2000/svg'>", "<svg x='112' y='112' width='800' height='800'>", 1);
    format!("<g clip-path='url(#icon-clip)'>{inner}</g>")
}

fn backdrop(spec: &Spec, size: u32) -> String {
    let body = format!("<g clip-path='url(#icon-clip)'><rect x='112' y='112' width='800' height='800' fill='url(#icon-tile)'/></g>{}", pattern_svg(spec));
    svg(size, spec.corners, "", &body).replace("{T0}", &spec.tile[0]).replace("{T1}", &spec.tile[1])
}

fn owl_svg(spec: &Spec) -> String {
    let use_fill = |d: &str, c: &str| format!("<path d='{d}' fill='{c}'/>");
    let line = |d: &str, w: u32, c: &str| format!("<path d='{d}' fill='none' stroke='{c}' stroke-width='{w}' stroke-linejoin='round'/>");
    let parts = match spec.owl {
        Owl::Outline => [line(BODY, 26, &spec.body), line(FACE, 22, &spec.face), line(WING_L, 18, &spec.wing), line(WING_R, 18, &spec.wing)].concat(),
        _ => [use_fill(BODY, &spec.body), use_fill(FACE, &spec.face), use_fill(WING_L, &spec.wing), use_fill(WING_R, &spec.wing)].concat(),
    };
    let eyes = [use_fill(EYE_L, &spec.eye), use_fill(EYE_R, &spec.eye), use_fill(BEAK, &spec.eye)].concat();
    format!("<g clip-path='url(#icon-clip)'><g transform='{OWL}'>{parts}{eyes}</g></g>")
}

// A glass owl is left out here: `draw` paints it over this backdrop.
pub fn icon_svg(spec: &Spec, size: u32) -> String {
    if spec.owl == Owl::Glass {
        return backdrop(spec, size);
    }
    let base = backdrop(spec, size);
    base.replacen("</svg>", &format!("{}</svg>", owl_svg(spec)), 1)
}

fn mask_svg(parts: &[&str], size: u32) -> String {
    let paths: String = parts.iter().map(|d| format!("<path d='{d}' fill='#fff'/>")).collect();
    format!("<svg xmlns='http://www.w3.org/2000/svg' width='{size}' height='{size}' viewBox='0 0 1024 1024'><g transform='{OWL}'>{paths}</g></svg>")
}

pub struct Pixels {
    pub size: u32,
    pub rgba: Vec<[f32; 4]>,
}

pub fn draw(spec: &Spec, size: u32, raster: &dyn Fn(&str) -> Option<Pixels>) -> Option<Pixels> {
    let base = raster(&icon_svg(spec, size))?;
    if spec.owl != Owl::Glass {
        return Some(base);
    }
    let alpha = |parts: &[&str]| raster(&mask_svg(parts, size)).map(|p| p.rgba.iter().map(|c| c[3]).collect::<Vec<f32>>());
    let masks = Masks {
        body: alpha(&[BODY])?,
        face: alpha(&[FACE])?,
        wing_l: alpha(&[WING_L])?,
        wing_r: alpha(&[WING_R])?,
        holes: alpha(&[EYE_L, EYE_R, BEAK])?,
    };
    Some(glass::compose(base, &masks, spec))
}

pub struct Masks {
    pub body: Vec<f32>,
    pub face: Vec<f32>,
    pub wing_l: Vec<f32>,
    pub wing_r: Vec<f32>,
    pub holes: Vec<f32>,
}

// Ported from backdrop_glass_fragment in zed-gpui shaders.hlsl, keep the two in step.
pub mod glass {
    use super::{rgb, Masks, Pixels, Spec};

    struct Lens {
        bend: f32,
        lift: f32,
        bezel: f32,
        thickness: f32,
        tint: [f32; 3],
        tint_alpha: f32,
        rim: f32,
    }

    fn height(x: f32) -> f32 {
        (1.0 - (1.0 - x).powi(2)).max(0.0).sqrt()
    }

    // Snell's law through a convex-circle bezel, as glass_displacement in shaders.hlsl.
    pub fn displacement(t: f32, bezel: f32, thickness: f32, ior: f32) -> f32 {
        let eta = 1.0 / ior;
        let (x1, x2) = ((t - 0.001).max(0.0), (t + 0.001).min(1.0));
        let derivative = (height(x2) - height(x1)) / (x2 - x1).max(1e-6);
        let m = (derivative * derivative + 1.0).sqrt();
        let (nx, ny) = (-derivative / m, -1.0 / m);
        let k = 1.0 - eta * eta * (1.0 - ny * ny);
        if k < 0.0 {
            return 0.0;
        }
        let rx = -(eta * ny + k.sqrt()) * nx;
        let ry = eta - (eta * ny + k.sqrt()) * ny;
        if ry.abs() < 0.001 {
            return 0.0;
        }
        rx * ((height(t) * bezel + thickness) / ry)
    }

    // glass_specular in shaders.hlsl: a rim brightest where the outline faces the light.
    fn specular(d: f32, n: [f32; 2], angle: f32, width: f32, blur: f32) -> f32 {
        let dot = (n[0] * angle.cos() + -n[1] * angle.sin()).max(0.0);
        let taper = 0.08 + (1.0 - 0.08) * dot * dot;
        let (rim, soft) = ((width * taper).max(0.001), blur * taper);
        if d > rim + soft {
            return 0.0;
        }
        let t = (d / rim).clamp(0.0, 1.0);
        let coef = (1.0 - (1.0 - t) * (1.0 - t)).sqrt();
        let e = ((d - rim) / soft.max(1e-3)).clamp(0.0, 1.0);
        let fade = 1.0 - e * e * (3.0 - 2.0 * e);
        let i = dot * coef * fade;
        i * i
    }

    fn dt1d(f: &[f64], out: &mut [f64], v: &mut [usize], z: &mut [f64]) {
        let n = f.len();
        let cross = |q: usize, p: usize| ((f[q] + (q * q) as f64) - (f[p] + (p * p) as f64)) / (2.0 * q as f64 - 2.0 * p as f64);
        let mut k = 0;
        v[0] = 0;
        z[0] = f64::NEG_INFINITY;
        z[1] = f64::INFINITY;
        for q in 1..n {
            let mut s = cross(q, v[k]);
            while s <= z[k] {
                k -= 1;
                s = cross(q, v[k]);
            }
            k += 1;
            v[k] = q;
            z[k] = s;
            z[k + 1] = f64::INFINITY;
        }
        k = 0;
        for (q, o) in out.iter_mut().enumerate() {
            while z[k + 1] < q as f64 {
                k += 1;
            }
            *o = (q as f64 - v[k] as f64).powi(2) + f[v[k]];
        }
    }

    // Felzenszwalb distance transform: pixels from each covered pixel to the nearest uncovered one.
    pub fn inside_distance(mask: &[f32], w: usize, h: usize) -> Vec<f32> {
        let mut g: Vec<f64> = mask.iter().map(|&a| if a >= 0.5 { 1e20 } else { 0.0 }).collect();
        let n = w.max(h);
        let (mut f, mut out, mut v, mut z) = (vec![0.0; n], vec![0.0; n], vec![0usize; n], vec![0.0; n + 1]);
        for x in 0..w {
            for y in 0..h {
                f[y] = g[y * w + x];
            }
            dt1d(&f[..h], &mut out[..h], &mut v, &mut z);
            for y in 0..h {
                g[y * w + x] = out[y];
            }
        }
        let mut d = vec![0.0f32; w * h];
        for y in 0..h {
            f[..w].copy_from_slice(&g[y * w..y * w + w]);
            dt1d(&f[..w], &mut out[..w], &mut v, &mut z);
            for x in 0..w {
                d[y * w + x] = (out[x].sqrt() as f32 - 0.5).max(0.0);
            }
        }
        d
    }

    pub fn blur(src: &[[f32; 4]], w: usize, h: usize, sigma: f32) -> Vec<[f32; 4]> {
        let r = (sigma * 3.0).ceil().max(1.0) as isize;
        let k: Vec<f32> = (-r..=r).map(|i| (-0.5 * (i * i) as f32 / (sigma * sigma)).exp()).collect();
        let total: f32 = k.iter().sum();
        let pass = |src: &[[f32; 4]], dx: isize, dy: isize| {
            let mut out = vec![[0.0f32; 4]; w * h];
            for y in 0..h as isize {
                for x in 0..w as isize {
                    let mut acc = [0.0f32; 4];
                    for (i, kw) in (-r..=r).zip(&k) {
                        let sx = (x + i * dx).clamp(0, w as isize - 1);
                        let sy = (y + i * dy).clamp(0, h as isize - 1);
                        let s = src[(sy as usize) * w + sx as usize];
                        for c in 0..4 {
                            acc[c] += s[c] * kw;
                        }
                    }
                    out[y as usize * w + x as usize] = acc.map(|v| v / total);
                }
            }
            out
        };
        pass(&pass(src, 1, 0), 0, 1)
    }

    fn sample(src: &[[f32; 4]], w: usize, h: usize, x: f32, y: f32) -> [f32; 4] {
        let x = x.clamp(0.0, w as f32 - 1.001);
        let y = y.clamp(0.0, h as f32 - 1.001);
        let (x0, y0) = (x.floor() as usize, y.floor() as usize);
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let at = |xx: usize, yy: usize| src[yy.min(h - 1) * w + xx.min(w - 1)];
        let (a, b, c, d) = (at(x0, y0), at(x0 + 1, y0), at(x0, y0 + 1), at(x0 + 1, y0 + 1));
        let mut o = [0.0; 4];
        for i in 0..4 {
            o[i] = (a[i] * (1.0 - fx) + b[i] * fx) * (1.0 - fy) + (c[i] * (1.0 - fx) + d[i] * fx) * fy;
        }
        o
    }

    fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
        [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
    }

    fn saturate(c: [f32; 3], s: f32) -> [f32; 3] {
        let l = c[0] * 0.299 + c[1] * 0.587 + c[2] * 0.114;
        lerp3([l; 3], c, s).map(|v| v.clamp(0.0, 1.0))
    }

    fn normals(d: &[f32], w: usize, h: usize) -> Vec<[f32; 2]> {
        let at = |x: isize, y: isize| d[(y.clamp(0, h as isize - 1) as usize) * w + x.clamp(0, w as isize - 1) as usize];
        let smooth = |x: isize, y: isize| {
            let mut s = 0.0;
            for j in -1..=1 {
                for i in -1..=1 {
                    s += at(x + i, y + j);
                }
            }
            s / 9.0
        };
        let mut out = vec![[0.0f32; 2]; w * h];
        for y in 0..h as isize {
            for x in 0..w as isize {
                let gx = smooth(x + 1, y) - smooth(x - 1, y);
                let gy = smooth(x, y + 1) - smooth(x, y - 1);
                let len = (gx * gx + gy * gy).sqrt();
                out[y as usize * w + x as usize] = if len < 1e-4 { [0.0, -1.0] } else { [-gx / len, -gy / len] };
            }
        }
        out
    }

    fn lens(out: &mut [[f32; 4]], src: &[[f32; 4]], mask: &[f32], w: usize, h: usize, l: &Lens) {
        let d = inside_distance(mask, w, h);
        let n = normals(&d, w, h);
        let angle = std::f32::consts::FRAC_PI_3;
        for i in 0..w * h {
            let a = mask[i];
            if a <= 0.0 {
                continue;
            }
            let (x, y) = ((i % w) as f32, (i / w) as f32);
            let dist = d[i];
            let disp = if dist < l.bezel {
                (displacement(dist / l.bezel, l.bezel, l.thickness, 1.5) * l.bend).min(l.bezel * 0.9)
            } else {
                0.0
            };
            let at = |k: f32| sample(src, w, h, x - n[i][0] * disp * k, y - n[i][1] * disp * k);
            let (r, g, b) = (at(0.92), at(1.0), at(1.08));
            let mut c = lerp3([r[0], g[1], b[2]], l.tint, l.tint_alpha);
            let edge = (1.0 - (dist / l.bezel).min(1.0)).powi(2);
            let top = 1.0 - y / h as f32;
            c = c.map(|v| (v * 1.04 + l.lift + 0.22 * edge + 0.07 * top).min(1.0));
            let lit = specular(dist, n[i], angle, l.rim, l.rim) + 0.55 * specular(dist, [-n[i][0], -n[i][1]], angle, l.rim, l.rim);
            c = lerp3(c, saturate(c, 4.0), lit.min(1.0));
            c = lerp3(c, [1.0; 3], lit.min(1.0));
            let o = &mut out[i];
            for k in 0..3 {
                o[k] += (c[k] - o[k]) * a;
            }
        }
    }

    pub fn compose(base: Pixels, m: &Masks, spec: &Spec) -> Pixels {
        let (w, h) = (base.size as usize, base.size as usize);
        let s = base.size as f32 / 256.0;
        let tile_alpha: Vec<f32> = base.rgba.iter().map(|c| c[3]).collect();
        let mut out = base.rgba;

        let shadow: Vec<[f32; 4]> = (0..w * h).map(|i| {
            let y = i / w;
            let from = if y >= (5.0 * s) as usize { m.body[i - (5.0 * s) as usize * w] } else { 0.0 };
            [from; 4]
        }).collect();
        let shadow = blur(&shadow, w, h, 7.0 * s);
        for i in 0..w * h {
            let k = 1.0 - 0.5 * shadow[i][0] * (1.0 - m.body[i]);
            for c in 0..3 {
                out[i][c] *= k;
            }
        }

        let tint = |hex: &str| rgb(hex).map(|v| v as f32);
        let (bend, fill) = (spec.refraction as f32 * 2.0, spec.fill as f32);
        let bezel = (14.0 + 40.0 * spec.refraction as f32) * s;
        let frost = if spec.frost > 0.01 { blur(&out, w, h, spec.frost as f32 * 6.0 * s) } else { out.clone() };
        let whole: Vec<f32> = (0..w * h).map(|i| m.body[i].max(m.wing_l[i]).max(m.wing_r[i])).collect();
        lens(&mut out, &frost, &whole, w, h, &Lens { bend, lift: 0.05, bezel, thickness: 16.0 * s, tint: tint(&spec.body), tint_alpha: fill, rim: 4.0 * s });
        for i in 0..w * h {
            let a = (m.wing_l[i].max(m.wing_r[i]) - m.body[i]).max(0.0) * 0.25;
            let c = tint(&spec.wing);
            for k in 0..3 {
                out[i][k] += (c[k] - out[i][k]) * a;
            }
        }
        let behind_face = blur(&out, w, h, (0.3 + spec.frost as f32 * 2.0) * s);
        lens(&mut out, &behind_face, &m.face, w, h, &Lens { bend, lift: 0.04, bezel: bezel * 0.65, thickness: 10.0 * s, tint: tint(&spec.face), tint_alpha: fill * 0.8, rim: 3.0 * s });

        let hole_d = inside_distance(&m.holes, w, h);
        let hole_n = normals(&hole_d, w, h);
        let eye = tint(&spec.eye);
        let glint = tint(&spec.face);
        for i in 0..w * h {
            let a = m.holes[i];
            if a <= 0.0 {
                continue;
            }
            let lit = specular(hole_d[i], [-hole_n[i][0], -hole_n[i][1]], std::f32::consts::FRAC_PI_3, 2.0 * s, 2.0 * s);
            let c = lerp3(eye, glint, (lit * 0.9).min(1.0));
            for k in 0..3 {
                out[i][k] += (c[k] - out[i][k]) * a;
            }
        }
        for (o, a) in out.iter_mut().zip(&tile_alpha) {
            o[3] = *a;
        }
        Pixels { size: base.size, rgba: out }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_style_of_every_preset_round_trips_through_json() {
        for p in crate::theme::presets::presets() {
            for (style, _) in STYLES {
                let spec = Spec::from_style(style, p);
                assert_eq!(Spec::from_json(&spec.to_json()).as_ref(), Some(&spec), "{} {style}", p.id);
            }
        }
    }

    #[test]
    fn a_disc_is_deepest_at_its_centre() {
        let n = 41;
        let mask: Vec<f32> = (0..n * n).map(|i| {
            let (x, y) = ((i % n) as f32 - 20.0, (i / n) as f32 - 20.0);
            if x * x + y * y <= 15.0 * 15.0 { 1.0 } else { 0.0 }
        }).collect();
        let d = glass::inside_distance(&mask, n, n);
        assert!((d[20 * n + 20] - 15.5).abs() < 1.0, "{}", d[20 * n + 20]);
        assert_eq!(d[0], 0.0);
    }

    #[test]
    fn refraction_pulls_inward_at_the_rim_and_not_at_the_flat() {
        assert!(glass::displacement(0.1, 20.0, 8.0, 1.5) > 0.5);
        assert!(glass::displacement(1.0, 20.0, 8.0, 1.5).abs() < 0.01);
    }

    #[test]
    fn every_corner_amount_meets_the_sides_where_it_should() {
        for s in [0.0, APPLE_CORNERS, 1.0] {
            let [a, b, c, d, l, p] = corner(s);
            assert!(b >= 0.0 && p <= 400.0, "{s}");
            assert!((a + b + c + d + l - p).abs() < 1e-9, "{s}");
        }
        assert_eq!(corner(0.0)[5], TILE_RADIUS);
        assert!(!tile_path(APPLE_CORNERS).contains("NaN"));
    }

    #[test]
    fn a_pattern_lands_inside_the_tile() {
        let mut spec = Spec::from_style("glass", &crate::theme::presets::presets()[0]);
        spec.pattern = "dots".into();
        let svg = icon_svg(&spec, 64);
        assert!(svg.contains("<svg x='112' y='112' width='800' height='800'>"), "{svg}");
    }
}

