use gpui::App;

// Always a PNG of the pixels as drawn: other apps don't take WebP or AVIF, and a phone photo has to land upright.
pub fn copy(image: &gpui::Image, cx: &mut App) -> Option<()> {
    let frame = image.to_image_data(cx.svg_renderer()).ok()?;
    let size = frame.size(0);
    let mut rgba = frame.as_bytes(0)?.to_vec();
    rgba.chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
    let picture = image::RgbaImage::from_raw(size.width.0 as u32, size.height.0 as u32, rgba)?;
    let mut png = Vec::new();
    picture.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).ok()?;
    #[cfg(windows)]
    return windows_clipboard(&png, &dib(&picture));
    #[cfg(not(windows))]
    {
        cx.write_to_clipboard(gpui::ClipboardItem::new_image(&gpui::Image::from_bytes(gpui::ImageFormat::Png, png)));
        Some(())
    }
}

// GPUI writes only "PNG", and browsers don't see a picture on the clipboard without a CF_DIB next to it.
#[cfg(windows)]
fn windows_clipboard(png: &[u8], dib: &[u8]) -> Option<()> {
    use windows::Win32::Foundation::{GlobalFree, HANDLE};
    use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData};
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    const CF_DIB: u32 = 8;
    let put = |format: u32, bytes: &[u8]| unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).ok()?;
        let to = GlobalLock(memory);
        if !to.is_null() {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), to.cast(), bytes.len());
            let _ = GlobalUnlock(memory);
            // Once it's set the clipboard owns the memory.
            if SetClipboardData(format, Some(HANDLE(memory.0))).is_ok() {
                return Some(());
            }
        }
        let _ = GlobalFree(Some(memory));
        None
    };
    // Another app can hold the clipboard open for a moment.
    let open = (0..10).any(|n| {
        std::thread::sleep(std::time::Duration::from_millis(n * 5));
        unsafe { OpenClipboard(None) }.is_ok()
    });
    if !open {
        return None;
    }
    let done = unsafe { EmptyClipboard() }.ok().and_then(|_| put(unsafe { RegisterClipboardFormatW(windows::core::w!("PNG")) }, png)).and_then(|_| put(CF_DIB, dib));
    let _ = unsafe { CloseClipboard() };
    done
}

// A BITMAPINFOHEADER and 32-bit BGRX rows, bottom one first. It has no alpha, so clear parts go white.
#[cfg(any(windows, test))]
fn dib(picture: &image::RgbaImage) -> Vec<u8> {
    let (w, h) = picture.dimensions();
    let mut out = Vec::with_capacity(40 + w as usize * h as usize * 4);
    out.extend([40, w, h, 1 | 32 << 16, 0, w * h * 4, 0, 0, 0, 0].iter().flat_map(|v: &u32| v.to_le_bytes()));
    for row in picture.rows().rev() {
        for p in row {
            let [r, g, b, a] = p.0.map(u32::from);
            let over = |c: u32| ((c * a + 255 * (255 - a) + 127) / 255) as u8;
            out.extend([over(b), over(g), over(r), 255]);
        }
    }
    out
}

#[test]
fn a_dib_is_a_bottom_up_bitmap_on_white() {
    let picture = image::RgbaImage::from_fn(3, 2, |x, y| image::Rgba(if (x, y) == (0, 0) { [200, 100, 50, 255] } else { [0, 0, 0, 0] }));
    let dib = dib(&picture);
    assert_eq!(dib.len(), 40 + 3 * 2 * 4);
    assert_eq!((&dib[..4], &dib[4..8], &dib[8..12], &dib[12..16]), (&[40u8, 0, 0, 0][..], &[3u8, 0, 0, 0][..], &[2u8, 0, 0, 0][..], &[1u8, 0, 32, 0][..]));
    assert_eq!(&dib[40..44], &[255, 255, 255, 255], "the bottom row comes first, clear parts white");
    assert_eq!(&dib[52..56], &[50, 100, 200, 255]);
}
