use std::collections::HashMap;

// The colour most of the picture has. Greys count for little, so a dark edge doesn't win over the logo.
pub fn common(pixels: impl Iterator<Item = [u8; 4]>) -> Option<u32> {
    let mut bins: HashMap<[u8; 3], (f32, [f32; 3])> = HashMap::new();
    for [r, g, b, a] in pixels.filter(|p| p[3] > 127) {
        let (hi, lo) = (r.max(g).max(b) as f32, r.min(g).min(b) as f32);
        let weight = 0.05 + (hi - lo) / 255.0;
        let bin = bins.entry([r >> 5, g >> 5, b >> 5]).or_default();
        bin.0 += weight * a as f32;
        for (sum, c) in bin.1.iter_mut().zip([r, g, b]) {
            *sum += weight * a as f32 * c as f32;
        }
    }
    let (total, sums) = bins.into_values().max_by(|a, b| a.0.total_cmp(&b.0))?;
    Some(sums.iter().fold(0, |rgb, c| rgb << 8 | (c / total).round() as u32))
}

pub fn of_svg(svg: &str) -> Option<u32> {
    let hex = |s: &str| s.get(..6).and_then(|h| u32::from_str_radix(h, 16).ok());
    common(svg.split('#').skip(1).filter_map(hex).map(|c| [(c >> 16) as u8, (c >> 8) as u8, c as u8, 255]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_strip_takes_the_logo_colour_over_a_dark_edge() {
        let dark = std::iter::repeat_n([20, 18, 24, 255], 60);
        let purple = std::iter::repeat_n([140, 60, 250, 255], 40);
        assert_eq!(common(dark.chain(purple)), Some(0x8c3cfa));
        assert_eq!(common(std::iter::repeat_n([80, 80, 80, 255], 4)), Some(0x505050));
        assert_eq!(common(std::iter::repeat_n([255, 0, 0, 0], 4)), None);
    }
}
