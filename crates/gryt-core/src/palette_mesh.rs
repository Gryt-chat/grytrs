use crate::links::PalettePoint;

const SIDE: u32 = 32;

pub fn size(w: u32, h: u32) -> (u32, u32) {
    let short = |a: u32, b: u32| ((SIDE as f32 * a as f32 / b.max(1) as f32).round() as u32).clamp(1, SIDE);
    if w >= h { (SIDE, short(h, w)) } else { (short(w, h), SIDE) }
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
