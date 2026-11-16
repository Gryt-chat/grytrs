//! `card_extras_fixtures.jsonl` is what `@gryt/ui`'s own `builtinStyles` and
//! `bannerColours` give, written by running them under bun. Randomness is
//! mulberry32 on both sides, and the test banners come from one formula.

use gryt_core::banner_colours::analyse_banner;
use gryt_core::card_builtins::{builtins, random_card_style, style_swatch};
use gryt_core::card_style::{encode, for_wire};
use serde_json::Value;

fn mulberry32(seed: u32) -> impl FnMut() -> f64 {
    let mut a = seed;
    move || {
        a = a.wrapping_add(0x6d2b79f5);
        let mut t = a;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        (t ^ (t >> 14)) as f64 / 4294967296.0
    }
}

fn pixel(n: u64, x: usize, y: usize, w: usize, h: usize) -> [u8; 4] {
    let (xi, yi) = (x as i64, y as i64);
    let b = |v: i64| (v & 255) as u8;
    match n {
        0 => [b(xi * 4), b(yi * 9), 128, 255],
        1 if y as f64 > h as f64 * 0.7 => [30, 60, 200, 255],
        1 => [b(xi * 13 + yi * 7), b(xi * 5), b(yi * 11), 255],
        2 => {
            let left = (x as f64) < w as f64 / 2.0;
            [if left { 240 } else { 20 }, 200, if left { 30 } else { 220 }, if (x + y) % 5 == 0 { 0 } else { 255 }]
        }
        3 => [b((xi * xi + yi) * 3), b((yi * yi + xi) * 5), b(xi * yi * 7), 255],
        _ => [12, 12, 12, 100],
    }
}

#[test]
fn builtins_random_styles_and_banners_match_gryt() {
    let all = builtins();
    let mut counts = [0; 3];
    for line in include_str!("card_extras_fixtures.jsonl").lines().filter(|l| !l.trim().is_empty()) {
        let f: Value = serde_json::from_str(line).unwrap();
        match f["kind"].as_str().unwrap() {
            "builtin" => {
                let b = all.iter().find(|b| b.id == f["id"]).expect("a built-in");
                assert_eq!(b.name, f["name"]);
                assert_eq!(style_swatch(&b.style).css(), f["swatch"], "{}", b.id);
                assert_eq!(encode(&b.style), f["code"], "{}", b.id);
                assert_eq!(for_wire(&b.style).unwrap_or(Value::Null), f["wire"], "{}", b.id);
                counts[0] += 1;
            }
            "random" => {
                let seed = f["seed"].as_u64().unwrap() as u32;
                let style = random_card_style(&mut mulberry32(seed));
                assert_eq!(for_wire(&style).unwrap_or(Value::Null), f["wire"], "seed {seed}");
                assert_eq!(style_swatch(&style).css(), f["swatch"], "seed {seed}");
                counts[1] += 1;
            }
            "banner" => {
                let (n, w, h) = (f["n"].as_u64().unwrap(), f["w"].as_u64().unwrap() as usize, f["h"].as_u64().unwrap() as usize);
                let mut data = vec![0u8; w * h * 4];
                for y in 0..h {
                    for x in 0..w {
                        data[(y * w + x) * 4..][..4].copy_from_slice(&pixel(n, x, y, w, h));
                    }
                }
                let got = analyse_banner(&data, w, h);
                let want = &f["result"];
                assert_eq!(got.bottom, want["bottom"], "banner {n}");
                assert_eq!(got.flat, want["flat"], "banner {n}");
                let palette: Vec<&str> = want["palette"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
                assert_eq!(got.palette, palette, "banner {n}");
                counts[2] += 1;
            }
            other => panic!("unknown row {other}"),
        }
    }
    assert_eq!(counts, [5, 60, 5]);
}
