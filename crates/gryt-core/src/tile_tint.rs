pub const TILE_HUES: [f64; 10] = [280.0, 24.0, 170.0, 330.0, 210.0, 140.0, 350.0, 45.0, 260.0, 195.0];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TileTint {
    pub hue: f64,
    pub sat: f64,
    pub light: f64,
}

const TILE_SAT: (f64, f64) = (34.0, 62.0);
const TILE_LIGHT: (f64, f64) = (26.0, 40.0);
const WHITE_TEXT_CONTRAST: f64 = 4.5;

pub fn hue_from_id(id: &str) -> f64 {
    let hash = id.encode_utf16().fold(0i32, |h, c| h.wrapping_mul(31).wrapping_add(i32::from(c)));
    TILE_HUES[((hash as i64).abs() % TILE_HUES.len() as i64) as usize]
}

fn rgb(hex: Option<&str>) -> Option<(f64, f64, f64)> {
    let s = crate::js::trim(hex?);
    let digits = s.strip_prefix('#').unwrap_or(s);
    if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let int = u32::from_str_radix(digits, 16).ok()?;
    let part = |shift: u32| f64::from((int >> shift) & 255) / 255.0;
    Some((part(16), part(8), part(0)))
}

pub fn hue_from_avatar_color(hex: Option<&str>) -> Option<f64> {
    let (r, g, b) = rgb(hex.filter(|h| !h.is_empty()))?;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    if delta < 0.08 {
        return None;
    }
    let hue = if max == r {
        ((g - b) / delta) % 6.0
    } else if max == g {
        (b - r) / delta + 2.0
    } else {
        (r - g) / delta + 4.0
    };
    Some((hue * 60.0 + 360.0) % 360.0)
}

fn hsl_luminance(hue: f64, sat: f64, light: f64) -> f64 {
    let (s, l) = (sat / 100.0, light / 100.0);
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((hue / 60.0) % 2.0 - 1.0).abs());
    let m = l - c / 2.0;
    let sector = if hue < 60.0 { 0 } else { ((hue / 60.0).floor() as usize).min(5) };
    let (r, g, b) = [(c, x, 0.0), (x, c, 0.0), (0.0, c, x), (0.0, x, c), (x, 0.0, c), (c, 0.0, x)][sector];
    let channel = |v: f64| {
        let n = v + m;
        if n <= 0.03928 { n / 12.92 } else { ((n + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b)
}

pub fn max_light_for_white_text(hue: f64, sat: f64) -> f64 {
    let (mut low, mut high) = (0.0, 100.0);
    for _ in 0..20 {
        let mid = (low + high) / 2.0;
        if 1.05 / (hsl_luminance(hue, sat, mid) + 0.05) >= WHITE_TEXT_CONTRAST {
            low = mid;
        } else {
            high = mid;
        }
    }
    low
}

pub fn tint_from_avatar_color(hex: Option<&str>) -> Option<TileTint> {
    let hue = hue_from_avatar_color(hex)?;
    let (r, g, b) = rgb(hex)?;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let light = (max + min) / 2.0;
    let delta = max - min;
    let sat = if delta == 0.0 { 0.0 } else { delta / (1.0 - (2.0 * light - 1.0).abs()) };
    let tile_sat = (sat * 100.0).clamp(TILE_SAT.0, TILE_SAT.1);
    let ceiling = TILE_LIGHT.1.min(max_light_for_white_text(hue, tile_sat));
    Some(TileTint { hue, sat: tile_sat, light: ceiling.min(TILE_LIGHT.0.max(light * 100.0)) })
}

pub fn generated_avatar_color(nickname: &str, worn: Option<&str>) -> Option<String> {
    let seed = crate::owl::avatar_seed(nickname)?;
    Some(match crate::owl::decode_worn(worn) {
        Some(look) => crate::owl::colour_with(&seed, &look),
        None => crate::owl::colour(&seed),
    })
}

pub fn tile_tint(id: &str, avatar_color: Option<&str>, owl: Option<(Option<&str>, Option<&str>)>) -> TileTint {
    let designed = owl
        .filter(|(_, worn)| worn.is_some_and(|w| !w.is_empty()))
        .and_then(|(nickname, worn)| tint_from_avatar_color(generated_avatar_color(nickname.unwrap_or(""), worn).as_deref()));
    if let Some(t) = designed
        .or_else(|| tint_from_avatar_color(avatar_color))
        .or_else(|| tint_from_avatar_color(generated_avatar_color(id, None).as_deref()))
    {
        return t;
    }
    let hue = hue_from_id(id);
    TileTint { hue, sat: 48.0, light: 42.0f64.min(max_light_for_white_text(hue, 48.0)) }
}

pub fn tile_gradient_from(t: TileTint) -> String {
    use crate::js::{number_to_string, round};
    let hue = number_to_string(t.hue);
    format!(
        "radial-gradient(circle at 50% 42%, hsl({hue} {}% {}%), hsl({hue} {}% {}%) 75%)",
        round(t.sat),
        round(t.light),
        round((t.sat + 7.0).min(100.0)),
        round(t.light * 0.48),
    )
}

pub fn speaking_ring_colour(hue: f64) -> String {
    format!("hsl({} 65% 68%)", crate::js::number_to_string(hue))
}
