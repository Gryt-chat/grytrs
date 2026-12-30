use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

// The phone's guide owl (mobile GuideOwl.tsx), drawn from Sivert's 1269x1269 SVGs.
pub const VIEWBOX: f64 = 1269.0;
const BODY: &str = "M239.884 926.727C243.177 913.113 242.794 851.152 242.071 836.363C230.602 602.556 406.03 433.2 637.883 440.21C750.663 443.622 841.202 464.015 924.829 548.432C1033.22 657.844 1030.99 781.939 1029.39 923.973C1102.85 1095.97 1117.85 1252.44 1051.04 1433.1C1032.39 1483.53 989.484 1553.75 947.424 1588.24C912.887 1608.89 877.59 1629.9 836.658 1634.74C832.219 1646.93 830.654 1655.2 821.017 1663.62C793.478 1665.11 794.79 1661.41 772.95 1681.58C758.767 1683.54 758.022 1683.81 743.87 1673.16C742.161 1671.87 740.462 1670.55 738.781 1669.22C709.405 1671.33 706.188 1677.57 689.593 1650.62L584.224 1650.57C553.04 1696.05 558.299 1651.27 514.512 1680.99C497.577 1682.23 476.439 1669.75 459.62 1664.75C444.063 1660.12 441.786 1652.15 435.301 1637.28C382.307 1626.86 364.426 1604.86 325.482 1588.89C278.119 1554.18 236.54 1481 216.794 1427.04C153.339 1253.63 166.099 1092.41 239.884 926.727Z";
const SIDE_R: &str = "M1029.39 923.973C1102.85 1095.97 1117.85 1252.44 1051.04 1433.1C1032.39 1483.53 989.485 1553.75 947.425 1588.24C859.821 1463.12 860.363 1205.86 936.599 1078.79C968.216 1026.09 1002.73 980.645 1029.39 923.973Z";
const SIDE_L: &str = "M239.884 926.729C270.912 985.743 311.074 1036.21 341.458 1091.53C409.026 1214.55 404.418 1380.04 362.221 1510.7C353.875 1535.49 343.002 1568.3 325.482 1588.9C278.119 1554.18 236.54 1481.01 216.794 1427.04C153.339 1253.63 166.099 1092.41 239.884 926.729Z";
const FACE: &str = "M767.297 602C851.152 602 919.665 649.641 924.194 732.172H924.434C924.434 733.836 924.418 735.498 924.389 737.16C924.418 738.397 924.434 739.638 924.434 740.882C924.434 749.32 923.765 757.603 922.478 765.68C919.385 792.102 912.642 818.026 902.397 842.702C887.848 877.744 866.523 909.584 839.641 936.404C812.758 963.224 780.844 984.499 745.72 999.014C710.597 1013.53 672.951 1021 634.934 1021C596.916 1021 559.27 1013.53 524.147 999.014C489.023 984.499 457.109 963.224 430.226 936.404C403.344 909.584 382.019 877.744 367.471 842.702C357.226 818.026 350.482 792.103 347.388 765.681C346.102 757.604 345.434 749.321 345.434 740.882C345.434 739.638 345.448 738.397 345.477 737.16C345.449 735.498 345.434 733.836 345.434 732.172H345.673C350.203 649.641 418.716 602 502.571 602C558.155 602 631.63 633.119 634.934 633.119C638.237 633.119 711.713 602 767.297 602Z";
const EYE_R: &str = "M760.051 694.204C788.025 684.093 818.879 698.712 828.776 726.765C838.673 754.817 823.824 785.563 795.698 795.251C767.873 804.834 737.528 790.175 727.736 762.42C717.944 734.664 732.374 704.207 760.051 694.204Z";
const EYE_L: &str = "M473.864 694.19C501.693 684.202 532.345 698.687 542.299 726.53C552.25 754.373 537.727 785.01 509.876 794.93C482.072 804.831 451.504 790.338 441.571 762.546C431.634 734.751 446.085 704.16 473.864 694.19Z";
const BEAK: &str = "M634.792 822.192C631.245 822.171 638.811 822.212 634.792 822.192C695.037 822.544 659.003 889.612 638.519 925.83C636.937 928.626 632.85 928.515 631.379 925.658C612.549 889.101 574.755 822.191 634.792 822.192Z";
const RING: &str = "M1237 634.5C1237 967.252 967.252 1237 634.5 1237C301.748 1237 32 967.252 32 634.5C32 301.748 301.748 32 634.5 32C967.252 32 1237 301.748 1237 634.5Z";
const PAW_L: &str = "M224.1 1151.99C139.348 1116.1 166.663 955.814 225.979 945.417C285.295 935.02 319.127 971.358 347.688 1006.92C376.248 1042.48 394.538 1068.39 378.619 1101.54C362.701 1134.68 308.852 1187.87 224.1 1151.99Z";
const PAW_R: &str = "M1038.77 1145.99C1123.52 1110.1 1096.21 949.814 1036.89 939.417C977.576 929.02 943.744 965.358 915.183 1000.92C886.623 1036.48 868.333 1062.39 884.252 1095.54C900.17 1128.68 954.019 1181.87 1038.77 1145.99Z";
const ARM: &str = "M1026.84 864.43C1026.84 864.43 911.832 967.518 993.822 1061.01C1075.81 1154.5 1192.83 1185.88 1228.31 1195C1263.79 1204.13 1334.34 1218.55 1357.84 1212.51C1381.35 1206.46 1380.8 1183.51 1337.31 1119.01C1293.81 1054.51 1278.29 1037.2 1219.31 986.009C1160.33 934.819 1081.19 876.113 1026.84 864.43Z";
const DISC: &str = "M1238.5 634.5C1238.5 968.08 968.08 1238.5 634.5 1238.5C300.92 1238.5 30.5 968.08 30.5 634.5C30.5 300.92 300.92 30.5 634.5 30.5C968.08 30.5 1238.5 300.92 1238.5 634.5Z";

const PATHS: [(&str, &str); 12] = [
    ("disc", DISC), ("body", BODY), ("side_r", SIDE_R), ("side_l", SIDE_L), ("face", FACE), ("eye_l", EYE_L), ("eye_r", EYE_R),
    ("beak", BEAK), ("ring", RING), ("paw_l", PAW_L), ("paw_r", PAW_R), ("arm", ARM),
];
const PIVOT: (f64, f64) = (1010.0, 905.0);
const ARM_ANGLE: f64 = 46.0;
const EYES: [(f64, f64); 2] = [(492.0, 744.0), (778.0, 745.0)];

// Absolute M, L, H, V, C, Q and Z only: the owl's paths use nothing else.
pub fn segments(d: &str) -> Vec<Value> {
    let mut out = Vec::new();
    let mut nums = Vec::new();
    let mut cmd = ' ';
    let (mut x, mut y) = (0.0, 0.0);
    let mut flush = |cmd: char, nums: &mut Vec<f64>, out: &mut Vec<Value>| {
        let take = match cmd { 'M' | 'L' => 2, 'H' | 'V' => 1, 'C' => 6, 'Q' => 4, _ => 0 };
        for n in nums.chunks(take.max(1)).filter(|c| take > 0 && c.len() == take) {
            let (op, pts): (&str, Vec<f64>) = match cmd {
                'H' => ("L", vec![n[0], y]),
                'V' => ("L", vec![x, n[0]]),
                c => (match c { 'M' => "M", 'L' => "L", 'C' => "C", _ => "Q" }, n.to_vec()),
            };
            (x, y) = (pts[pts.len() - 2], pts[pts.len() - 1]);
            let mut seg = vec![json!(op)];
            seg.extend(pts.iter().map(|p| json!((p * 1000.0).round() / 1000.0)));
            out.push(Value::Array(seg));
        }
        nums.clear();
    };
    let mut num = String::new();
    for ch in d.chars().chain(std::iter::once(' ')) {
        if ch.is_ascii_digit() || ch == '.' || (ch == '-' && num.is_empty()) {
            num.push(ch);
            continue;
        }
        if !num.is_empty() {
            nums.push(num.parse().unwrap_or(0.0));
            num.clear();
        }
        if ch == '-' {
            num.push(ch);
        } else if ch.is_ascii_alphabetic() {
            flush(cmd, &mut nums, &mut out);
            cmd = ch;
            if ch == 'Z' {
                out.push(json!(["Z"]));
            }
        }
    }
    flush(cmd, &mut nums, &mut out);
    out
}

pub fn paths() -> Value {
    Value::Object(PATHS.iter().map(|(name, d)| (name.to_string(), Value::Array(segments(d)))).collect())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Mood {
    #[default]
    Open,
    Happy,
    Wink,
    Focus,
    Scared,
    Squint,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct Pose {
    #[serde(default)]
    pub look_x: f64,
    #[serde(default)]
    pub look_y: f64,
    #[serde(default)]
    pub rise: f64,
    #[serde(default)]
    pub arm: f64,
    #[serde(default)]
    pub aim: f64,
    #[serde(default)]
    pub left: bool,
    #[serde(default)]
    pub shift: f64,
    #[serde(default)]
    pub paws: f64,
    #[serde(default)]
    pub mood: Mood,
    #[serde(default)]
    pub now: f64,
    #[serde(default)]
    pub talking: bool,
    #[serde(default)]
    pub still: bool,
    #[serde(default)]
    pub px: f64,
}

type M = [f64; 6];
const I: M = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
fn mul(a: M, b: M) -> M {
    [a[0] * b[0] + a[2] * b[1], a[1] * b[0] + a[3] * b[1], a[0] * b[2] + a[2] * b[3], a[1] * b[2] + a[3] * b[3], a[0] * b[4] + a[2] * b[5] + a[4], a[1] * b[4] + a[3] * b[5] + a[5]]
}
fn shift(x: f64, y: f64) -> M {
    [1.0, 0.0, 0.0, 1.0, x, y]
}
fn sc(x: f64, y: f64) -> M {
    [x, 0.0, 0.0, y, 0.0, 0.0]
}
fn rot(deg: f64, cx: f64, cy: f64) -> M {
    let (s, c) = deg.to_radians().sin_cos();
    mul(shift(cx, cy), mul([c, s, -s, c, 0.0, 0.0], shift(-cx, -cy)))
}

// Shut for 140ms every 4.3s, and every third time a double blink.
pub fn blink_at(t: f64) -> f64 {
    let k = t.rem_euclid(4300.0);
    let one = |from: f64| if k > from && k < from + 140.0 { ((k - from) / 140.0 * std::f64::consts::PI).sin() } else { 0.0 };
    one(4000.0).max(if (t / 4300.0).floor() as i64 % 3 == 0 { one(3780.0) } else { 0.0 })
}

fn arc(c: (f64, f64), down: bool) -> Value {
    let (x, y) = c;
    if down { json!([["M", x - 50.0, y - 6.0], ["Q", x, y + 34.0, x + 50.0, y - 6.0]]) } else { json!([["M", x - 52.0, y + 18.0], ["Q", x, y - 46.0, x + 52.0, y + 18.0]]) }
}

fn fill(path: Value, colour: &str, opacity: f64, m: M, clip: bool) -> Value {
    json!({ "path": path, "fill": colour, "opacity": opacity, "t": m, "clip": clip })
}

fn stroke(path: Value, colour: &str, width: f64, m: M, clip: bool) -> Value {
    json!({ "path": path, "stroke": colour, "width": width, "opacity": 1.0, "t": m, "clip": clip })
}

// The web's 4 units are under half a pixel at 96px, so a drawn size gets a one pixel shadow instead.
fn shadow_units(px: f64) -> f64 {
    if px > 0.0 { VIEWBOX / px } else { 4.0 }
}

// What mobile Owl draws for a pose, back to front, in viewBox units. A named path comes from paths().
pub fn scene(p: &Pose) -> Vec<Value> {
    let dy = if p.rise >= 0.0 { -61.0 * p.rise } else { -323.0 * p.rise };
    let (ex, ey) = (88.0 * p.look_x, 88.0 * p.look_y);
    let a = (p.aim + 540.0).rem_euclid(360.0) - 180.0;
    let aim = if p.left { if a > 0.0 { 180.0 - a } else { -180.0 - a } } else { a };
    let out = (p.arm / 0.15).min(1.0);
    let turn = (aim.clamp(-100.0, 80.0) - ARM_ANGLE) * p.arm + (120.0 - ARM_ANGLE) * (1.0 - p.arm);
    let blink = if p.still { 0.0 } else { blink_at(p.now) };
    let beak = if p.talking && !p.still { ((p.now / 55.0).sin() * 0.6 + (p.now / 37.0).sin() * 0.4).max(0.0) } else { 0.0 };
    let inner = shift(70.0 * p.shift, dy);
    let eyes = mul(inner, shift(ex, ey));
    let mut s = vec![fill(json!("disc"), "#2E2D5F", 1.0, I, false)];
    s.push(fill(json!("body"), "#A495E3", 1.0, inner, true));
    s.push(fill(json!("side_r"), "#7C6EC3", if p.left { 1.0 } else { 1.0 - out }, inner, true));
    s.push(fill(json!("side_l"), "#7C6EC3", if p.left { 1.0 - out } else { 1.0 }, inner, true));
    s.push(fill(json!("face"), "#B5A8E6", 1.0, mul(inner, shift(44.0 * p.look_x, 44.0 * p.look_y)), true));
    for (i, c) in EYES.iter().enumerate() {
        let shut = p.mood == Mood::Happy || (p.mood == Mood::Wink && i == 1);
        if shut || p.mood == Mood::Focus {
            s.push(stroke(arc(*c, p.mood == Mood::Focus && !shut), "#2E2D5F", 26.0, eyes, true));
            continue;
        }
        let sy = (1.0 - 0.9 * blink) * if p.mood == Mood::Squint { 0.4 } else { 1.0 };
        let big = if p.mood == Mood::Scared { 1.35 } else { 1.0 };
        let m = mul(eyes, mul(shift(c.0 * (1.0 - big), c.1 * (1.0 - sy * big)), sc(big, sy * big)));
        s.push(fill(json!(if i == 0 { "eye_l" } else { "eye_r" }), "#2E2D5F", 1.0, m, true));
    }
    s.push(fill(json!("beak"), "#2E2D5F", 1.0, mul(eyes, mul(shift(0.0, 822.0 * -0.22 * beak + 12.0 * beak), sc(1.0, 1.0 + 0.22 * beak))), true));
    s.push(stroke(json!("ring"), "#16162F", 64.0, I, false));
    if p.paws > 0.01 {
        let paws = shift(0.0, (1.0 - p.paws) * 90.0);
        let lift = mul(paws, shift(0.0, -shadow_units(p.px)));
        let (left_a, right_a) = (p.paws * if p.left { 1.0 - out } else { 1.0 }, p.paws * if p.left { 1.0 } else { 1.0 - out });
        let arm = (p.arm > 0.01).then(|| {
            let mirror = if p.left { mul(shift(VIEWBOX, 0.0), sc(-1.0, 1.0)) } else { I };
            let turned = mul(mirror, mul(shift(70.0 * p.shift * if p.left { -1.0 } else { 1.0 }, dy), rot(turn, PIVOT.0, PIVOT.1)));
            (turned, p.paws * out)
        });
        // The 4px shadow above the edge that the web's paw filter draws, under all three shapes.
        s.push(fill(json!("paw_l"), "#2E2D5F", 0.4 * left_a, lift, false));
        s.push(fill(json!("paw_r"), "#2E2D5F", 0.4 * right_a, lift, false));
        if let Some((turned, a)) = arm {
            s.push(fill(json!("arm"), "#2E2D5F", 0.4 * a, mul(lift, turned), false));
        }
        s.push(fill(json!("paw_l"), "#7C6EC3", left_a, paws, false));
        s.push(fill(json!("paw_r"), "#7C6EC3", right_a, paws, false));
        if let Some((turned, a)) = arm {
            s.push(fill(json!("arm"), "#7C6EC3", a, mul(paws, turned), false));
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_path_parses_to_closed_absolute_segments() {
        for (name, d) in PATHS {
            let s = segments(d);
            assert_eq!(s[0][0], "M", "{name}");
            assert_eq!(s.last().unwrap()[0], "Z", "{name}");
            assert!(s.iter().all(|v| matches!(v[0].as_str(), Some("M" | "L" | "C" | "Q" | "Z"))), "{name}");
        }
        assert_eq!(segments("M1 2H5V-3Z").to_vec(), vec![json!(["M", 1.0, 2.0]), json!(["L", 5.0, 2.0]), json!(["L", 5.0, -3.0]), json!(["Z"])]);
    }

    #[test]
    fn a_happy_owl_shuts_both_eyes_and_a_tucked_one_draws_no_arm() {
        let shapes = scene(&Pose { mood: Mood::Happy, paws: 1.0, ..Default::default() });
        assert_eq!(shapes.iter().filter(|s| s["stroke"] == "#2E2D5F").count(), 2);
        assert!(!shapes.iter().any(|s| s["path"] == "arm"));
        assert!(scene(&Pose { paws: 1.0, arm: 1.0, ..Default::default() }).iter().any(|s| s["path"] == "arm"));
    }

    #[test]
    fn the_paws_sit_on_a_shadow_four_units_up() {
        let shapes = scene(&Pose { paws: 1.0, ..Default::default() });
        let shadow = shapes.iter().find(|s| s["path"] == "paw_l" && s["fill"] == "#2E2D5F").expect("shadow");
        assert_eq!((shadow["t"][5].as_f64(), shadow["opacity"].as_f64()), (Some(-4.0), Some(0.4)));
        assert!(!scene(&Pose::default()).iter().any(|s| s["path"] == "paw_l"));
        let sized = scene(&Pose { paws: 1.0, px: 96.0, ..Default::default() });
        let drawn = sized.iter().find(|s| s["path"] == "paw_l" && s["fill"] == "#2E2D5F").expect("shadow");
        assert!((drawn["t"][5].as_f64().unwrap() + VIEWBOX / 96.0).abs() < 1e-9);
    }

    #[test]
    fn it_blinks_twice_every_third_time() {
        assert!(blink_at(4070.0) > 0.9);
        assert!(blink_at(3850.0) > 0.9);
        assert_eq!(blink_at(4300.0 + 3850.0), 0.0);
        assert_eq!(blink_at(1000.0), 0.0);
    }
}
