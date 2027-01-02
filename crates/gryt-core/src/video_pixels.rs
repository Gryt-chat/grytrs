pub fn nv12_len(width: usize, height: usize) -> usize {
    width * height + width.div_ceil(2) * 2 * height.div_ceil(2)
}

// The picture out of a decoder's own buffer, where each row can be longer and there can be more rows. None when the buffer is too short for it.
pub fn nv12_cut(raw: &[u8], (stride, rows): (usize, usize), (width, height): (usize, usize)) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(nv12_len(width, height));
    for y in 0..height {
        out.extend_from_slice(raw.get(y * stride..y * stride + width)?);
    }
    let colour = raw.get(stride * rows..)?;
    for y in 0..height.div_ceil(2) {
        out.extend_from_slice(colour.get(y * stride..y * stride + width.div_ceil(2) * 2)?);
    }
    Some(out)
}

pub fn bgra_to_nv12(width: usize, height: usize, bgra: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; nv12_len(width, height)];
    let (y_plane, uv) = out.split_at_mut(width * height);
    for (i, px) in bgra.chunks_exact(4).take(width * height).enumerate() {
        let (b, g, r) = (px[0] as i32, px[1] as i32, px[2] as i32);
        y_plane[i] = (16 + ((47 * r + 157 * g + 16 * b + 128) >> 8)) as u8;
    }
    let cw = width.div_ceil(2);
    for cy in 0..height.div_ceil(2) {
        for cx in 0..cw {
            let (mut r, mut g, mut b) = (0, 0, 0);
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let x = (cx * 2 + dx).min(width - 1);
                let y = (cy * 2 + dy).min(height - 1);
                let p = &bgra[(y * width + x) * 4..];
                (b, g, r) = (b + p[0] as i32, g + p[1] as i32, r + p[2] as i32);
            }
            let (r, g, b) = (r / 4, g / 4, b / 4);
            uv[(cy * cw + cx) * 2] = (128 + ((-26 * r - 86 * g + 112 * b + 128) >> 8)).clamp(0, 255) as u8;
            uv[(cy * cw + cx) * 2 + 1] = (128 + ((112 * r - 102 * g - 10 * b + 128) >> 8)).clamp(0, 255) as u8;
        }
    }
    out
}

pub fn nv12_to_bgra(width: usize, height: usize, nv12: &[u8]) -> Vec<u8> {
    let mut out = vec![255u8; width * height * 4];
    let cw = width.div_ceil(2);
    let uv = &nv12[width * height..];
    for y in 0..height {
        for x in 0..width {
            let c = nv12[y * width + x] as i32 - 16;
            let at = ((y / 2) * cw + x / 2) * 2;
            let (d, e) = (uv[at] as i32 - 128, uv[at + 1] as i32 - 128);
            let px = &mut out[(y * width + x) * 4..];
            px[0] = ((298 * c + 541 * d + 128) >> 8).clamp(0, 255) as u8;
            px[1] = ((298 * c - 55 * d - 136 * e + 128) >> 8).clamp(0, 255) as u8;
            px[2] = ((298 * c + 459 * e + 128) >> 8).clamp(0, 255) as u8;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn worst(a: &[u8], b: &[u8]) -> i32 {
        a.iter().zip(b).map(|(x, y)| (*x as i32 - *y as i32).abs()).max().unwrap()
    }

    #[test]
    fn flat_colours_come_back_within_two() {
        for (b, g, r) in [(0, 0, 0), (255, 255, 255), (0, 0, 255), (0, 255, 0), (255, 0, 0), (0x8b, 0x5c, 0xf6)] {
            let bgra: Vec<u8> = [b, g, r, 255].repeat(16);
            let back = nv12_to_bgra(4, 4, &bgra_to_nv12(4, 4, &bgra));
            assert!(worst(&bgra, &back) <= 2, "{r},{g},{b} came back as {:?}", &back[..4]);
        }
    }

    #[test]
    fn black_and_white_land_on_the_limited_range_ends() {
        let nv12 = bgra_to_nv12(2, 2, &[0, 0, 0, 255].repeat(4));
        assert_eq!(&nv12[..], &[16, 16, 16, 16, 128, 128]);
        let nv12 = bgra_to_nv12(2, 2, &[255, 255, 255, 255].repeat(4));
        assert_eq!(&nv12[..], &[235, 235, 235, 235, 128, 128]);
    }

    #[test]
    fn odd_sizes_round_the_chroma_up() {
        assert_eq!(nv12_len(3, 3), 9 + 8);
        let bgra = [10, 20, 30, 255].repeat(9);
        let back = nv12_to_bgra(3, 3, &bgra_to_nv12(3, 3, &bgra));
        assert_eq!(back.len(), 36);
        assert!(worst(&bgra, &back) <= 2);
    }

    #[test]
    fn a_picture_is_cut_out_of_a_bigger_buffer_and_never_out_of_a_short_one() {
        // Three wide and three high, in rows of five, with one row to spare before the colours.
        let raw: Vec<u8> = (0..30).collect();
        let want = [0, 1, 2, 5, 6, 7, 10, 11, 12, 20, 21, 22, 23, 25, 26, 27, 28];
        assert_eq!(nv12_cut(&raw, (5, 4), (3, 3)).unwrap(), want);
        assert_eq!((nv12_cut(&raw[..28], (5, 4), (3, 3)), nv12_cut(&raw[..9], (5, 4), (3, 3)), nv12_cut(&[], (0, 0), (0, 0))), (None, None, Some(vec![])));
    }
}
