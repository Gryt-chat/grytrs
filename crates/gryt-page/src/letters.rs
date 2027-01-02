use style::properties::style_structs::Font;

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
