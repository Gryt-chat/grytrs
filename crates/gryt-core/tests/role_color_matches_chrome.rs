//! `role_color` against what Chrome makes of `readableRoleColor`'s CSS.

use gryt_core::role_color::{band, readable};

#[test]
fn matches_chrome() {
    let mut checked = 0;
    for line in include_str!("role_color_fixtures.tsv").lines().filter(|l| !l.starts_with('#') && !l.is_empty()) {
        let cols: Vec<&str> = line.split('\t').collect();
        let rgb = u32::from_str_radix(cols[0], 16).unwrap();
        let dark = cols[1] == "dark";
        let want: Vec<f64> = cols[2].split(' ').map(|v| v.parse().unwrap()).collect();
        let (l, c, h) = band(rgb, dark);
        assert!((l - want[0]).abs() < 1e-4, "{line}: L {l}");
        assert!((c - want[1]).abs() < 1e-4, "{line}: C {c}");
        if want[1] > 1e-3 {
            assert!((h - want[2]).abs() < 0.05, "{line}: h {h}");
        }
        let got = readable(rgb, dark);
        let px = u32::from_str_radix(cols[3], 16).unwrap();
        for shift in [16, 8, 0] {
            let (a, b) = ((got >> shift) & 0xff, (px >> shift) & 0xff);
            assert!(a.abs_diff(b) <= 1, "{line}: got {got:06x}");
        }
        checked += 1;
    }
    assert_eq!(checked, 30);
}
