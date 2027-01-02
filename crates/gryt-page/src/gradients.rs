use gryt_core::page_list::{Fit, Length as Long, Rect, Stop, What, strips};
use style::properties::ComputedValues;
use style::values::computed::image::{Gradient, LineDirection as D};
use style::values::computed::{Color, Length, LengthPercentage};
use style::values::generics::image::{Circle, Ellipse, EndingShape, GenericGradient, GradientFlags, GradientItem, ShapeExtent};
use style::values::specified::position::{HorizontalPositionKeyword as H, VerticalPositionKeyword as V};

use crate::draw::rgba;

// Where each colour is, as a part of `long` pixels. Those that don't say share the room between those that do.
fn stops(s: &ComputedValues, items: &[GradientItem<Color, LengthPercentage>], long: f32) -> Vec<Stop> {
    let part = |p: &LengthPercentage| p.resolve(Length::new(long)).px() / long.max(1.0);
    let (mut all, mut halves): (Vec<(u32, Option<f32>)>, _) = (vec![], vec![]);
    for i in items {
        match i {
            GradientItem::SimpleColorStop(c) => all.push((rgba(s.resolve_color(c)), None)),
            GradientItem::ComplexColorStop { color, position } => all.push((rgba(s.resolve_color(color)), Some(part(position)))),
            GradientItem::InterpolationHint(p) => halves.push((all.len(), part(p))),
        }
    }
    let Some(last) = all.len().checked_sub(1) else { return vec![] };
    all[0].1.get_or_insert(0.0);
    all[last].1.get_or_insert(1.0);
    let (mut i, mut most) = (0, f32::MIN);
    while i <= last {
        if let Some(at) = all[i].1 {
            most = most.max(at);
            all[i].1 = Some(most);
            i += 1;
            continue;
        }
        let end = (i..=last).find(|n| all[*n].1.is_some()).unwrap_or(last);
        let (to, parts) = (all[end].1.unwrap_or(1.0).max(most), (end - i + 1) as f32);
        for (n, k) in (i..end).enumerate() {
            all[k].1 = Some(most + (to - most) * (n + 1) as f32 / parts);
        }
        i = end;
    }
    let mut out: Vec<Stop> = vec![];
    for (n, (c, at)) in all.into_iter().enumerate() {
        let at = at.unwrap_or(0.0);
        if let (Some((_, half)), Some((from, start))) = (halves.iter().find(|h| h.0 == n), out.last().copied()) {
            out.extend(bent((from, start), (c, at), *half));
        }
        out.push((c, at));
    }
    out
}

// The way from one colour to the next, when it says where it's halfway. A few stops are as good as the curve.
fn bent((a, from): Stop, (b, to): Stop, half: f32) -> Vec<Stop> {
    let half = ((half - from) / (to - from).max(f32::EPSILON)).clamp(0.01, 0.99);
    let mix = |t: f32| [24, 16, 8, 0].iter().fold(0, |c, s| { let (x, y) = ((a >> s & 0xff) as f32, (b >> s & 0xff) as f32); c << 8 | (x + (y - x) * t).round() as u32 });
    (1..8).map(|n| n as f32 / 8.0).map(|p| (mix(p.powf(0.5f32.ln() / half.ln())), from + (to - from) * p)).collect()
}

fn sides(direction: &D, [w, h]: [f32; 2]) -> f32 {
    let up = (w / h.max(1.0)).atan().to_degrees();
    match direction {
        D::Angle(a) => a.degrees().rem_euclid(360.0),
        D::Horizontal(H::Left) => 270.0,
        D::Horizontal(H::Right) => 90.0,
        D::Vertical(V::Top) => 0.0,
        D::Vertical(V::Bottom) => 180.0,
        // The line between the two other corners has one colour.
        D::Corner(H::Right, V::Top) => (90.0 - up).rem_euclid(360.0),
        D::Corner(H::Right, V::Bottom) => 90.0 + up,
        D::Corner(H::Left, V::Bottom) => 270.0 - up,
        D::Corner(H::Left, V::Top) => 270.0 + up,
    }
}

// A see-through colour has the colour of its neighbours, as a browser does it. SVG would go by grey.
fn written(stops: &[Stop]) -> String {
    let one = |c: u32, alpha: u32, at: f32| format!("<stop offset=\"{at}\" stop-color=\"#{:06x}\" stop-opacity=\"{}\"/>", c >> 8, (alpha & 0xff) as f32 / 255.0);
    let mut out = String::new();
    for (i, (c, at)) in stops.iter().enumerate() {
        if c & 0xff > 0 {
            out += &one(*c, *c, *at);
            continue;
        }
        let near = [i.checked_sub(1), Some(i + 1)].map(|n| n.and_then(|n| stops.get(n)));
        near.into_iter().flatten().for_each(|(n, _)| out += &one(*n, 0, *at));
    }
    out
}

fn picture([w, h]: [f32; 2], kind: &str, place: &str, again: bool, stops: &[Stop]) -> String {
    let again = if again { " spreadMethod=\"repeat\"" } else { "" };
    format!("svg:<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\" preserveAspectRatio=\"none\"><defs><{kind} id=\"g\" gradientUnits=\"userSpaceOnUse\" {place}{again}>{}</{kind}></defs><rect width=\"{w}\" height=\"{h}\" fill=\"url(#g)\"/></svg>", written(stops))
}

// What to draw for it, each seen through its own part of the box.
pub(crate) fn gradient(s: &ComputedValues, g: &Gradient, fit: Fit, round: [f32; 4], r: Rect) -> Vec<(Rect, What)> {
    let own = match fit {
        Fit::Tile { size, .. } if size != [Long::Auto; 2] => {
            let whole = |l: Long| if l == Long::Auto { Long::Part(1.0) } else { l };
            let t = Fit::Tile { size: size.map(whole), place: [Long::Px(0.0); 2], repeat: false }.lay([0.0, 0.0, r[2], r[3]], (1.0, 1.0));
            Some([t[2], t[3]])
        }
        _ => None,
    };
    let [w, h] = own.unwrap_or([r[2], r[3]]);
    if w < 0.5 || h < 0.5 {
        return vec![];
    }
    let fit = if own.is_some() { fit } else { Fit::Stretch };
    let drawn = |picture: String| vec![(r, What::Picture { round, picture, fit })];
    match g {
        GenericGradient::Linear { items, direction, flags, .. } => {
            let angle = sides(direction, [w, h]);
            let (sin, cos) = angle.to_radians().sin_cos();
            let long = (w * sin).abs() + (h * cos).abs();
            let stops = stops(s, items, long);
            let again = flags.contains(GradientFlags::REPEATING);
            if stops.is_empty() {
                return vec![];
            }
            if own.is_none() && !again && (stops.len() <= 2 || angle % 90.0 == 0.0) {
                return strips(r, angle, &stops).into_iter().map(|(part, from, to)| (part, What::Gradient { round, angle, from, to })).collect();
            }
            let (x, y) = (sin * long / 2.0, -cos * long / 2.0);
            // What repeats does so from its first colour to its last.
            let (a, b) = if again { (stops[0].1, stops[stops.len() - 1].1) } else { (0.0, 1.0) };
            let at = |t: f32| [w / 2.0 + x * (2.0 * t - 1.0), h / 2.0 + y * (2.0 * t - 1.0)];
            let ([x1, y1], [x2, y2]) = (at(a), at(b));
            let stops: Vec<Stop> = stops.iter().map(|(c, t)| (*c, (t - a) / (b - a).max(1e-4))).collect();
            drawn(picture([w, h], "linearGradient", &format!("x1=\"{x1}\" y1=\"{y1}\" x2=\"{x2}\" y2=\"{y2}\""), again, &stops))
        }
        GenericGradient::Radial { shape, position, items, flags, .. } => {
            let (x, y) = (position.horizontal.resolve(Length::new(w)).px(), position.vertical.resolve(Length::new(h)).px());
            let near = [x.abs().min((w - x).abs()), y.abs().min((h - y).abs())];
            let far = [x.abs().max((w - x).abs()), y.abs().max((h - y).abs())];
            let corner = |[a, b]: [f32; 2]| a.hypot(b);
            let [rx, ry] = match shape {
                EndingShape::Circle(Circle::Radius(r)) => [r.0.px(); 2],
                EndingShape::Circle(Circle::Extent(e)) => [match e {
                    ShapeExtent::ClosestSide | ShapeExtent::Contain => near[0].min(near[1]),
                    ShapeExtent::FarthestSide => far[0].max(far[1]),
                    ShapeExtent::ClosestCorner => corner(near),
                    _ => corner(far),
                }; 2],
                EndingShape::Ellipse(Ellipse::Radii(a, b)) => [a.0.resolve(Length::new(w)).px(), b.0.resolve(Length::new(h)).px()],
                EndingShape::Ellipse(Ellipse::Extent(e)) => match e {
                    ShapeExtent::ClosestSide | ShapeExtent::Contain => near,
                    ShapeExtent::FarthestSide => far,
                    ShapeExtent::ClosestCorner => near.map(|v| v * std::f32::consts::SQRT_2),
                    _ => far.map(|v| v * std::f32::consts::SQRT_2),
                },
            }.map(|v| v.max(0.01));
            let stops = stops(s, items, rx);
            let again = flags.contains(GradientFlags::REPEATING);
            let end = if again { stops.last().map_or(1.0, |l| l.1).max(1e-4) } else { 1.0 };
            let stops: Vec<Stop> = stops.iter().map(|(c, t)| (*c, t / end)).collect();
            if stops.is_empty() {
                return vec![];
            }
            drawn(picture([w, h], "radialGradient", &format!("cx=\"0\" cy=\"0\" r=\"1\" gradientTransform=\"translate({x} {y}) scale({} {})\"", rx * end, ry * end), again, &stops))
        }
        // shortcut: one that goes around a point isn't drawn, until the app can draw it.
        GenericGradient::Conic { .. } => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::boxes::tests::el;
    use crate::draw::tests::drawn;

    fn of(css: &str) -> Vec<(Rect, What)> {
        let all = drawn(&format!("div{{width:20px;height:10px;background:{css}}}"), vec![el(2, "div", "", vec![])]);
        all[1..].iter().map(|i| (gryt_core::page_list::cross(i.at, i.clip), i.what.clone())).collect()
    }

    #[test]
    fn two_colours_meet_where_it_says() {
        let (c, at) = bent((0x0000_00ff, 0.0), (0xff00_00ff, 0.5), 0.125)[1];
        assert_eq!((c >> 24, c & 0xff, at), (128, 255, 0.125), "halfway a quarter in");
    }

    #[test]
    fn many_colours_straight_across_are_strips() {
        let all = of("linear-gradient(90deg,#f00,#0f0 25%,#00f)");
        let parts: Vec<_> = all.iter().map(|(r, w)| (*r, if let What::Gradient { from, to, .. } = w { (from.0, to.0) } else { (0, 0) })).collect();
        assert_eq!(parts, [([0.0, 0.0, 5.0, 10.0], (0xff00_00ff, 0x00ff_00ff)), ([5.0, 0.0, 15.0, 10.0], (0x00ff_00ff, 0x0000_ffff))]);
    }

    #[test]
    fn two_colours_at_any_angle_stay_as_they_are() {
        assert!(matches!(of("linear-gradient(30deg,#f00 2px,#0f0)")[..], [(_, What::Gradient { angle: 30.0, from: (_, at), .. })] if at > 0.1));
    }

    #[test]
    fn round_ones_and_those_that_repeat_become_pictures() {
        let written = |css: &str| if let [(_, What::Picture { picture, .. })] = &of(css)[..] { picture.clone() } else { panic!("{css}") };
        let round = written("radial-gradient(circle at 0 0,#f00,transparent 50%,#00f)");
        assert!(round.contains("translate(0 0) scale(22.3606") && round.contains("offset=\"0.5\" stop-color=\"#ff0000\" stop-opacity=\"0\"") && round.contains("offset=\"0.5\" stop-color=\"#0000ff\" stop-opacity=\"0\""), "{round}");
        let again = written("repeating-linear-gradient(90deg,#f00 0 2px,#00f 2px 4px)");
        assert!(again.contains("x1=\"0\"") && again.contains("x2=\"4\"") && again.contains("repeat") && again.contains("offset=\"0.5\""), "{again}");
        assert!(written("linear-gradient(45deg,#f00,#0f0,#00f)").contains("linearGradient"));
    }

    #[test]
    fn colours_without_a_place_share_the_room() {
        let all = of("linear-gradient(#000,#111,#222 60%,#333)");
        let ends: Vec<f32> = all.iter().map(|(r, _)| r[1] + r[3]).collect();
        assert!(ends.iter().zip([3.0, 6.0, 10.0]).all(|(a, b)| (a - b).abs() < 0.01), "{ends:?}");
    }
}
