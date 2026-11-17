//! `card_colour_fixtures.tsv` is what `@gryt/ui`'s own `colour.ts` gives for
//! 20 colours and 6 gradients, written by running that file under bun.

use gryt_core::card_colour::{band_colours, full_colours, oklch, owl_gradient, to_fixed, Pick};

fn pick(c1: &str, c2: &str, angle: &str, mode: &str) -> Pick {
    Pick { gradient: mode == "gradient", c1: c1.into(), c2: c2.into(), angle: angle.parse().unwrap() }
}

#[test]
fn card_colours_match_gryt() {
    let text = include_str!("card_colour_fixtures.tsv");
    let mut checked = 0;
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let f: Vec<&str> = line.split('\t').collect();
        match f[0] {
            "oklch" => {
                let k = oklch(f[1]);
                assert_eq!([to_fixed(k.l, 9), to_fixed(k.c, 9)], [f[2], f[3]], "oklch {}", f[1]);
                // A grey's hue is atan2 of two numbers near 1e-8, so its last digit is noise that differs by machine.
                if k.c < 1e-6 {
                    assert!((k.h - f[4].parse::<f64>().unwrap()).abs() < 1e-5, "oklch {} hue {}", f[1], k.h);
                } else {
                    assert_eq!(to_fixed(k.h, 6), f[4], "oklch {}", f[1]);
                }
            }
            "full" => {
                let r = full_colours(&pick(f[1], f[2], f[3], f[4]));
                let got = [
                    r.dark.to_string(),
                    r.hue.to_string(),
                    r.ink,
                    r.muted,
                    r.bg,
                    r.mid,
                    r.raw,
                    to_fixed(r.worst, 6),
                    r.ends.join(","),
                    r.ink_hex,
                    r.muted_hex,
                ];
                assert_eq!(got.iter().map(String::as_str).collect::<Vec<_>>(), f[5..].to_vec(), "full {} {}", f[1], f[2]);
            }
            "band" => {
                let r = band_colours(&pick(f[1], f[2], f[3], f[4]));
                let got = [
                    r.hue.to_string(),
                    r.base,
                    r.band_bg,
                    r.band,
                    r.ink,
                    r.btn_ink,
                    r.pat,
                    format!("{},{}", to_fixed(r.band_l[0], 6), to_fixed(r.band_l[1], 6)),
                    r.dark_ink.to_string(),
                ];
                assert_eq!(got.iter().map(String::as_str).collect::<Vec<_>>(), f[5..].to_vec(), "band {} {}", f[1], f[2]);
            }
            "owl" => {
                let o = owl_gradient(f[1]);
                assert_eq!((o.c2.as_str(), o.angle.to_string().as_str()), (f[2], f[3]), "owl {}", f[1]);
            }
            other => panic!("unknown row {other}"),
        }
        checked += 1;
    }
    assert_eq!(checked, 92);
}
