//! `pictureCrop.ts`: the box `PictureCropDialog` keeps of a still picture, in the picture's
//! own pixels, `w` wide and `w / aspect` tall.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Box {
    pub x: f64,
    pub y: f64,
    pub w: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Corner {
    Nw,
    Ne,
    Sw,
    Se,
}

pub struct Shape {
    pub title: &'static str,
    pub hint: &'static str,
    pub aspect: f64,
    pub out_w: u32,
    pub name: &'static str,
    /// The avatar's circle, where the others keep a box.
    pub round: bool,
}

/// 256 square: twice the biggest the app draws an avatar.
pub const AVATAR: Shape = Shape {
    title: "Frame your picture",
    hint: "Drag the circle to move it, pull a corner to resize. The circle is what everyone sees.",
    aspect: 1.0,
    out_w: 256,
    name: "avatar",
    round: true,
};

pub const SERVER_ICON: Shape = Shape {
    title: "Frame the server picture",
    hint: "Drag the box to move it, pull a corner to resize. The box is what everyone sees.",
    aspect: 1.0,
    out_w: 256,
    name: "server-icon",
    round: false,
};

/// `bannerCrop.ts`: the card's banner band at 960 by 492, or a whole-card banner at 960 by 1260.
pub const BANNER: Shape = Shape {
    title: "Frame your banner",
    hint: "Drag the box to move it, pull a corner to resize. The box is exactly what your card shows.",
    aspect: 960.0 / 492.0,
    out_w: 960,
    name: "banner",
    round: false,
};

pub const CARD_BANNER: Shape = Shape { hint: "Drag the box to move it, pull a corner to resize. A short card shows the middle of it.", aspect: 960.0 / 1260.0, ..BANNER };

pub const MAX_PICTURE_BYTES: u64 = 25 * 1024 * 1024;
pub const MAX_PICTURE_PIXELS: u64 = 100_000_000;
pub const TOO_LARGE: &str = "That picture is too large (max 25 MB).";
pub const TOO_MANY_PIXELS: &str = "That picture has too many pixels to open.";
pub const TOO_NARROW: &str = "That picture is too narrow to frame.";
pub const CANT_OPEN: &str = "Couldn't open that picture";
pub const CANT_CROP: &str = "Couldn't crop the picture";
pub const ICON_FAILED: &str = "Couldn't set the server picture. You can set it in Server settings.";

pub fn best_size(s: &Shape) -> String {
    format!("Best at {} × {} px or bigger.", s.out_w, (s.out_w as f64 / s.aspect).round())
}

/// The frame's scale for a `w` by `h` picture, fitted whole inside `frame` less `pad` a side.
pub fn fit(w: f64, h: f64, frame: (f64, f64), pad: f64) -> f64 {
    ((frame.0 - 2.0 * pad) / w).min((frame.1 - 2.0 * pad) / h)
}

/// Under 24 frame pixels, the box would be too thin to see or grab.
pub fn too_narrow(w: f64, h: f64, aspect: f64, frame: (f64, f64), pad: f64) -> bool {
    w.min(h * aspect) * fit(w, h, frame, pad) < 24.0
}

pub fn initial_box(w: f64, h: f64, aspect: f64) -> Box {
    let bw = w.min(h * aspect);
    Box { x: (w - bw) / 2.0, y: (h - bw / aspect) / 2.0, w: bw }
}

pub fn move_box(b: Box, dx: f64, dy: f64, w: f64, h: f64, aspect: f64) -> Box {
    Box { w: b.w, x: (b.x + dx).max(0.0).min(w - b.w), y: (b.y + dy).max(0.0).min(h - b.w / aspect) }
}

/// Pulled by one corner while the opposite one stays put, no narrower than `min`.
pub fn resize_box(b: Box, corner: Corner, dx: f64, dy: f64, w: f64, h: f64, aspect: f64, min: f64) -> Box {
    let sx = if matches!(corner, Corner::Ne | Corner::Se) { 1.0 } else { -1.0 };
    let sy = if matches!(corner, Corner::Sw | Corner::Se) { 1.0 } else { -1.0 };
    let bh = b.w / aspect;
    let ax = if sx > 0.0 { b.x } else { b.x + b.w };
    let ay = if sy > 0.0 { b.y } else { b.y + bh };
    let room = (if sx > 0.0 { w - ax } else { ax }).min((if sy > 0.0 { h - ay } else { ay }) * aspect);
    let nw = min.min(room).max(room.min(b.w + (sx * dx + sy * dy * aspect) / 2.0));
    Box { w: nw, x: if sx > 0.0 { ax } else { ax - nw }, y: if sy > 0.0 { ay } else { ay - nw / aspect } }
}

/// Grown or shrunk about its centre, for the keyboard.
pub fn scale_box(b: Box, by: f64, w: f64, h: f64, aspect: f64, min: f64) -> Box {
    let most = w.min(h * aspect);
    let nw = min.min(most).max(most.min(b.w + by));
    move_box(Box { w: nw, x: b.x + (b.w - nw) / 2.0, y: b.y + (b.w - nw) / aspect / 2.0 }, 0.0, 0.0, w, h, aspect)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_centred_and_as_big_as_fits() {
        assert_eq!(initial_box(400.0, 200.0, 1.0), Box { x: 100.0, y: 0.0, w: 200.0 });
        assert_eq!(best_size(&SERVER_ICON), "Best at 256 × 256 px or bigger.");
    }

    #[test]
    fn moves_inside_the_picture() {
        let b = Box { x: 100.0, y: 0.0, w: 200.0 };
        assert_eq!(move_box(b, 500.0, -50.0, 400.0, 200.0, 1.0), Box { x: 200.0, y: 0.0, w: 200.0 });
    }

    #[test]
    fn a_corner_resizes_about_the_opposite_one() {
        let b = Box { x: 100.0, y: 0.0, w: 200.0 };
        // Dragging the top-left in by 40,40 shrinks it by 40 and keeps the bottom-right.
        assert_eq!(resize_box(b, Corner::Nw, 40.0, 40.0, 400.0, 200.0, 1.0, 20.0), Box { x: 140.0, y: 40.0, w: 160.0 });
        // Out past the picture it stops at the edge, and never under min.
        assert_eq!(resize_box(b, Corner::Se, 900.0, 900.0, 400.0, 200.0, 1.0, 20.0).w, 200.0);
        assert_eq!(resize_box(b, Corner::Se, -900.0, -900.0, 400.0, 200.0, 1.0, 20.0).w, 20.0);
    }

    #[test]
    fn scales_about_the_centre() {
        let b = Box { x: 100.0, y: 0.0, w: 200.0 };
        assert_eq!(scale_box(b, -100.0, 400.0, 200.0, 1.0, 20.0), Box { x: 150.0, y: 50.0, w: 100.0 });
    }

    #[test]
    fn a_sliver_is_too_narrow() {
        assert!(too_narrow(4000.0, 20.0, 1.0, (300.0, 280.0), 10.0));
        assert!(!too_narrow(400.0, 400.0, 1.0, (300.0, 280.0), 10.0));
    }
}
