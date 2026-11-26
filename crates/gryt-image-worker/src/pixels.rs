//! Resizing the way sharp sizes it: libvips' shrink maths, a box shrink, then Lanczos3 on
//! premultiplied alpha. Every buffer here is RGBA8.

use image::RgbaImage;

/// `ResolveShrink` and `vips_resize`: the size before any crop. No box height means auto height.
pub fn fit_dims(w: u32, h: u32, bw: u32, bh: Option<u32>, cover: bool, without_enlargement: bool) -> (u32, u32) {
    let (wf, hf) = (f64::from(w), f64::from(h));
    let mut hs = wf / f64::from(bw.max(1));
    let mut vs = match bh {
        Some(bh) => hf / f64::from(bh.max(1)),
        None => hs,
    };
    if bh.is_some() {
        let s = if cover { hs.min(vs) } else { hs.max(vs) };
        (hs, vs) = (s, s);
    }
    if without_enlargement {
        (hs, vs) = (hs.max(1.0), vs.max(1.0));
    }
    (hs, vs) = (hs.min(wf), vs.min(hf));
    (((wf / hs).round() as u32).max(1), ((hf / vs).round() as u32).max(1))
}

/// Sized to fit the box, and cut to it from the centre when `cover`. Only the kept window is
/// computed, so a 10000x1 avatar never becomes a 2560000x256 picture on the way.
pub fn fit(img: RgbaImage, bw: u32, bh: Option<u32>, cover: bool, without_enlargement: bool) -> RgbaImage {
    let (rw, rh) = fit_dims(img.width(), img.height(), bw, bh, cover, without_enlargement);
    match bh {
        Some(bh) if cover => {
            let (cw, ch) = (bw.min(rw), bh.min(rh));
            window(img, (rw, rh), ((rw - cw).div_ceil(2), (rh - ch).div_ceil(2)), (cw, ch))
        }
        _ => resize(img, rw, rh),
    }
}

pub fn resize(img: RgbaImage, w: u32, h: u32) -> RgbaImage {
    window(img, (w, h), (0, 0), (w, h))
}

/// The `size` window at `at` of the picture resized to `full`.
fn window(img: RgbaImage, full: (u32, u32), at: (u32, u32), size: (u32, u32)) -> RgbaImage {
    if img.dimensions() == full && at == (0, 0) && size == full {
        return img;
    }
    let (kx, ky) = (shrink_factor(img.width(), full.0), shrink_factor(img.height(), full.1));
    let mut img = if kx > 1 || ky > 1 { box_shrink(&img, kx, ky) } else { img };
    premultiply(&mut img);
    let (sw, sh) = (img.width() as usize, img.height() as usize);
    let (w, h) = (size.0 as usize, size.1 as usize);
    let across = resample(img.as_raw(), sw, sh, (full.0 as usize, at.0 as usize, w), true);
    let down = resample(&across, w, sh, (full.1 as usize, at.1 as usize, h), false);
    let mut out = RgbaImage::from_raw(size.0, size.1, down).unwrap_or_else(|| RgbaImage::new(size.0, size.1));
    unpremultiply(&mut out);
    out
}

/// Whole steps of box averaging first, so Lanczos only covers the last factor below two and
/// its buffers stay near the output size.
fn shrink_factor(from: u32, to: u32) -> u32 {
    (from / to.max(1)).max(1)
}

/// Alpha-weighted box average, so a transparent pixel's colour doesn't bleed into its neighbours.
fn box_shrink(img: &RgbaImage, kx: u32, ky: u32) -> RgbaImage {
    let (w, h) = img.dimensions();
    let (ow, oh) = (w.div_ceil(kx), h.div_ceil(ky));
    let src = img.as_raw();
    let mut out = vec![0u8; ow as usize * oh as usize * 4];
    let mut sums = vec![[0u64; 5]; ow as usize];
    for oy in 0..oh {
        sums.iter_mut().for_each(|s| *s = [0; 5]);
        for y in oy * ky..((oy + 1) * ky).min(h) {
            let row = &src[y as usize * w as usize * 4..(y as usize + 1) * w as usize * 4];
            for (x, px) in row.chunks_exact(4).enumerate() {
                let s = &mut sums[x / kx as usize];
                let a = u64::from(px[3]);
                s[0] += u64::from(px[0]) * a;
                s[1] += u64::from(px[1]) * a;
                s[2] += u64::from(px[2]) * a;
                s[3] += a;
                s[4] += 1;
            }
        }
        for (ox, s) in sums.iter().enumerate() {
            let at = (oy as usize * ow as usize + ox) * 4;
            let n = s[4].max(1);
            out[at + 3] = ((s[3] + n / 2) / n) as u8;
            for c in 0..3 {
                out[at + c] = if s[3] > 0 { ((s[c] + s[3] / 2) / s[3]) as u8 } else { 0 };
            }
        }
    }
    RgbaImage::from_raw(ow, oh, out).unwrap_or_else(|| RgbaImage::new(ow, oh))
}

fn lanczos3(x: f64) -> f64 {
    if x == 0.0 {
        return 1.0;
    }
    if x.abs() >= 3.0 {
        return 0.0;
    }
    let px = std::f64::consts::PI * x;
    3.0 * px.sin() * (px / 3.0).sin() / (px * px)
}

/// Taps for outputs `start..start + count` of a resize from `n_src` to `n_full`.
fn weights(n_src: usize, (n_full, start, count): (usize, usize, usize)) -> Vec<(usize, Vec<f32>)> {
    let scale = n_src as f64 / n_full as f64;
    let fscale = scale.max(1.0);
    let support = 3.0 * fscale;
    (start..start + count)
        .map(|o| {
            let center = (o as f64 + 0.5) * scale;
            let start = ((center - support).floor().max(0.0) as usize).min(n_src.saturating_sub(1));
            let end = ((center + support).ceil() as usize).clamp(start + 1, n_src);
            let mut ws: Vec<f64> = (start..end).map(|i| lanczos3((i as f64 + 0.5 - center) / fscale)).collect();
            let sum: f64 = ws.iter().sum();
            if sum.abs() < 1e-9 {
                ws.iter_mut().for_each(|w| *w = 0.0);
                ws[0] = 1.0;
            } else {
                ws.iter_mut().for_each(|w| *w /= sum);
            }
            (start, ws.into_iter().map(|w| w as f32).collect())
        })
        .collect()
}

/// One pass of the separable filter: across makes `count x sh`, down makes `sw x count`.
fn resample(src: &[u8], sw: usize, sh: usize, dst: (usize, usize, usize), across: bool) -> Vec<u8> {
    let (n_src, lines) = if across { (sw, sh) } else { (sh, sw) };
    let n_dst = dst.2;
    let ws = weights(n_src, dst);
    let ow = if across { n_dst } else { sw };
    let mut out = vec![0u8; if across { n_dst * sh } else { sw * n_dst } * 4];
    for line in 0..lines {
        for (o, (start, taps)) in ws.iter().enumerate() {
            let mut acc = [0f32; 4];
            for (k, w) in taps.iter().enumerate() {
                let i = start + k;
                let at = if across { (line * sw + i) * 4 } else { (i * sw + line) * 4 };
                for c in 0..4 {
                    acc[c] += w * f32::from(src[at + c]);
                }
            }
            let at = if across { (line * ow + o) * 4 } else { (o * ow + line) * 4 };
            for c in 0..4 {
                out[at + c] = acc[c].round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    out
}

fn premultiply(img: &mut RgbaImage) {
    for px in img.pixels_mut() {
        let a = u16::from(px[3]);
        for c in 0..3 {
            px[c] = ((u16::from(px[c]) * a + 127) / 255) as u8;
        }
    }
}

fn unpremultiply(img: &mut RgbaImage) {
    for px in img.pixels_mut() {
        let a = u32::from(px[3]);
        if a == 0 || a == 255 {
            continue;
        }
        for c in 0..3 {
            px[c] = ((u32::from(px[c]) * 255 + a / 2) / a).min(255) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_like_sharp() {
        assert_eq!(fit_dims(1000, 500, 4096, Some(4096), false, true), (1000, 500));
        assert_eq!(fit_dims(8000, 2000, 4096, Some(4096), false, true), (4096, 1024));
        assert_eq!(fit_dims(300, 200, 256, Some(256), true, false), (384, 256));
        assert_eq!(fit_dims(1000, 100, 512, Some(128), false, true), (512, 51));
        assert_eq!(fit_dims(640, 480, 320, None, true, true), (320, 240));
        assert_eq!(fit_dims(100, 80, 320, None, true, true), (100, 80));
    }

    #[test]
    fn cover_cuts_to_the_box() {
        let img = fit(RgbaImage::new(300, 200), 256, Some(256), true, false);
        assert_eq!(img.dimensions(), (256, 256));
        let big = fit(RgbaImage::from_pixel(5000, 3, image::Rgba([10, 20, 30, 255])), 128, Some(128), true, false);
        assert_eq!(big.dimensions(), (128, 128));
        assert_eq!(big.get_pixel(5, 5).0, [10, 20, 30, 255]);
        let thin = fit(RgbaImage::new(10000, 1), 256, Some(256), true, false);
        assert_eq!(thin.dimensions(), (256, 256));
    }
}
