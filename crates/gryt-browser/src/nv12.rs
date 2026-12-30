use gryt_core::video_pixels::nv12_len;

fn luma(row: &[u8], out: &mut [u8]) {
    for (px, y) in row.chunks_exact(4).zip(out) {
        *y = ((16 * 256 + 128 + 47 * u32::from(px[2]) + 157 * u32::from(px[1]) + 16 * u32::from(px[0])) >> 8) as u8;
    }
}

fn chroma(top: &[u8], bottom: &[u8], out: &mut [u8]) {
    for ((a, b), uv) in top.chunks_exact(8).zip(bottom.chunks_exact(8)).zip(out.chunks_exact_mut(2)) {
        let mean = |i: usize| (i32::from(a[i]) + i32::from(a[i + 4]) + i32::from(b[i]) + i32::from(b[i + 4])) / 4;
        let (blue, green, red) = (mean(0), mean(1), mean(2));
        uv[0] = (128 + ((-26 * red - 86 * green + 112 * blue + 128) >> 8)) as u8;
        uv[1] = (128 + ((112 * red - 102 * green - 10 * blue + 128) >> 8)) as u8;
    }
}

pub fn from_bgrx(width: usize, height: usize, stride: usize, bgrx: &[u8], threads: usize) -> Option<Vec<u8>> {
    if width < 2 || height < 2 || !width.is_multiple_of(2) || !height.is_multiple_of(2) || stride < width * 4 || bgrx.len() < stride * (height - 1) + width * 4 {
        return None;
    }
    let mut out = vec![0u8; nv12_len(width, height)];
    let (ys, uvs) = out.split_at_mut(width * height);
    let pairs = (height / 2).div_ceil(threads.max(1));
    std::thread::scope(|s| {
        for (n, (ys, uvs)) in ys.chunks_mut(pairs * 2 * width).zip(uvs.chunks_mut(pairs * width)).enumerate() {
            let mut work = move || {
                for (i, (y2, uv)) in ys.chunks_exact_mut(width * 2).zip(uvs.chunks_exact_mut(width)).enumerate() {
                    let row = |y: usize| &bgrx[y * stride..][..width * 4];
                    let y = (n * pairs + i) * 2;
                    let (first, second) = y2.split_at_mut(width);
                    luma(row(y), first);
                    luma(row(y + 1), second);
                    chroma(row(y), row(y + 1), uv);
                }
            };
            if threads > 1 { drop(s.spawn(work)) } else { work() }
        }
    });
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noise(n: usize) -> Vec<u8> {
        let mut x = 1u32;
        (0..n).map(|_| { x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223); (x >> 24) as u8 }).collect()
    }

    #[test]
    fn it_matches_the_one_the_desktop_uses_for_every_split() {
        let (w, h) = (34, 22);
        let packed = noise(w * h * 4);
        let want = gryt_core::video_pixels::bgra_to_nv12(w, h, &packed);
        let stride = w * 4 + 12;
        let padded: Vec<u8> = packed.chunks(w * 4).flat_map(|r| r.iter().copied().chain([9; 12])).collect();
        for threads in [1, 2, 3, 5, 64] {
            assert_eq!(from_bgrx(w, h, stride, &padded, threads).unwrap(), want, "{threads} threads");
        }
    }

    #[test]
    fn odd_sizes_and_short_pictures_are_refused() {
        assert!(from_bgrx(3, 2, 12, &[0; 24], 1).is_none());
        assert!(from_bgrx(4, 4, 16, &[0; 63], 1).is_none());
        assert!(from_bgrx(4, 4, 12, &[0; 64], 1).is_none());
    }

    #[test]
    #[ignore]
    fn how_long_a_picture_takes() {
        for (w, h) in [(1280, 720), (1920, 1080), (2560, 1440)] {
            let b = noise(w * h * 4);
            for threads in [1, 2, 4] {
                let t = std::time::Instant::now();
                for _ in 0..50 {
                    std::hint::black_box(from_bgrx(w, h, w * 4, &b, threads));
                }
                println!("{w}x{h} on {threads}: {:.2} ms", t.elapsed().as_secs_f64() * 20.0);
            }
        }
    }
}
