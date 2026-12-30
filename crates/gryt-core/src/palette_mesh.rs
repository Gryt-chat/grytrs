use crate::links::PalettePoint;

const SIDE: u32 = 32;

// Six colours of a picture shrunk to 3 by 2, or 2 by 3 when it's tall, as an upload sends them.
pub fn grid(w: u32, h: u32) -> (u32, u32) {
    if w >= h { (3, 2) } else { (2, 3) }
}

pub fn palette(w: u32, h: u32, colours: impl Iterator<Item = Option<[u8; 3]>>) -> String {
    let (cols, rows) = grid(w, h);
    let at = |i: u32, n: u32| (f64::from(2 * i + 1) / f64::from(2 * n) * 100.0).round() / 100.0;
    let points: Vec<_> = colours
        .zip(0..cols * rows)
        .filter_map(|(c, i)| c.map(|[r, g, b]| serde_json::json!({ "x": at(i % cols, cols), "y": at(i / cols, rows), "color": format!("#{r:02x}{g:02x}{b:02x}") })))
        .collect();
    serde_json::Value::from(points).to_string()
}

// A channel banner is sampled in an 8 by 8 grid.
pub const BANNER: u32 = 8;

// The average colour of each cell of an n by n grid, at its centre. RGBA, or BGRA for a video frame.
pub fn cells(w: u32, h: u32, px: &[u8], bgra: bool, n: u32) -> Vec<PalettePoint> {
    if w == 0 || h == 0 || px.len() < (w * h * 4) as usize {
        return Vec::new();
    }
    let edge = |i: u32, side: u32| (i * side / n, ((i + 1) * side / n).max(i * side / n + 1).min(side));
    let mut out = Vec::with_capacity((n * n) as usize);
    for cy in 0..n {
        for cx in 0..n {
            let ((x0, x1), (y0, y1)) = (edge(cx, w), edge(cy, h));
            let step = ((x1 - x0).max(y1 - y0) / 32).max(1) as usize;
            let (mut sum, mut count) = ([0u64; 3], 0u64);
            for y in (y0..y1).step_by(step) {
                for x in (x0..x1).step_by(step) {
                    let p = &px[((y * w + x) * 4) as usize..][..4];
                    if p[3] > 31 {
                        let rgb = if bgra { [p[2], p[1], p[0]] } else { [p[0], p[1], p[2]] };
                        sum.iter_mut().zip(rgb).for_each(|(s, c)| *s += u64::from(c));
                        count += 1;
                    }
                }
            }
            if count > 0 {
                let [r, g, b] = sum.map(|s| (s / count) as u32);
                out.push(PalettePoint { x: (cx as f32 + 0.5) / n as f32, y: (cy as f32 + 0.5) / n as f32, colour: (r << 16) | (g << 8) | b });
            }
        }
    }
    out
}

pub fn to_json(points: &[PalettePoint]) -> serde_json::Value {
    let at = |v: f32| (f64::from(v) * 1000.0).round() / 1000.0;
    points.iter().map(|p| serde_json::json!({ "x": at(p.x), "y": at(p.y), "color": format!("#{:06x}", p.colour) })).collect()
}

pub fn size(w: u32, h: u32) -> (u32, u32) {
    let short = |a: u32, b: u32| ((SIDE as f32 * a as f32 / b.max(1) as f32).round() as u32).clamp(1, SIDE);
    if w >= h { (SIDE, short(h, w)) } else { (short(w, h), SIDE) }
}

#[test]
fn a_banner_is_sampled_cell_by_cell_where_each_cell_sits() {
    let px: Vec<u8> = (0..16 * 8).flat_map(|i| if i % 16 < 8 { [200, 0, 0, 255] } else { [0, 0, 200, 255] }).collect();
    let points = cells(16, 8, &px, false, BANNER);
    assert_eq!(points.len(), 64);
    assert_eq!((points[0].x, points[0].y, points[0].colour, points[7].colour), (0.0625, 0.0625, 0xc80000, 0x0000c8));
    assert_eq!(cells(16, 8, &px, true, 2)[0].colour, 0x0000c8);
    assert!(cells(16, 8, &px[..10], false, BANNER).is_empty());
    let back = crate::links::read_palette_up_to(&to_json(&points), 64);
    assert_eq!((back.len(), back[63].x, back[63].colour), (64, 0.938, 0x0000c8));
}

// RGBA, opaque. Inverse distance weighting at power 2, measured at the picture's own shape.
pub fn mesh(points: &[PalettePoint], w: u32, h: u32) -> Vec<u8> {
    let (fw, fh) = (w as f32, h as f32);
    let long = fw.max(fh);
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let (u, v) = ((x as f32 + 0.5) / fw, (y as f32 + 0.5) / fh);
            let (mut sum, mut total) = ([0.0f32; 3], 0.0f32);
            for p in points {
                let (dx, dy) = ((u - p.x) * fw / long, (v - p.y) * fh / long);
                let weight = 1.0 / (dx * dx + dy * dy + 0.02);
                for (c, shift) in sum.iter_mut().zip([16, 8, 0]) {
                    *c += weight * ((p.colour >> shift) & 0xff) as f32;
                }
                total += weight;
            }
            out.extend(sum.map(|c| (c / total).round().clamp(0.0, 255.0) as u8));
            out.push(255);
        }
    }
    out
}
