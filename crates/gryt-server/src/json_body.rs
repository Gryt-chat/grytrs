use std::io::Write;

use http_body_util::BodyExt;
use hyper::body::Incoming;
use hyper::{HeaderMap, StatusCode};
use serde_json::{Value, json};

use crate::http::{Res, json};

fn refuse(status: StatusCode, error: &str, message: &str) -> Res {
    json(status, &json!({ "error": error, "message": message }))
}

fn invalid(status: StatusCode, message: &str) -> Res {
    refuse(status, "invalid_body", message)
}

fn too_large(limit: usize) -> Res {
    refuse(StatusCode::PAYLOAD_TOO_LARGE, "body_too_large", &format!("The body is too large. The limit is {} KB.", (limit as f64 / 1024.0).round()))
}

fn is_type(headers: &HeaderMap, ty: &str, sub: &str) -> bool {
    let has_body = headers.contains_key("transfer-encoding")
        || headers.get("content-length").and_then(|v| v.to_str().ok()).is_some_and(|v| !crate::polls::js_number(&Value::String(v.into())).is_nan());
    let parsed = headers.get("content-type").and_then(|v| v.to_str().ok()).and_then(crate::multipart::content_type);
    has_body && parsed.is_some_and(|(t, s, _)| t == ty && s == sub)
}

pub(crate) fn is_json(headers: &HeaderMap) -> bool {
    is_type(headers, "application", "json")
}

pub(crate) async fn read_raw(headers: &HeaderMap, body: Incoming, limit: usize) -> Result<Vec<u8>, Res> {
    if !is_type(headers, "application", "octet-stream") {
        return Ok(Vec::new());
    }
    read_bytes(headers, body, limit).await
}

pub(crate) async fn read(headers: &HeaderMap, body: Incoming, limit: usize) -> Result<Value, Res> {
    if !is_json(headers) {
        return Ok(json!({}));
    }
    let header = |k: &str| headers.get(k).and_then(|v| v.to_str().ok());
    let charset = header("content-type").and_then(crate::multipart::content_type).and_then(|(_, _, p)| p.into_iter().find(|(n, _)| n == "charset").map(|(_, v)| v.to_lowercase())).unwrap_or("utf-8".into());
    if !charset.starts_with("utf-") {
        return Err(invalid(StatusCode::UNSUPPORTED_MEDIA_TYPE, &format!("unsupported charset \"{}\"", charset.to_uppercase())));
    }
    let bytes = read_bytes(headers, body, limit).await?;
    let text = decode(&bytes, &charset);
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    if text.is_empty() {
        return Ok(json!({}));
    }
    let first = text.trim_start_matches([' ', '\t', '\n', '\r']).chars().next();
    let parsed = matches!(first, Some('{' | '[')).then(|| serde_json::from_str::<Value>(text).ok()).flatten();
    parsed.ok_or_else(|| refuse(StatusCode::BAD_REQUEST, "invalid_json", "The body isn't valid JSON."))
}

fn decode(bytes: &[u8], charset: &str) -> String {
    let (big, bytes) = match (charset, bytes) {
        ("utf-16be", _) => (true, bytes),
        ("utf-16le", _) => (false, bytes),
        ("utf-16", [0xfe, 0xff, rest @ ..]) => (true, rest),
        ("utf-16", [0xff, 0xfe, rest @ ..]) => (false, rest),
        ("utf-16", _) => (false, bytes),
        _ => return String::from_utf8_lossy(bytes).into_owned(),
    };
    let units = bytes.chunks_exact(2).map(|p| if big { u16::from_be_bytes([p[0], p[1]]) } else { u16::from_le_bytes([p[0], p[1]]) });
    char::decode_utf16(units).map(|c| c.unwrap_or('\u{fffd}')).collect()
}

async fn read_bytes(headers: &HeaderMap, body: Incoming, limit: usize) -> Result<Vec<u8>, Res> {
    let header = |k: &str| headers.get(k).and_then(|v| v.to_str().ok());
    let encoding = header("content-encoding").unwrap_or("identity").to_lowercase();
    if !matches!(encoding.as_str(), "identity" | "gzip" | "deflate") {
        return Err(invalid(StatusCode::UNSUPPORTED_MEDIA_TYPE, &format!("unsupported content encoding \"{encoding}\"")));
    }
    let length = header("content-length").filter(|_| encoding == "identity").and_then(|v| crate::js::trim(v).parse::<usize>().ok());
    if length.is_some_and(|n| n > limit) {
        return Err(too_large(limit));
    }
    let mut sink = Sink::new(&encoding, limit);
    let mut body = body;
    while let Some(frame) = body.frame().await {
        let Ok(frame) = frame else { return Err(invalid(StatusCode::BAD_REQUEST, "request aborted")) };
        if let Ok(data) = frame.into_data() {
            sink.push(&data)?;
        }
    }
    if length.is_some_and(|n| n != sink.seen) {
        return Err(invalid(StatusCode::BAD_REQUEST, "request size did not match content length"));
    }
    sink.finish()
}

struct Capped {
    out: Vec<u8>,
    limit: usize,
    over: bool,
}

impl Write for Capped {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if self.out.len() + buf.len() > self.limit {
            self.over = true;
            return Err(std::io::Error::other("body too large"));
        }
        self.out.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

enum Decoder {
    Identity(Capped),
    Gzip(flate2::write::MultiGzDecoder<Capped>),
    Deflate(flate2::write::ZlibDecoder<Capped>),
}

struct Sink {
    decoder: Decoder,
    seen: usize,
    limit: usize,
}

impl Sink {
    fn new(encoding: &str, limit: usize) -> Self {
        let out = Capped { out: Vec::new(), limit, over: false };
        let decoder = match encoding {
            "gzip" => Decoder::Gzip(flate2::write::MultiGzDecoder::new(out)),
            "deflate" => Decoder::Deflate(flate2::write::ZlibDecoder::new(out)),
            _ => Decoder::Identity(out),
        };
        Self { decoder, seen: 0, limit }
    }

    fn out(&mut self) -> &mut Capped {
        match &mut self.decoder {
            Decoder::Identity(c) => c,
            Decoder::Gzip(d) => d.get_mut(),
            Decoder::Deflate(d) => d.get_mut(),
        }
    }

    fn fail(&mut self) -> Res {
        if self.out().over { too_large(self.limit) } else { invalid(StatusCode::BAD_REQUEST, "incorrect header check") }
    }

    fn push(&mut self, mut data: &[u8]) -> Result<(), Res> {
        self.seen += data.len();
        if self.seen > self.limit {
            return Err(too_large(self.limit));
        }
        while !data.is_empty() {
            let wrote = match &mut self.decoder {
                Decoder::Identity(c) => c.write(data),
                Decoder::Gzip(d) => d.write(data),
                Decoder::Deflate(d) => d.write(data),
            };
            match wrote {
                // A zlib stream takes nothing after its end, and trailing bytes were always ignored.
                Ok(0) => return Ok(()),
                Ok(n) => data = &data[n..],
                Err(_) => return Err(self.fail()),
            }
        }
        Ok(())
    }

    fn finish(mut self) -> Result<Vec<u8>, Res> {
        let done = match &mut self.decoder {
            Decoder::Identity(_) => Ok(()),
            Decoder::Gzip(d) => d.try_finish(),
            Decoder::Deflate(d) => d.try_finish(),
        };
        match done {
            Ok(()) => Ok(std::mem::take(&mut self.out().out)),
            Err(_) => Err(self.fail()),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};

    use super::{Sink, decode};

    fn run(encoding: &str, limit: usize, body: &[u8]) -> Result<Vec<u8>, u16> {
        let mut sink = Sink::new(encoding, limit);
        for chunk in body.chunks(7) {
            sink.push(chunk).map_err(|r| r.status().as_u16())?;
        }
        sink.finish().map_err(|r| r.status().as_u16())
    }

    fn gzip(data: &[u8]) -> Vec<u8> {
        let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
        e.write_all(data).unwrap();
        e.finish().unwrap()
    }

    fn zlib(data: &[u8]) -> Vec<u8> {
        let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
        e.write_all(data).unwrap();
        e.finish().unwrap()
    }

    #[test]
    fn compressed_bodies_inflate_as_before() {
        let text = b"{\"a\":1}";
        assert_eq!(run("gzip", 1024, &gzip(text)).unwrap(), text);
        assert_eq!(run("deflate", 1024, &zlib(text)).unwrap(), text);
        assert_eq!(run("identity", 1024, text).unwrap(), text);
        let mut two = gzip(b"{\"a\":");
        two.extend(gzip(b"1}"));
        assert_eq!(run("gzip", 1024, &two).unwrap(), text);
        let mut tail = zlib(text);
        tail.extend(b"junk");
        assert_eq!(run("deflate", 1024, &tail).unwrap(), text);
        let mut old = Vec::new();
        flate2::read::ZlibDecoder::new(&tail[..]).read_to_end(&mut old).unwrap();
        assert_eq!(old, text);
    }

    #[test]
    fn broken_compressed_bodies_are_refused() {
        let whole = gzip(b"{\"a\":1}");
        assert_eq!(run("gzip", 1024, &whole[..whole.len() - 3]), Err(400));
        assert_eq!(run("gzip", 1024, b"not gzip at all"), Err(400));
        assert_eq!(run("deflate", 1024, b"not zlib at all"), Err(400));
        let mut junk = whole.clone();
        junk.extend(b"junk");
        assert_eq!(run("gzip", 1024, &junk), Err(400));
    }

    #[test]
    fn inflated_and_compressed_sizes_are_both_capped() {
        let bomb = gzip(&vec![b' '; 10 * 1024 * 1024]);
        assert!(bomb.len() < 64 * 1024);
        assert_eq!(run("gzip", 64 * 1024, &bomb), Err(413));
        assert_eq!(run("deflate", 64 * 1024, &zlib(&vec![b' '; 10 * 1024 * 1024])), Err(413));
        let members: Vec<u8> = std::iter::repeat_n(gzip(b""), 200).flatten().collect();
        assert!(members.len() > 2048);
        assert_eq!(run("gzip", 2048, &members), Err(413));
        assert_eq!(run("identity", 4, b"12345"), Err(413));
        assert_eq!(run("identity", 5, b"12345").unwrap(), b"12345");
    }

    fn utf16(text: &str, big: bool) -> Vec<u8> {
        text.encode_utf16().flat_map(|u| if big { u.to_be_bytes() } else { u.to_le_bytes() }).collect()
    }

    #[test]
    fn utf16_bodies_decode_by_charset_and_bom() {
        let text = "{\"a\":\"æ😀\"}";
        assert_eq!(decode(&utf16(text, false), "utf-16le"), text);
        assert_eq!(decode(&utf16(text, true), "utf-16be"), text);
        assert_eq!(decode(&utf16(text, false), "utf-16"), text);
        let mut be = vec![0xfe, 0xff];
        be.extend(utf16(text, true));
        assert_eq!(decode(&be, "utf-16"), text);
        let mut le = vec![0xff, 0xfe];
        le.extend(utf16(text, false));
        assert_eq!(decode(&le, "utf-16"), text);
    }

    #[test]
    fn utf8_stays_utf8() {
        assert_eq!(decode("{\"a\":\"æ\"}".as_bytes(), "utf-8"), "{\"a\":\"æ\"}");
    }
}
