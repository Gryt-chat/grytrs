use std::sync::atomic::{AtomicI64, Ordering};

use gpui::RenderImage;

// When the next frame of an emoji on screen is due, in crate::now_ms time.
static NEXT: AtomicI64 = AtomicI64::new(i64::MAX);

// The frame loop asks this: emojis redraw when a frame is due, not at the screen's own rate.
pub fn due(now: i64) -> bool {
    NEXT.try_update(Ordering::Relaxed, Ordering::Relaxed, |at| (at <= now).then_some(i64::MAX)).is_ok()
}

thread_local!(static POINTED: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) });

pub fn point(channel: &str, over: bool) {
    POINTED.with_borrow_mut(|p| {
        if over {
            *p = Some(channel.to_string());
        } else if p.as_deref() == Some(channel) {
            *p = None;
        }
    });
    crate::wake();
}

pub fn pointed(channel: &str) -> bool {
    POINTED.with_borrow(|p| p.as_deref() == Some(channel))
}

// The frame to paint for an emoji inside text, where there's no element to hold its place in the animation.
pub fn frame(image: &RenderImage, window: &gpui::Window) -> usize {
    let n = image.frame_count();
    if n < 2 || gryt_core::spring::reduced() || !window.is_window_active() {
        return 0;
    }
    let delays: Vec<i64> = (0..n).map(|i| std::time::Duration::from(image.delay(i)).as_millis() as i64).collect();
    let now = crate::now_ms();
    let (at, left) = place(&delays, now);
    NEXT.fetch_min(now + left, Ordering::Relaxed);
    at
}

// A frame on a clock of its own, which stands still while `running` is false.
pub fn frame_at(image: &RenderImage, t: i64, running: bool) -> usize {
    let n = image.frame_count();
    if n < 2 || gryt_core::spring::reduced() {
        return 0;
    }
    let delays: Vec<i64> = (0..n).map(|i| std::time::Duration::from(image.delay(i)).as_millis() as i64).collect();
    let (at, left) = place(&delays, t);
    if running {
        NEXT.fetch_min(crate::now_ms() + left, Ordering::Relaxed);
    }
    at
}

// Every emoji runs off the same clock, so two of the same stay in step. A frame with no time gets a browser's 100 ms.
fn place(delays: &[i64], now: i64) -> (usize, i64) {
    let long = |d: i64| if d <= 0 { 100 } else { d };
    let total: i64 = delays.iter().map(|d| long(*d)).sum();
    let mut left = now.rem_euclid(total.max(1));
    for (i, d) in delays.iter().enumerate() {
        if left < long(*d) {
            return (i, long(*d) - left);
        }
        left -= long(*d);
    }
    (0, 1)
}

// Remembered by id: the rail asks for every server on every frame, and a GIF has to be decoded to tell.
pub fn image_moves(image: &gpui::Image) -> bool {
    thread_local!(static SEEN: std::cell::RefCell<std::collections::HashMap<u64, bool>> = Default::default());
    SEEN.with_borrow_mut(|seen| *seen.entry(image.id).or_insert_with(|| moves(&image.bytes)))
}

// Whether a file moves, from its bytes: a GIF with more than one frame, or a WebP that says so.
pub fn moves(bytes: &[u8]) -> bool {
    if bytes.starts_with(b"GIF8") {
        use image::AnimationDecoder;
        return image::codecs::gif::GifDecoder::new(std::io::Cursor::new(bytes)).is_ok_and(|d| d.into_frames().take(2).filter(Result::is_ok).count() > 1);
    }
    bytes.len() > 20 && bytes.starts_with(b"RIFF") && &bytes[8..16] == b"WEBPVP8X" && bytes[20] & 2 != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_shows_for_its_own_time() {
        let delays = [40, 100, 0];
        assert_eq!(place(&delays, 0), (0, 40));
        assert_eq!(place(&delays, 39), (0, 1));
        assert_eq!(place(&delays, 40), (1, 100));
        assert_eq!(place(&delays, 140), (2, 100), "no time is 100 ms, as browsers do");
        assert_eq!(place(&delays, 240), (0, 40), "round again");
    }

    #[test]
    fn it_knows_a_moving_file_by_its_bytes() {
        let gif = |n: usize| {
            let mut out = Vec::new();
            let frames = (0..n).map(|i| image::Frame::new(image::RgbaImage::from_pixel(4, 4, image::Rgba([i as u8 * 90, 0, 0, 255]))));
            image::codecs::gif::GifEncoder::new(&mut out).encode_frames(frames).unwrap();
            out
        };
        assert!(moves(&gif(3)) && !moves(&gif(1)));
        let webp = |flags: u8| [b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0".as_slice(), &[flags, 0, 0, 0]].concat();
        assert!(moves(&webp(0x12)) && !moves(&webp(0x10)));
        assert!(!moves(b"\x89PNG\r\n\x1a\n"));
    }
}
