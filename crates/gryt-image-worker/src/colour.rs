use image::RgbaImage;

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

#[derive(Clone, Debug, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
    pub colour: String,
}

const COLS: usize = 12;
const ROWS: usize = 8;
const MAX_POINTS: usize = 7;
const SPREAD: f32 = 96.0;
const DISTINCT: f32 = 64.0;

pub fn palette(img: &RgbaImage) -> Vec<Point> {
    let (w, h) = (img.width() as usize, img.height() as usize);
    if w == 0 || h == 0 {
        return Vec::new();
    }
    let mut sums = [[0f32; 4]; COLS * ROWS];
    for (x, y, px) in img.enumerate_pixels() {
        let cell = &mut sums[x as usize * COLS / w + y as usize * ROWS / h * COLS];
        let a = f32::from(px[3]) / 255.0;
        for i in 0..3 {
            cell[i] += f32::from(px[i]) * a;
        }
        cell[3] += a;
    }
    let cells: Vec<([f32; 5], f32)> = sums
        .iter()
        .enumerate()
        .filter(|(_, s)| s[3] > 0.0)
        .map(|(i, s)| {
            let (cx, cy) = (((i % COLS) as f32 + 0.5) / COLS as f32, ((i / COLS) as f32 + 0.5) / ROWS as f32);
            ([s[0] / s[3], s[1] / s[3], s[2] / s[3], cx * SPREAD, cy * SPREAD], s[3])
        })
        .collect();
    if cells.is_empty() {
        return Vec::new();
    }
    let dist = |a: &[f32; 5], b: &[f32; 5]| a.iter().zip(b).map(|(p, q)| (p - q) * (p - q)).sum::<f32>().sqrt();
    let nearest = |f: &[f32; 5], centres: &[[f32; 5]]| (0..centres.len()).min_by(|&i, &j| dist(f, &centres[i]).total_cmp(&dist(f, &centres[j]))).unwrap_or(0);
    let spread = |i: usize| cells.iter().map(|c| dist(&cells[i].0, &c.0)).sum::<f32>();
    let medoid = (0..cells.len()).min_by(|&i, &j| spread(i).total_cmp(&spread(j))).unwrap_or(0);
    let mut centres = vec![cells[medoid].0];
    while centres.len() < MAX_POINTS {
        let far = cells.iter().enumerate().map(|(i, c)| (i, centres.iter().map(|k| dist(&c.0, k)).fold(f32::MAX, f32::min))).max_by(|a, b| a.1.total_cmp(&b.1));
        match far {
            Some((i, d)) if d >= DISTINCT => centres.push(cells[i].0),
            _ => break,
        }
    }
    let mut owner = vec![0; cells.len()];
    for _ in 0..4 {
        for (i, c) in cells.iter().enumerate() {
            owner[i] = nearest(&c.0, &centres);
        }
        for (k, centre) in centres.iter_mut().enumerate() {
            let (mut sum, mut n) = ([0f32; 5], 0f32);
            for (c, _) in cells.iter().zip(&owner).filter(|(_, o)| **o == k) {
                for d in 0..5 {
                    sum[d] += c.0[d] * c.1;
                }
                n += c.1;
            }
            if n > 0.0 {
                *centre = sum.map(|s| s / n);
            }
        }
    }
    let mut out: Vec<(f32, Point)> = Vec::new();
    for (k, centre) in centres.iter().enumerate() {
        let members: Vec<&([f32; 5], f32)> = cells.iter().zip(&owner).filter(|(_, o)| **o == k).map(|(c, _)| c).collect();
        let at = members.iter().min_by(|a, b| {
            let d = |c: &[f32; 5]| (c[3] - centre[3]).powi(2) + (c[4] - centre[4]).powi(2);
            d(&a.0).total_cmp(&d(&b.0))
        });
        let Some(at) = at else { continue };
        let round = |v: f32| (f64::from(v) / f64::from(SPREAD) * 100.0).round() / 100.0;
        let hex = |v: f32| v.round().clamp(0.0, 255.0) as u8;
        let colour = format!("#{:02x}{:02x}{:02x}", hex(centre[0]), hex(centre[1]), hex(centre[2]));
        out.push((members.iter().map(|c| c.1).sum(), Point { x: round(at.0[3]), y: round(at.0[4]), colour }));
    }
    out.sort_by(|a, b| b.0.total_cmp(&a.0));
    out.into_iter().map(|(_, p)| p).collect()
}

pub fn to_json(points: &[Point]) -> serde_json::Value {
    points.iter().map(|p| serde_json::json!({ "x": p.x, "y": p.y, "color": p.colour })).collect()
}

pub fn from_json(v: &serde_json::Value) -> Option<Vec<Point>> {
    let unit = |v: &serde_json::Value| v.as_f64().filter(|n| (0.0..=1.0).contains(n));
    let hex = |s: &str| s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase());
    let points = v.as_array().filter(|a| a.len() <= MAX_POINTS)?;
    points.iter().map(|p| Some(Point { x: unit(&p["x"])?, y: unit(&p["y"])?, colour: p["color"].as_str().filter(|s| hex(s))?.to_string() })).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn bin_centre() {
        let img = image::RgbaImage::from_pixel(4, 4, image::Rgba([255, 0, 100, 0]));
        assert_eq!(super::dominant(&img).as_deref(), Some("#f80868"));
    }

    #[test]
    fn two_colours_land_in_their_halves() {
        let img = image::RgbaImage::from_fn(240, 120, |x, _| if x < 120 { image::Rgba([220, 20, 20, 255]) } else { image::Rgba([20, 40, 200, 255]) });
        let points = super::palette(&img);
        assert!(points.len() >= 2 && points.len() <= 7, "{points:?}");
        for p in &points {
            assert!((0.0..=1.0).contains(&p.x) && (0.0..=1.0).contains(&p.y));
            assert_eq!(p.colour, if p.x < 0.5 { "#dc1414" } else { "#1428c8" }, "{p:?}");
        }
        assert!(points.iter().any(|p| p.x < 0.5) && points.iter().any(|p| p.x > 0.5));
        assert_eq!(points, super::palette(&img));
        assert_eq!(super::from_json(&super::to_json(&points)), Some(points));
        assert_eq!(super::from_json(&serde_json::json!([{ "x": 2, "y": 0, "color": "#000000" }])), None);
    }

    #[test]
    fn one_colour_is_one_colour_and_empty_is_nothing() {
        let points = super::palette(&image::RgbaImage::from_pixel(64, 36, image::Rgba([10, 200, 30, 255])));
        assert!(!points.is_empty() && points.iter().all(|p| p.colour == "#0ac81e"));
        assert!(super::palette(&image::RgbaImage::new(0, 0)).is_empty());
        assert!(super::palette(&image::RgbaImage::new(8, 8)).is_empty());
    }
}
