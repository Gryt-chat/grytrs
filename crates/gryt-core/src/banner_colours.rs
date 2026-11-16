//! `@gryt/ui`'s `memberCard/bannerColours.ts`: colours read off a banner
//! picture, so the card can be coloured to run into it. The pixel maths;
//! reading the picture is the caller's.

use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BannerColours {
    /// The average of the bottom rows, where the banner meets the card.
    pub bottom: String,
    /// Whether those rows are close to one flat colour.
    pub flat: bool,
    /// Up to three colours that take up most of the picture, none close to another.
    pub palette: Vec<String>,
}

fn hex(c: [f64; 3]) -> String {
    let v = |x: f64| ((x + 0.5).floor() as i64).clamp(0, 255);
    format!("#{:02x}{:02x}{:02x}", v(c[0]), v(c[1]), v(c[2]))
}

fn apart(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// `analyseBanner`: RGBA pixels, row by row from the top.
pub fn analyse_banner(data: &[u8], width: usize, height: usize) -> BannerColours {
    let rows = ((height as f64 * 0.15 + 0.5).floor() as usize).max(1);
    let from = height.saturating_sub(rows);
    let px = |i: usize| [data[i] as f64, data[i + 1] as f64, data[i + 2] as f64];
    let mut sum = [0.0; 3];
    let mut count = 0usize;
    for y in from..height {
        for x in 0..width {
            let i = (y * width + x) * 4;
            if data[i + 3] < 128 {
                continue;
            }
            let p = px(i);
            (0..3).for_each(|c| sum[c] += p[c]);
            count += 1;
        }
    }
    let mean = if count > 0 { sum.map(|v| v / count as f64) } else { [0.0; 3] };
    let mut spread = 0.0;
    for y in from..height {
        for x in 0..width {
            let i = (y * width + x) * 4;
            if data[i + 3] >= 128 {
                spread += apart(px(i), mean);
            }
        }
    }
    let flat = count > 0 && spread / (count as f64) < 22.0;

    // Sixteen steps a channel: near shades land in one bucket and are
    // averaged there. Kept in the order they're first seen, as a Map is.
    let mut order: Vec<[f64; 4]> = Vec::new();
    let mut at: HashMap<u32, usize> = HashMap::new();
    for i in (0..width * height * 4).step_by(4) {
        if data[i + 3] < 128 {
            continue;
        }
        let key = ((data[i] as u32 >> 4) << 8) | ((data[i + 1] as u32 >> 4) << 4) | (data[i + 2] as u32 >> 4);
        let slot = *at.entry(key).or_insert_with(|| {
            order.push([0.0; 4]);
            order.len() - 1
        });
        let p = px(i);
        let b = &mut order[slot];
        (0..3).for_each(|c| b[c] += p[c]);
        b[3] += 1.0;
    }
    let mut ranked = order;
    // Stable, like `Array.prototype.sort`, so ties keep their first-seen order.
    ranked.sort_by(|a, b| b[3].partial_cmp(&a[3]).expect("counts"));
    let mut picked: Vec<[f64; 3]> = Vec::new();
    for b in ranked {
        if picked.len() == 3 {
            break;
        }
        let c = [b[0] / b[3], b[1] / b[3], b[2] / b[3]];
        if apart(c, mean) > 48.0 && picked.iter().all(|p| apart(*p, c) > 64.0) {
            picked.push(c);
        }
    }
    BannerColours { bottom: hex(mean), flat, palette: picked.into_iter().map(hex).collect() }
}
