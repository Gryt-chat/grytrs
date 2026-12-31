use dav1d::{Error, PixelLayout, PlanarImageComponent as Plane, pixel::YUVRange};

#[cfg(target_os = "macos")]
type Frame = crate::h264::Picture;
#[cfg(not(target_os = "macos"))]
type Frame = crate::h264::Nv12;

const MOST: u32 = 4096 * 2304;

// VideoLAN's dav1d, on the processor. Few computers have a chip for AV1.
pub struct Decoder(dav1d::Decoder);

fn say(e: Error) -> String {
    format!("av1: {e}")
}

impl Decoder {
    pub fn new() -> Result<Decoder, String> {
        let mut s = dav1d::Settings::new();
        s.set_n_threads(std::thread::available_parallelism().map_or(4, |n| n.get().clamp(2, 8)) as u32);
        s.set_frame_size_limit(MOST);
        dav1d::Decoder::with_settings(&s).map(Decoder).map_err(say)
    }

    // The pictures that are done, each with its own time. They come a few later than they went in.
    pub fn decode(&mut self, data: &[u8], at: i64) -> Result<Vec<(i64, Frame)>, String> {
        let mut out = vec![];
        let mut sent = self.0.send_data(data.to_vec(), None, Some(at), None);
        loop {
            match self.0.get_picture() {
                Ok(p) => out.push((p.timestamp().unwrap_or(at), frame(&p)?)),
                Err(Error::Again) => match sent {
                    Ok(()) => return Ok(out),
                    Err(Error::Again) => sent = self.0.send_pending_data(),
                    Err(e) => return Err(say(e)),
                },
                Err(e) => return Err(say(e)),
            }
        }
    }

    pub fn finish(&mut self) -> Result<Vec<(i64, Frame)>, String> {
        let (mut out, mut empty) = (vec![], 0);
        // The first time only says that nothing more is coming.
        while empty < 2 {
            match self.0.get_picture() {
                Ok(p) => out.push((p.timestamp().unwrap_or(0), frame(&p)?)),
                Err(Error::Again) => empty += 1,
                Err(e) => return Err(say(e)),
            }
        }
        Ok(out)
    }
}

// Light in rows, then both colours side by side, at half the size each way.
fn frame(p: &dav1d::Picture) -> Result<Frame, String> {
    if p.bit_depth() != 8 || p.pixel_layout() != PixelLayout::I420 {
        return Err(format!("av1: {} bits, {:?}", p.bit_depth(), p.pixel_layout()));
    }
    let (w, h) = (p.width() as usize & !1, p.height() as usize & !1);
    let full = p.color_range() == YUVRange::Full;
    let (light, blue, red) = (p.plane(Plane::Y), p.plane(Plane::U), p.plane(Plane::V));
    let (rows, half) = (p.stride(Plane::Y) as usize, p.stride(Plane::U) as usize);
    let write = |y: &mut dyn FnMut(usize, &[u8]), c: &mut dyn FnMut(usize, &[u8], &[u8])| {
        (0..h).for_each(|n| y(n, &light[n * rows..][..w]));
        (0..h / 2).for_each(|n| c(n, &blue[n * half..][..w / 2], &red[n * half..][..w / 2]));
    };
    let mix = |to: &mut [u8], u: &[u8], v: &[u8]| to.chunks_exact_mut(2).zip(u.iter().zip(v)).for_each(|(o, (u, v))| (o[0], o[1]) = (*u, *v));
    #[cfg(target_os = "macos")]
    return crate::h264::picture(w, h, full, |[(y, yr), (c, cr)]| {
        // SAFETY: both planes were made for this size, and a row is never shorter than it's wide.
        let row = |at: *mut u8, n: usize, long: usize| unsafe { std::slice::from_raw_parts_mut(at.add(n * long), w) };
        write(&mut |n, b| row(y, n, yr).copy_from_slice(b), &mut |n, u, v| mix(row(c, n, cr), u, v));
    });
    #[cfg(not(target_os = "macos"))]
    {
        let _ = full;
        let mut data = vec![0; w * h * 3 / 2];
        let (y, c) = data.split_at_mut(w * h);
        write(&mut |n, b| y[n * w..][..w].copy_from_slice(b), &mut |n, u, v| mix(&mut c[n * w..][..w], u, v));
        Ok(crate::h264::Nv12 { width: w as u32, height: h as u32, data })
    }
}
