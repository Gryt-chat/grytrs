// A light and a dark picture turned into every colour a chat needs. Pure, so all the apps and the server share it.
use crate::dm_theme::{mix, Background, Fill, Look, Mode, ModeLook, MIN_CONTRAST};
use crate::theme::oklch::{contrast, hex_to_oklch, oklch_to_hex, rgb_to_hex, Oklch};

// A picture is judged from a square this many pixels wide, cover-cropped from its middle.
pub const SIDE: usize = 64;

// For an image generator, with one of Gryt's own themes as the example.
pub const PROMPT: &str = include_str!("../data/theme_picture_prompt.txt");

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hue {
    pub h: f64,
    pub c: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Seen {
    pub top: String,
    pub bottom: String,
    pub mean: String,
    pub l: f64,
    pub busy: f64,
    // The colours that can lead, the strongest first.
    pub hues: Vec<Hue>,
}

fn apart(a: f64, b: f64) -> f64 {
    let d = (a - b).abs() % 360.0;
    d.min(360.0 - d)
}

fn paper(mode: Mode) -> &'static str {
    if mode == Mode::Dark { "#000000" } else { "#ffffff" }
}

// The app's own main text, which stays put whatever the picture.
fn text(mode: Mode) -> &'static str {
    if mode == Mode::Dark { "#e0e0e6" } else { "#1f2129" }
}

// Black on pale bubbles in dark mode, white on deep ones in light mode.
fn bubble_ink(mode: Mode) -> &'static str {
    if mode == Mode::Dark { "#000000" } else { "#ffffff" }
}

fn at(px: &[u8], x: usize, y: usize) -> [f64; 3] {
    let i = (y * SIDE + x) * 4;
    [px[i], px[i + 1], px[i + 2]].map(|v| f64::from(v) / 255.0)
}

fn mean(px: &[u8], xs: std::ops::Range<usize>, ys: std::ops::Range<usize>) -> String {
    let n = (xs.len() * ys.len()).max(1) as f64;
    let mut sum = [0.0; 3];
    for y in ys {
        for x in xs.clone() {
            at(px, x, y).iter().zip(&mut sum).for_each(|(v, s)| *s += v);
        }
    }
    rgb_to_hex(sum.map(|s| s / n))
}

// px is RGBA, SIDE by SIDE. None when it isn't.
pub fn see(px: &[u8]) -> Option<Seen> {
    if px.len() != SIDE * SIDE * 4 {
        return None;
    }
    let lch: Vec<Oklch> = (0..SIDE * SIDE).map(|i| hex_to_oklch(&rgb_to_hex(at(px, i % SIDE, i / SIDE)))).collect();
    #[derive(Clone, Copy, Default)]
    struct Bin {
        w: f64,
        c: f64,
        x: f64,
        y: f64,
        top: f64,
    }
    let mut bins = [Bin::default(); 36];
    let mut busy = 0.0;
    for (i, k) in lch.iter().enumerate() {
        if k.c > 0.02 && k.l > 0.06 {
            // Vivid counts for far more than large, so a small fire leads over a wide pale sky.
            let (w, turn, b) = (k.c.powf(2.6), k.h.to_radians(), &mut bins[(k.h / 10.0) as usize % 36]);
            *b = Bin { w: b.w + w, c: b.c + k.c * w, x: b.x + turn.cos() * w, y: b.y + turn.sin() * w, top: b.top.max(k.c) };
        }
        if i % SIDE + 1 < SIDE && i / SIDE + 1 < SIDE {
            busy += (k.l - lch[i + 1].l).abs() + (k.l - lch[i + SIDE].l).abs();
        }
    }
    let total: f64 = bins.iter().map(|b| b.w).sum();
    let soft: Vec<f64> = (0..36).map(|i| bins[(i + 35) % 36].w * 0.5 + bins[i].w + bins[(i + 1) % 36].w * 0.5).collect();
    let mut order: Vec<usize> = (0..36).filter(|&i| bins[i].w > 0.0 && soft[i] >= total * 0.015).collect();
    order.sort_by(|&a, &b| soft[b].total_cmp(&soft[a]));
    let mut hues: Vec<Hue> = Vec::new();
    for b in order.into_iter().map(|i| bins[i]) {
        let h = (b.y.atan2(b.x).to_degrees() + 360.0) % 360.0;
        if hues.len() < 4 && hues.iter().all(|o| apart(o.h, h) >= 24.0) {
            hues.push(Hue { h, c: (b.c / b.w + b.top) / 2.0 });
        }
    }
    let whole = mean(px, 0..SIDE, 0..SIDE);
    let k = hex_to_oklch(&whole);
    if hues.is_empty() || total / ((SIDE * SIDE) as f64) < 0.000_02 {
        hues = vec![Hue { h: if k.c > 0.004 { k.h } else { 265.0 }, c: 0.04 }];
    }
    // A picture in one colour still gets a neighbour on each side to choose from.
    if let [only] = hues[..] {
        hues.extend([335.0, 25.0].map(|turn| Hue { h: (only.h + turn) % 360.0, c: only.c }));
    }
    let share = |f: f64| (SIDE as f64 * f).round() as usize;
    let (middle, edge) = (share(0.27)..share(0.73), share(0.05));
    Some(Seen { top: mean(px, middle.clone(), 0..edge), bottom: mean(px, middle, SIDE - edge..SIDE), mean: whole, l: k.l, busy: busy / (2 * (SIDE - 1) * (SIDE - 1)) as f64, hues })
}

// A shade that may not exist on screen gives up colour before it gives up lightness.
fn shade(l: f64, c: f64, h: f64) -> String {
    let near = |c: f64| {
        let hex = oklch_to_hex(Oklch { l, c, h });
        let got = hex_to_oklch(&hex);
        ((got.l - l).abs() < 0.006 && (got.c - c).abs() < 0.006).then_some(hex)
    };
    (0..50).map(|i| c - f64::from(i) * 0.004).take_while(|c| *c > 0.0).find_map(near).unwrap_or_else(|| oklch_to_hex(Oklch { l, c: 0.0, h }))
}

fn first(steps: i32, make: impl Fn(f64) -> String, ok: impl Fn(&str) -> bool) -> String {
    (0..=steps).map(|i| make(f64::from(i))).find(|c| ok(c)).unwrap_or_else(|| make(f64::from(steps)))
}

fn bubble(hue: Hue, behind: &str, mode: Mode) -> String {
    let light = mode == Mode::Light;
    let (l, step, apart) = if light { (0.54, -0.006, 2.2) } else { (0.82, 0.004, 3.0) };
    let c = if light { (hue.c * 1.3).clamp(0.05, 0.17) } else { (hue.c * 1.05).clamp(0.045, 0.125) };
    first(40, |i| shade(l + step * i, c, hue.h), |x| contrast(x, bubble_ink(mode)) >= 4.6 && contrast(x, behind) >= apart)
}

// pick is which of the picture's colours leads.
pub fn colours(seen: &Seen, mode: Mode, pick: usize) -> ModeLook {
    let light = mode == Mode::Light;
    // 5.5 leaves room for a raised surface on top that still reads at 4.5.
    let ground = |c: &str| first(100, |i| mix(c, paper(mode), i / 100.0), |c| contrast(c, text(mode)) >= 5.5);
    let (from, to) = (ground(&seen.top), ground(&seen.bottom));
    // Too bright, too dark or too busy for its mode, a picture gets a veil of its own ground colour.
    let wrong = if light { 0.76 - seen.l } else { seen.l - 0.36 };
    let veil = ((wrong * 1.6).max(0.0) + ((seen.busy - 0.035) * 4.0).max(0.0)).min(0.72);
    let behind = mix(&seen.mean, &to, veil);
    let of = |i: usize| bubble(seen.hues[i % seen.hues.len()], &behind, mode);
    let received = if light {
        mix("#ffffff", &to, 0.06)
    } else {
        let k = hex_to_oklch(&to);
        first(30, |i| shade(0.27 + i * 0.004, (k.c * 1.1).clamp(0.015, 0.05), k.h), |x| contrast(x, &behind) >= 1.35 || contrast(x, "#ffffff") < 7.5)
    };
    // The leading colour sits last, at the bottom of the chat, which is also what buttons and links take.
    ModeLook { sent: vec![of(pick + 1), of(pick)], received, background: [from, to], veil: (veil * 100.0).round() as u8 }
}

// The lead of one picture carried to the other, so both modes feel like the same theme.
pub fn pair(light: &Seen, dark: &Seen, pick: usize) -> [ModeLook; 2] {
    let lead = light.hues[pick % light.hues.len()];
    let near = dark.hues.iter().position(|h| apart(h.h, lead.h) < 22.0);
    let night = match near {
        Some(i) => colours(dark, Mode::Dark, i),
        None => colours(&Seen { hues: std::iter::once(Hue { h: lead.h, c: lead.c.max(0.05) }).chain(dark.hues.iter().copied()).collect(), ..dark.clone() }, Mode::Dark, 0),
    };
    [colours(light, Mode::Light, pick), night]
}

// Makes the missing picture of a pair out of the other one, in place. px is RGBA of any size.
pub fn turn(px: &mut [u8], to: Mode) {
    let table: Vec<f64> = (0..=255).map(|v| f64::from(v) / 255.0).collect();
    for p in px.chunks_exact_mut(4) {
        let k = hex_to_oklch(&rgb_to_hex([table[p[0] as usize], table[p[1] as usize], table[p[2] as usize]]));
        let hex = oklch_to_hex(match to {
            Mode::Dark => Oklch { l: 0.09 + 0.33 * k.l.powf(1.5), c: k.c * 0.75, h: k.h },
            Mode::Light => Oklch { l: 0.8 + 0.18 * k.l, c: (k.c * 0.55).min(0.06), h: k.h },
        });
        (0..3).for_each(|i| p[i] = u8::from_str_radix(&hex[1 + i * 2..3 + i * 2], 16).unwrap_or(0));
    }
}

// Whether every text in a look reads, whoever made it.
pub fn reads(look: &ModeLook, mode: Mode) -> bool {
    let ink = bubble_ink(mode);
    let near = |c: &str| contrast(c, text(mode)) >= MIN_CONTRAST;
    let on = |c: &str| contrast(c, "#ffffff").max(contrast(c, "#000000")) >= MIN_CONTRAST;
    crate::dm_theme::reads_throughout(&look.sent, ink) && on(&look.received) && look.background.iter().all(|c| near(c))
}

impl ModeLook {
    pub fn look(&self) -> Look {
        let [from, to] = self.background.clone();
        Look { sent: Fill::Screen { colors: self.sent.clone() }, received: self.received.clone(), background: Background::Gradient { from, to }, art: None }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(f: impl Fn(usize, usize) -> [u8; 3]) -> Vec<u8> {
        (0..SIDE * SIDE).flat_map(|i| f(i % SIDE, i / SIDE).into_iter().chain([255])).collect()
    }

    #[test]
    fn a_small_fire_leads_over_a_wide_pale_sky() {
        let day = see(&square(|x, y| if (28..36).contains(&x) && (44..52).contains(&y) { [240, 128, 60] } else { [250 - (y / 4) as u8, 236 - (y / 3) as u8, 222 - (y / 2) as u8] })).unwrap();
        let got = colours(&day, Mode::Light, 0);
        assert_eq!((got.sent[1].as_str(), got.background[0].as_str()), ("#b54800", "#faecde"));
    }

    #[test]
    fn nothing_it_makes_is_hard_to_read() {
        let mut seed = 7u32;
        let mut noise = move || {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (seed >> 16) as u8
        };
        let grainy: Vec<u8> = (0..SIDE * SIDE).flat_map(|_| [noise(), noise(), noise(), 255]).collect();
        let flat = [[255, 255, 255], [0, 0, 0], [128, 128, 128], [255, 0, 0], [255, 255, 0], [0, 0, 255], [0, 255, 0], [90, 60, 40]].map(|c| square(|_, _| c));
        for px in flat.into_iter().chain([grainy]) {
            let seen = see(&px).unwrap();
            for mode in [Mode::Light, Mode::Dark] {
                for pick in 0..seen.hues.len() {
                    let l = colours(&seen, mode, pick);
                    assert!(reads(&l, mode), "{mode:?} {pick} {l:?}");
                    let theme = crate::dm_theme::from_pictures("0f8fad5b-d9cb-469f-a165-70867728950e", "1f8fad5b-d9cb-469f-a165-70867728950e", pair(&seen, &seen, pick));
                    let kept = serde_json::to_value(&theme).unwrap();
                    assert_eq!(crate::dm_theme::parse(&kept), Some(theme));
                    assert!(kept.to_string().len() < crate::dm_theme::MAX_BYTES);
                }
            }
        }
    }

    #[test]
    fn the_missing_picture_lands_in_its_mode() {
        let mut px = square(|x, y| [(x * 4) as u8, (y * 4) as u8, 180]);
        turn(&mut px, Mode::Dark);
        assert!(see(&px).unwrap().l < 0.36);
        turn(&mut px, Mode::Light);
        assert!(see(&px).unwrap().l > 0.76);
    }

    #[test]
    fn a_look_that_does_not_read_is_dropped() {
        let bad = serde_json::json!({ "sent": ["#ffff00"], "received": "#ffffff", "background": ["#ffffff", "#ffffff"], "veil": 0 });
        assert_eq!(crate::dm_theme::modes(&serde_json::json!({ "light": bad, "dark": bad })), None);
    }
}
