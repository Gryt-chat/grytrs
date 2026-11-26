//! An animated WebP through libwebp's WebPAnimEncoder, set up as libvips' webpsave sets it up for
//! sharp's `webp({ quality: 75, effort: 4, loop: 0 })`. libwebp only encodes here; decoding is Rust.

use image::RgbaImage;
use libwebp_sys as w;

struct Encoder(*mut w::WebPAnimEncoder);

impl Drop for Encoder {
    fn drop(&mut self) {
        // SAFETY: made by WebPAnimEncoderNewInternal and deleted only here.
        unsafe { w::WebPAnimEncoderDelete(self.0) }
    }
}

struct Picture(w::WebPPicture);

impl Drop for Picture {
    fn drop(&mut self) {
        // SAFETY: initialised by WebPPictureInitInternal; Free accepts a picture with nothing imported.
        unsafe { w::WebPPictureFree(&mut self.0) }
    }
}

fn error(enc: &Encoder) -> String {
    // SAFETY: the encoder is live; libwebp returns a static or encoder-owned C string.
    let msg = unsafe { w::WebPAnimEncoderGetError(enc.0) };
    if msg.is_null() {
        return "WebP encoding failed".into();
    }
    // SAFETY: non-null and NUL-terminated, per libwebp.
    unsafe { std::ffi::CStr::from_ptr(msg) }.to_string_lossy().into_owned()
}

/// Every frame the same size, looping forever. Delays are in milliseconds.
pub fn encode(frames: &[(RgbaImage, u32)]) -> Result<Vec<u8>, String> {
    let (width, height) = frames.first().map(|(f, _)| f.dimensions()).ok_or("no frames")?;
    if frames.iter().any(|(f, _)| f.dimensions() != (width, height)) || width > 16383 || height > 16383 {
        return Err("frames of different sizes".into());
    }
    let (cw, ch) = (width as i32, height as i32);
    // SAFETY: each struct is zeroed, then filled in by libwebp's own init function, which checks
    // the ABI version, before anything reads it. Frame buffers outlive the calls that read them.
    unsafe {
        let mut opts: w::WebPAnimEncoderOptions = std::mem::zeroed();
        if w::WebPAnimEncoderOptionsInitInternal(&mut opts, w::WEBP_MUX_ABI_VERSION as i32) == 0 {
            return Err("libwebp version mismatch".into());
        }
        opts.anim_params.loop_count = 0;
        // libvips' defaults: no forced keyframes, no size search, lossy frames only.
        (opts.kmin, opts.kmax, opts.minimize_size, opts.allow_mixed) = (i32::MAX - 1, i32::MAX, 0, 0);
        let enc = Encoder(w::WebPAnimEncoderNewInternal(cw, ch, &opts, w::WEBP_MUX_ABI_VERSION as i32));
        if enc.0.is_null() {
            return Err("libwebp could not start an animation".into());
        }
        let mut config: w::WebPConfig = std::mem::zeroed();
        if w::WebPConfigInitInternal(&mut config, w::WebPPreset::WEBP_PRESET_DEFAULT, 75.0, w::WEBP_ENCODER_ABI_VERSION as i32) == 0 {
            return Err("libwebp version mismatch".into());
        }
        (config.method, config.alpha_quality) = (4, 100);
        if w::WebPValidateConfig(&config) == 0 {
            return Err("bad WebP settings".into());
        }
        let mut at: i32 = 0;
        for (img, delay) in frames {
            let mut pic = Picture(std::mem::zeroed());
            if w::WebPPictureInitInternal(&mut pic.0, w::WEBP_ENCODER_ABI_VERSION as i32) == 0 {
                return Err("libwebp version mismatch".into());
            }
            (pic.0.width, pic.0.height, pic.0.use_argb) = (cw, ch, 1);
            if w::WebPPictureImportRGBA(&mut pic.0, img.as_raw().as_ptr(), cw * 4) == 0 {
                return Err("libwebp ran out of memory".into());
            }
            if w::WebPAnimEncoderAdd(enc.0, &mut pic.0, at, &config) == 0 {
                return Err(error(&enc));
            }
            at = at.saturating_add(i32::try_from(*delay).unwrap_or(i32::MAX));
        }
        if w::WebPAnimEncoderAdd(enc.0, std::ptr::null_mut(), at, std::ptr::null()) == 0 {
            return Err(error(&enc));
        }
        let mut data: w::WebPData = std::mem::zeroed();
        if w::WebPAnimEncoderAssemble(enc.0, &mut data) == 0 || data.bytes.is_null() {
            return Err(error(&enc));
        }
        let out = std::slice::from_raw_parts(data.bytes, data.size).to_vec();
        w::WebPFree(data.bytes as *mut std::ffi::c_void);
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use image::AnimationDecoder;

    #[test]
    fn reads_back_as_an_animation() {
        let red = image::RgbaImage::from_pixel(16, 8, image::Rgba([255, 0, 0, 255]));
        let blue = image::RgbaImage::from_pixel(16, 8, image::Rgba([0, 0, 255, 255]));
        let file = super::encode(&[(red, 40), (blue, 70)]).unwrap();
        let dec = image::codecs::webp::WebPDecoder::new(std::io::Cursor::new(&file)).unwrap();
        assert!(dec.has_animation());
        let frames: Vec<_> = dec.into_frames().collect::<Result<_, _>>().unwrap();
        assert_eq!(frames.len(), 2);
        let px = frames[0].buffer().get_pixel(4, 4).0;
        assert!(px[0] > 240 && px[1] < 16 && px[3] == 255, "{px:?}");
        assert!(frames[1].buffer().get_pixel(4, 4).0[2] > 240);
        assert_eq!(frames[1].delay().numer_denom_ms(), (70, 1));
    }
}
