pub use style::properties::style_structs::Font;
use style::values::computed::font::{FontStyle, SingleFontFamily};
use style_traits::ToCss;

use crate::looks::Face;

// How tall a font's letters are, in pixels.
#[derive(Clone, Copy, Debug, Default)]
pub struct Metrics {
    pub up: f32,
    pub down: f32,
    pub gap: f32,
    pub x: f32,
    // How tall a capital letter is.
    pub cap: f32,
}

// Who knows how wide letters are. In the app that's the one that draws them.
pub trait Letters {
    fn font(&mut self, font: &Font) -> usize;
    fn metrics(&self, font: usize) -> Metrics;
    // Where each group of letters starts, and how wide it is.
    fn shape(&mut self, font: usize, text: &str) -> Vec<(usize, f32)>;
}

// What a style asks for, in plain words.
#[derive(Clone, Debug, PartialEq)]
pub struct Wanted {
    // The list of families as it's written, and each one's name.
    pub css: String,
    pub names: Vec<String>,
    pub size: f32,
    pub weight: f32,
    pub slanted: bool,
    // How wide its letters are, in percent.
    pub wide: f32,
}

// The families a style asks for, with the width after them when that isn't the usual one.
pub fn families(font: &Font) -> String {
    let wide = width(font);
    font.font_family.to_css_string() + &if wide == 100.0 { String::new() } else { format!(", wdth {wide}") }
}

fn width(font: &Font) -> f32 {
    let set = font.font_variation_settings.0.iter().find(|v| v.tag.0 == u32::from_be_bytes(*b"wdth"));
    set.map_or(font.font_width.to_percentage().0 * 100.0, |v| v.value).round()
}

pub fn wanted(font: &Font) -> Wanted {
    let names = font.font_family.families.iter().map(|f| match f {
        SingleFontFamily::FamilyName(n) => n.name.to_string(),
        SingleFontFamily::Generic(g) => g.to_css_string(),
    });
    Wanted { css: families(font), wide: width(font), names: names.collect(), size: font.font_size.computed_size().px(), weight: font.font_weight.value(), slanted: font.font_style != FontStyle::NORMAL }
}

// The page's own fonts for this name: the right slant first, and then the weight itself or the nearest on the side that CSS prefers.
pub fn faces_for<'a>(all: &'a [Face], name: &str, w: &Wanted) -> Vec<&'a Face> {
    let mine: Vec<&Face> = all.iter().filter(|f| f.family.eq_ignore_ascii_case(name)).collect();
    let far = |f: &Face| {
        let ((a, b), v) = (f.weight, w.weight);
        let by = match () {
            () if (a..=b).contains(&v) => 0.0,
            () if v < a => a - v + if v < 400.0 { 1000.0 } else { 0.0 },
            () => v - b + if v > 500.0 { 1000.0 } else { 0.0 },
        };
        by + if f.slanted == w.slanted { 0.0 } else { 10_000.0 }
    };
    let Some(best) = mine.iter().map(|f| far(f)).min_by(f32::total_cmp) else { return vec![] };
    // The last one that's written wins.
    mine.into_iter().rev().filter(|f| far(f) == best).collect()
}

// Letters that are all half as wide as they're tall, so a test can count.
#[cfg(test)]
pub(crate) struct Square(Vec<f32>);

#[cfg(test)]
impl Square {
    pub fn new() -> Square {
        Square(vec![])
    }
}

#[cfg(test)]
impl Letters for Square {
    fn font(&mut self, font: &Font) -> usize {
        self.0.push(font.font_size.computed_size().px());
        self.0.len() - 1
    }

    fn metrics(&self, font: usize) -> Metrics {
        let size = self.0[font];
        Metrics { up: size * 0.75, down: size * 0.25, gap: 0.0, x: size * 0.5, cap: size * 0.625 }
    }

    fn shape(&mut self, font: usize, text: &str) -> Vec<(usize, f32)> {
        text.char_indices().map(|(i, _)| (i, self.0[font] / 2.0)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn how_wide_letters_are_goes_with_the_family() {
        let of = |css: &str| families(&crate::looks::tests::look_of(css).get_font().clone());
        assert_eq!([of("font-family:Owl"), of("font-family:Owl;font-variation-settings:'wdth' 90"), of("font-family:Owl;font-stretch:75%")], ["Owl", "Owl, wdth 90", "Owl, wdth 75"]);
    }

    #[test]
    fn the_nearest_weight_is_taken_from_the_side_that_css_prefers() {
        let face = |from: f32, to: f32, slanted| Face { family: "Owl".into(), weight: (from, to), slanted, files: vec![], letters: vec![] };
        let all = [face(300.0, 300.0, false), face(400.0, 400.0, false), face(700.0, 900.0, false), face(400.0, 400.0, true)];
        let of = |weight, slanted| faces_for(&all, "owl", &Wanted { css: String::new(), names: vec![], size: 10.0, weight, slanted, wide: 100.0 }).iter().map(|f| (f.weight.0, f.slanted)).collect::<Vec<_>>();
        assert_eq!([of(800.0, false), of(600.0, false), of(350.0, false), of(700.0, true)], [vec![(700.0, false)], vec![(700.0, false)], vec![(300.0, false)], vec![(400.0, true)]]);
        assert!(faces_for(&all, "other", &wanted(&crate::looks::tests::look_of("")
            .get_font().clone())).is_empty());
    }
}
