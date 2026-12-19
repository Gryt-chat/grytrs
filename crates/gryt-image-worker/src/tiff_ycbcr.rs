use std::io::{Cursor, Read};

use image::RgbaImage;
use tiff::decoder::ifd::Value;
use tiff::decoder::{Decoder, DecodingResult};
use tiff::tags::Tag;

use crate::decode::{MAX_INPUT_PIXELS, PIXEL_LIMIT, err};

const JPEG: u64 = 7;

pub fn read(b: &[u8]) -> Option<Result<RgbaImage, String>> {
    let mut d = Decoder::new(Cursor::new(b)).ok()?;
    let ycbcr = d.find_tag_unsigned::<u16>(Tag::PhotometricInterpretation).ok()?? == 6;
    ycbcr.then(|| decode(&mut d, b))
}

// JPEG-in-TIFF decodes outside image's Limits and the fax codecs are more parser for nothing.
pub fn compression_allowed(b: &[u8]) -> bool {
    let Ok(mut d) = Decoder::new(Cursor::new(b)) else { return false };
    tag(&mut d, 259).is_ok_and(|c| matches!(c.as_deref().and_then(<[u64]>::first).copied().unwrap_or(1), 1 | 5 | 8 | 32946 | 32773))
}

fn tag(d: &mut Decoder<Cursor<&[u8]>>, t: u16) -> Result<Option<Vec<u64>>, String> {
    d.find_tag_unsigned_vec(Tag::from_u16_exhaustive(t)).map_err(err)
}

fn rationals(d: &mut Decoder<Cursor<&[u8]>>, t: u16, n: usize) -> Option<Vec<f32>> {
    let Ok(Some(Value::List(v))) = d.find_tag(Tag::from_u16_exhaustive(t)) else { return None };
    let v: Vec<f32> = v.into_iter().filter_map(|r| if let Value::Rational(a, b) = r { Some(a as f32 / b.max(1) as f32) } else { None }).collect();
    (v.len() == n).then_some(v)
}

fn decode(d: &mut Decoder<Cursor<&[u8]>>, b: &[u8]) -> Result<RgbaImage, String> {
    let (w, h) = d.dimensions().map_err(err)?;
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > MAX_INPUT_PIXELS {
        return Err(PIXEL_LIMIT.into());
    }
    let one = |v: Option<Vec<u64>>, default: u64| v.and_then(|v| v.first().copied()).unwrap_or(default);
    let compression = one(tag(d, 259)?, 1);
    let (hs, vs) = match tag(d, 530)?.as_deref() {
        None => (2, 2),
        Some(&[hs, vs]) => (hs, vs),
        Some(_) => return Err("YCbCr subsampling needs two values".into()),
    };
    if compression == JPEG || (hs, vs) == (1, 1) {
        let DecodingResult::U8(px) = d.read_image().map_err(err)? else { return Err("YCbCr TIFF that isn't 8-bit".into()) };
        let jfif = Ycc::default();
        let mut img = RgbaImage::new(w, h);
        for (o, &[y, cb, cr]) in img.pixels_mut().zip(px.as_chunks::<3>().0) {
            // libvips reads 4:4:4 YCbCr outside JPEG as if it were RGB (GRYT-2539).
            o.0 = if compression == JPEG { jfif.rgb(y, cb, cr) } else { [y, cb, cr, 255] };
        }
        return Ok(img);
    }
    if !matches!(hs, 1 | 2 | 4) || !matches!(vs, 1 | 2 | 4) {
        return Err("YCbCr subsampling must be 1, 2 or 4".into());
    }
    if tag(d, 258)?.is_some_and(|b| b.iter().any(|&b| b != 8)) || one(tag(d, 277)?, 1) != 3 || one(tag(d, 284)?, 1) != 1 || one(tag(d, 317)?, 1) != 1 {
        return Err("Only 8-bit chunky YCbCr with no predictor is read".into());
    }
    let (Some(offsets), Some(counts)) = (tag(d, 273)?, tag(d, 279)?) else { return Err("YCbCr TIFF without strips".into()) };
    let rps = one(tag(d, 278)?, u64::from(h)).clamp(1, u64::from(h)) as u32;
    if (offsets.len() as u64) < u64::from(h.div_ceil(rps)) || counts.len() < offsets.len() {
        return Err("Too few strips".into());
    }
    let ycc = Ycc { refbw: rationals(d, 532, 6).unwrap_or(Ycc::default().refbw), luma: rationals(d, 529, 3).unwrap_or(Ycc::default().luma) };
    let (hs, vs) = (hs as u32, vs as u32);
    let (unit, across) = ((hs * vs + 2) as usize, w.div_ceil(hs));
    let mut img = RgbaImage::new(w, h);
    for (s, y0) in (0..h).step_by(rps as usize).enumerate() {
        let rows = rps.min(h - y0);
        let want = across as usize * rows.div_ceil(vs) as usize * unit;
        let raw = usize::try_from(offsets[s]).ok().zip(usize::try_from(counts[s]).ok()).and_then(|(o, n)| b.get(o..o.checked_add(n)?)).ok_or("Strip outside the file")?;
        let data = inflate(compression, raw, want)?;
        if data.len() < want {
            return Err("Strip ends early".into());
        }
        for (k, block) in data.chunks_exact(unit).enumerate() {
            let (bx, by) = ((k as u32 % across) * hs, (k as u32 / across) * vs);
            let (cb, cr) = (block[unit - 2], block[unit - 1]);
            for j in 0..vs {
                for i in 0..hs {
                    let (x, y) = (bx + i, by + j);
                    if x < w && y < rows {
                        img.put_pixel(x, y0 + y, image::Rgba(ycc.rgb(block[(j * hs + i) as usize], cb, cr)));
                    }
                }
            }
        }
    }
    Ok(img)
}

fn inflate(compression: u64, raw: &[u8], want: usize) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(want);
    match compression {
        1 => out.extend_from_slice(&raw[..raw.len().min(want)]),
        5 => {
            out.resize(want, 0);
            let mut lzw = weezl::decode::Decoder::with_tiff_size_switch(weezl::BitOrder::Msb, 8);
            let (mut i, mut o) = (0, 0);
            while o < want {
                let r = lzw.decode_bytes(&raw[i..], &mut out[o..]);
                (i, o) = (i + r.consumed_in, o + r.consumed_out);
                if !matches!(r.status.map_err(err)?, weezl::LzwStatus::Ok) || r.consumed_in + r.consumed_out == 0 {
                    break;
                }
            }
            out.truncate(o);
        }
        8 | 32946 => {
            flate2::read::ZlibDecoder::new(raw).take(want as u64).read_to_end(&mut out).map_err(err)?;
        }
        32773 => {
            let mut i = 0;
            while i < raw.len() && out.len() < want {
                let n = raw[i] as i8;
                i += 1;
                if n >= 0 {
                    let end = raw.len().min(i + n as usize + 1);
                    out.extend_from_slice(&raw[i..end]);
                    i = end;
                } else if n != -128 {
                    let Some(&v) = raw.get(i) else { break };
                    out.resize(out.len() + (1 - n as isize) as usize, v);
                    i += 1;
                }
            }
            out.truncate(want);
        }
        c => return Err(format!("YCbCr TIFF with compression {c}")),
    }
    Ok(out)
}

struct Ycc {
    refbw: Vec<f32>,
    luma: Vec<f32>,
}

impl Default for Ycc {
    fn default() -> Self {
        Ycc { refbw: vec![0.0, 255.0, 128.0, 255.0, 128.0, 255.0], luma: vec![0.299, 0.587, 0.114] }
    }
}

impl Ycc {
    fn rgb(&self, y: u8, cb: u8, cr: u8) -> [u8; 4] {
        let code = |c: f32, black: f32, white: f32, range: f32| (c - black.trunc()) * range / if white == black { 1.0 } else { white - black };
        let r = &self.refbw;
        let y = code(f32::from(y), r[0], r[1], 255.0).trunc();
        let cb = code(f32::from(cb) - 128.0, r[2] - 128.0, r[3] - 128.0, 127.0).trunc();
        let cr = code(f32::from(cr) - 128.0, r[4] - 128.0, r[5] - 128.0, 127.0).trunc();
        let [lr, lg, lb] = [self.luma[0], self.luma[1], self.luma[2]];
        let (d1, d3) = (2.0 - 2.0 * lr, 2.0 - 2.0 * lb);
        let px = |v: f32| v.round().clamp(0.0, 255.0) as u8;
        [px(y + d1 * cr), px(y - (d1 * lr / lg) * cr - (d3 * lb / lg) * cb), px(y + d3 * cb), 255]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn corpus() -> Vec<(String, Vec<u8>, Value)> {
        let d: Value = serde_json::from_str(include_str!("testdata/ycbcr_corpus.json")).unwrap();
        let b64 = |s: &str| base64::Engine::decode(&base64::engine::general_purpose::STANDARD, s).unwrap();
        d.as_array().unwrap().iter().map(|c| (c["name"].as_str().unwrap().to_string(), b64(c["input"].as_str().unwrap()), c.clone())).collect()
    }

    #[test]
    fn reads_what_sharp_reads() {
        for (name, bytes, want) in corpus() {
            let img = read(&bytes).unwrap().unwrap();
            assert_eq!((u64::from(img.width()), u64::from(img.height())), (want["width"].as_u64().unwrap(), want["height"].as_u64().unwrap()), "{name}");
            for p in want["pixels"].as_array().unwrap() {
                let p: Vec<u8> = p.as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as u8).collect();
                let got = img.get_pixel(p[0].into(), p[1].into());
                assert!(got.0[..3].iter().zip(&p[2..]).all(|(g, w)| g.abs_diff(*w) <= 3), "{name} at {},{}: {got:?} want {:?}", p[0], p[1], &p[2..]);
            }
        }
        let mut png = Vec::new();
        image::RgbImage::new(4, 4).write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        assert!(read(&png).is_none());
        let mut rgb = Vec::new();
        tiff::encoder::TiffEncoder::new(Cursor::new(&mut rgb)).unwrap().write_image::<tiff::encoder::colortype::RGB8>(4, 4, &[0; 48]).unwrap();
        assert!(read(&rgb).is_none());
    }

    #[test]
    fn survives_mangled_files() {
        let mut s = 2536u32;
        let mut next = || {
            s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            s >> 8
        };
        for (name, good, _) in corpus() {
            for _ in 0..500 {
                let mut b = good.clone();
                for _ in 0..1 + next() % 4 {
                    let at = next() as usize % b.len();
                    b[at] = next() as u8;
                }
                if next() % 4 == 0 {
                    b.truncate(next() as usize % b.len());
                }
                if let Some(Ok(img)) = read(&b) {
                    assert!(u64::from(img.width()) * u64::from(img.height()) <= MAX_INPUT_PIXELS, "{name}");
                }
            }
        }
    }
}
