use crate::lang::{Msg, msg};
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shape {
    #[default]
    Arrow,
    Kite,
    Dot,
    Star,
}

pub const SHAPES: [(Shape, Msg); 4] = [(Shape::Arrow, msg("Arrow")), (Shape::Kite, msg("Kite")), (Shape::Dot, msg("Dot")), (Shape::Star, msg("Star"))];
pub const SIZES: [Msg; 3] = [msg("Small"), msg("Medium"), msg("Large")];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CursorLook {
    pub color: Option<[u8; 3]>,
    pub shape: Shape,
    pub size: u8,
    pub named: bool,
}

impl Default for CursorLook {
    fn default() -> Self {
        CursorLook { color: None, shape: Shape::Arrow, size: 1, named: true }
    }
}

// What somebody's cursor is doing. It goes along with its look, in the bits that leaves free.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Doing {
    // Counts to 7 and starts over.
    pub presses: u8,
    pub held: bool,
    // Their place is on the new tab, which isn't a page.
    pub new_tab: bool,
}

impl Doing {
    pub fn press(&mut self) {
        (self.presses, self.held) = ((self.presses + 1) & 7, true);
    }

    pub fn write(self, look: CursorLook) -> [u8; 5] {
        let mut b = look.to_bytes();
        b[0] |= self.presses << 2 | u8::from(self.held) << 5 | u8::from(self.new_tab) << 6;
        b
    }

    pub fn read(b: &[u8]) -> Doing {
        b.first().map_or(Self::default(), |f| Doing { presses: f >> 2 & 7, held: f & 0x20 != 0, new_tab: f & 0x40 != 0 })
    }
}

impl CursorLook {
    pub fn to_bytes(self) -> [u8; 5] {
        let [r, g, b] = self.color.unwrap_or_default();
        [u8::from(self.color.is_some()) | u8::from(!self.named) << 1, self.shape as u8 | self.size << 4, r, g, b]
    }

    pub fn from_bytes(b: &[u8]) -> CursorLook {
        let [flags, kind, red, green, blue] = *b else { return Self::default() };
        CursorLook {
            color: (flags & 1 != 0).then_some([red, green, blue]),
            shape: SHAPES.get(usize::from(kind & 15)).map_or(Shape::Arrow, |s| s.0),
            size: (kind >> 4).min(SIZES.len() as u8 - 1),
            named: flags & 2 == 0,
        }
    }

    pub fn to_json(self) -> Value {
        json!({ "color": self.color.map(hex), "shape": SHAPES[self.shape as usize].1.english(), "size": self.size, "named": self.named })
    }

    pub fn from_json(v: &Value) -> CursorLook {
        let plain = Self::default();
        CursorLook {
            color: v["color"].as_str().and_then(rgb),
            shape: SHAPES.iter().find(|s| v["shape"] == s.1.english()).map_or(plain.shape, |s| s.0),
            size: v["size"].as_u64().map_or(plain.size, |s| s.min(SIZES.len() as u64 - 1) as u8),
            named: v["named"].as_bool().unwrap_or(plain.named),
        }
    }
}

pub fn rgb(hex: &str) -> Option<[u8; 3]> {
    let digits = hex.trim().trim_start_matches('#');
    let n = u32::from_str_radix(digits, 16).ok().filter(|_| digits.len() == 6)?;
    Some([(n >> 16) as u8, (n >> 8) as u8, n as u8])
}

pub fn hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

pub fn dark_ink(color: [u8; 3]) -> bool {
    let [r, g, b] = color.map(|c| (f32::from(c) / 255.0).powf(2.2));
    0.2126 * r + 0.7152 * g + 0.0722 * b > 0.36
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_cursor_does_goes_along_with_any_look() {
        let mut d = Doing { new_tab: true, ..Default::default() };
        for _ in 0..9 {
            d.press();
        }
        for look in [CursorLook::default(), CursorLook { color: Some([1, 2, 3]), shape: Shape::Star, size: 2, named: false }] {
            let b = d.write(look);
            assert_eq!((CursorLook::from_bytes(&b), Doing::read(&b)), (look, Doing { presses: 1, held: true, new_tab: true }));
        }
    }

    #[test]
    fn a_look_reads_back_from_the_wire_and_the_store() {
        let look = CursorLook { color: rgb("#df6862"), shape: Shape::Star, size: 2, named: false };
        for l in [look, CursorLook::default(), CursorLook { color: Some([0; 3]), ..look }] {
            assert_eq!(CursorLook::from_bytes(&l.to_bytes()), l);
            assert_eq!(CursorLook::from_json(&l.to_json()), l);
        }
    }

    #[test]
    fn a_strange_look_is_still_drawable() {
        let odd = CursorLook::from_bytes(&[255; 5]);
        assert_eq!((odd.shape, odd.size), (Shape::Arrow, 2));
        assert_eq!(CursorLook::from_bytes(&[1, 2]), CursorLook::default());
        assert_eq!(CursorLook::from_json(&Value::Null), CursorLook::default());
    }

    #[test]
    fn names_stay_readable_on_any_color() {
        assert!(dark_ink([255, 230, 90]) && !dark_ink([90, 60, 200]));
    }
}
