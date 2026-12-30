use std::collections::HashMap;
use std::time::{Duration, Instant};

type Size = (u32, u32);

const LEAST: Size = (480, 270);
// Two people taking turns would otherwise make the page jump between their windows.
const KEEPS_IT: Duration = Duration::from_secs(10);

// The page is as big as the window it's shown in: that of whoever uses it, as each has a window of their own.
pub struct Fit {
    most: Size,
    size: Size,
    windows: HashMap<u32, Size>,
    user: Option<(u32, Instant)>,
}

// As much of the window as the server manages, in the window's own shape.
fn within(window: Size, most: Size) -> Size {
    let (w, h) = (f64::from(window.0.max(LEAST.0)), f64::from(window.1.max(LEAST.1)));
    let k = (f64::from(most.0) * f64::from(most.1) / (w * h)).sqrt().min(1.0);
    ((w * k) as u32 & !1, (h * k) as u32 & !1)
}

impl Fit {
    pub fn new(most: Size) -> Fit {
        Fit { most, size: most, windows: HashMap::new(), user: None }
    }

    // Returns the page's new size, when it changes.
    fn settle(&mut self) -> Option<Size> {
        let window = self.user.and_then(|(who, _)| self.windows.get(&who))?;
        let size = within(*window, self.most);
        (std::mem::replace(&mut self.size, size) != size).then_some(size)
    }

    pub fn window(&mut self, who: u32, size: Size, now: Instant) -> Option<Size> {
        self.windows.insert(who, size);
        self.user.get_or_insert((who, now));
        self.settle()
    }

    pub fn used(&mut self, who: u32, now: Instant) -> Option<Size> {
        if self.user.is_some_and(|(u, at)| u != who && now.duration_since(at) < KEEPS_IT) {
            return None;
        }
        self.user = Some((who, now));
        self.settle()
    }

    pub fn left(&mut self, who: u32) {
        self.windows.remove(&who);
        self.user.take_if(|(u, _)| *u == who);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_too_big_for_the_server_keeps_its_shape() {
        assert_eq!(within((1000, 601), (1920, 1080)), (1000, 600));
        let (w, h) = within((3840, 1600), (1280, 720));
        assert!(w * h <= 1280 * 720 && w * h > 1200 * 700 && (f64::from(w) / f64::from(h) - 2.4).abs() < 0.01);
        assert_eq!(within((0, 9), (1280, 720)), LEAST);
        assert!(within((65_535, 1), (1280, 720)).0 <= 65_534);
    }

    #[test]
    fn the_page_fits_whoever_uses_it_and_does_not_jump_about() {
        let (mut f, t, s) = (Fit::new((1920, 1080)), Instant::now(), Duration::from_secs);
        assert_eq!((f.window(1, (1200, 700), t), f.window(2, (800, 600), t)), (Some((1200, 700)), None));
        assert_eq!((f.used(1, t), f.used(2, t + s(1))), (None, None));
        assert_eq!((f.used(2, t + s(12)), f.used(2, t + s(13))), (Some((800, 600)), None));
        assert_eq!((f.window(1, (1000, 600), t + s(13)), f.window(2, (900, 600), t + s(14))), (None, Some((900, 600))));
        f.left(2);
        assert_eq!(f.used(1, t + s(14)), Some((1000, 600)));
    }
}
