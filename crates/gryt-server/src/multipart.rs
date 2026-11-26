//! busboy 1.6's `multipart/form-data` parser, as multer 2 drives it, kept byte for byte:
//! the same header limits, the same boundary rules and the same refusals.

const MAX_HEADER_PAIRS: usize = 2000;
const MAX_HEADER_SIZE: usize = 16 * 1024;
const FIELD_SIZE_LIMIT: usize = 1024 * 1024;

fn token(c: u8) -> bool {
    matches!(c, 0x21 | 0x23..=0x27 | 0x2a..=0x2b | 0x2d..=0x2e | 0x30..=0x39 | 0x41..=0x5a | 0x5e..=0x7a | 0x7c | 0x7e)
}
fn qdtext(c: u8) -> bool {
    matches!(c, 0x09 | 0x20..=0x21 | 0x23..=0x5b | 0x5d..=0x7e | 0x80..=0xff)
}
fn charset_char(c: u8) -> bool {
    matches!(c, 0x21 | 0x23..=0x26 | 0x2b | 0x2d | 0x30..=0x39 | 0x41..=0x5a | 0x5e..=0x7b | 0x7d..=0x7e)
}
fn extended(c: u8) -> bool {
    matches!(c, 0x21 | 0x23..=0x24 | 0x26 | 0x2b | 0x2d..=0x2e | 0x30..=0x39 | 0x41..=0x5a | 0x5e..=0x7a | 0x7c | 0x7e)
}
fn field_vchar(c: u8) -> bool {
    matches!(c, 0x09 | 0x20..=0x7e | 0x80..=0xff)
}
fn hex(c: u8) -> Option<u8> {
    (c as char).to_digit(16).map(|d| d as u8)
}
fn latin1(b: &[u8]) -> String {
    b.iter().map(|&c| c as char).collect()
}

/// `getDecoder`. `hint` under 2 means plain ASCII, which UTF-8 returns as it is. Any other
/// charset fails, as busboy's TextDecoder fallback always does: it binds `this` on an arrow.
fn decode(data: &[u8], charset: &str, hint: u8) -> Option<String> {
    if data.is_empty() {
        return Some(String::new());
    }
    Some(match charset.to_ascii_lowercase().as_str() {
        "utf-8" | "utf8" if hint < 2 => latin1(data),
        "utf-8" | "utf8" => String::from_utf8_lossy(data).into_owned(),
        "latin1" | "ascii" | "us-ascii" | "iso-8859-1" | "iso8859-1" | "iso88591" | "iso_8859-1" | "windows-1252" | "iso_8859-1:1987" | "cp1252" | "x-cp1252" => latin1(data),
        "utf16le" | "utf-16le" | "ucs2" | "ucs-2" => String::from_utf16_lossy(&data.chunks(2).filter(|p| p.len() == 2).map(|p| u16::from_le_bytes([p[0], p[1]])).collect::<Vec<_>>()),
        "base64" => base64_encode(data),
        _ => return None,
    })
}

fn base64_encode(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in data.chunks(3) {
        let n = (u32::from(c[0]) << 16) | (u32::from(*c.get(1).unwrap_or(&0)) << 8) | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..4 {
            out.push(if i <= c.len() { T[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

/// A quoted string from `i` (on the opening quote), or None when malformed. Returns the
/// value and the index after the closing quote.
fn quoted(s: &[u8], mut i: usize) -> Option<(Vec<u8>, usize)> {
    i += 1;
    let mut value = Vec::new();
    let mut start = i;
    let mut escaping = false;
    while i < s.len() {
        let c = s[i];
        if c == b'\\' {
            if escaping {
                start = i;
                escaping = false;
            } else {
                value.extend_from_slice(&s[start..i]);
                escaping = true;
            }
        } else if c == b'"' {
            if escaping {
                start = i;
                escaping = false;
            } else {
                value.extend_from_slice(&s[start..i]);
                return Some((value, i + 1));
            }
        } else {
            if escaping {
                start = i - 1;
                escaping = false;
            }
            if !qdtext(c) {
                return None;
            }
        }
        i += 1;
    }
    None
}

fn unquoted(s: &[u8], mut i: usize) -> Option<(Vec<u8>, usize)> {
    let start = i;
    while i < s.len() && token(s[i]) {
        i += 1;
    }
    (i > start).then(|| (s[start..i].to_vec(), i))
}

fn skip_ows(s: &[u8], mut i: usize) -> usize {
    while i < s.len() && matches!(s[i], b' ' | b'\t') {
        i += 1;
    }
    i
}

/// `parseContentType`: lowercased type and subtype, and the first value of each parameter.
pub(crate) fn content_type(s: &str) -> Option<(String, String, Vec<(String, String)>)> {
    let s = s.as_bytes();
    let slash = s.iter().position(|&c| !token(c))?;
    if s[slash] != b'/' || slash == 0 {
        return None;
    }
    let mut i = slash + 1;
    let sub = i;
    while i < s.len() && token(s[i]) {
        i += 1;
    }
    if i == sub {
        return None;
    }
    let subtype = latin1(&s[sub..i]).to_lowercase();
    let mut params: Vec<(String, String)> = Vec::new();
    while i < s.len() {
        i = skip_ows(s, i);
        if i == s.len() {
            break;
        }
        if s[i] != b';' {
            return None;
        }
        i = skip_ows(s, i + 1);
        let name_start = i;
        while i < s.len() && token(s[i]) {
            i += 1;
        }
        if i == s.len() || s[i] != b'=' {
            return None;
        }
        let name = latin1(&s[name_start..i]).to_lowercase();
        i += 1;
        if i == s.len() {
            return None;
        }
        let (value, next) = if s[i] == b'"' { quoted(s, i)? } else { unquoted(s, i)? };
        i = next;
        if !params.iter().any(|(n, _)| *n == name) {
            params.push((name, latin1(&value)));
        }
    }
    Some((latin1(&s[..slash]).to_lowercase(), subtype, params))
}

/// `parseDisposition`, with busboy's default decoder: none, so a plain UTF-8 `filename`
/// reads one latin1 character per byte, as in TS (GRYT-2312).
fn disposition(s: &[u8]) -> Option<(String, Vec<(String, String)>)> {
    let mut i = s.iter().position(|&c| !token(c)).unwrap_or(s.len());
    let kind = latin1(&s[..i]).to_lowercase();
    let mut params: Vec<(String, String)> = Vec::new();
    while i < s.len() {
        i = skip_ows(s, i);
        if i == s.len() {
            break;
        }
        if s[i] != b';' {
            return None;
        }
        i = skip_ows(s, i + 1);
        if i == s.len() {
            return None;
        }
        let name_start = i;
        while i < s.len() && token(s[i]) {
            i += 1;
        }
        if i == s.len() || s[i] != b'=' {
            return None;
        }
        let name = &s[name_start..i];
        let value = if name.last() == Some(&b'*') {
            i += 1;
            let cs = i;
            while i < s.len() && charset_char(s[i]) {
                i += 1;
            }
            if i == s.len() || s[i] != b'\'' {
                return None;
            }
            let charset = latin1(&s[cs..i]);
            i += 1;
            while i < s.len() && s[i] != b'\'' {
                i += 1;
            }
            if i == s.len() {
                return None;
            }
            i += 1;
            if i == s.len() {
                return None;
            }
            let (mut value, mut encode) = (Vec::new(), 0u8);
            while i < s.len() {
                let c = s[i];
                if extended(c) {
                    value.push(c);
                } else if c == b'%' {
                    let (hi, lo) = (s.get(i + 1).copied().and_then(hex), s.get(i + 2).copied().and_then(hex));
                    let (Some(hi), Some(lo)) = (hi.filter(|_| i + 2 < s.len()), lo) else { return None };
                    let byte = (hi << 4) + lo;
                    value.push(byte);
                    i += 2;
                    encode = if byte >= 128 { 2 } else { encode.max(1) };
                } else {
                    break;
                }
                i += 1;
            }
            decode(&value, &charset, encode)?
        } else {
            i += 1;
            if i == s.len() {
                return None;
            }
            let (value, next) = if s[i] == b'"' { quoted(s, i)? } else { unquoted(s, i)? };
            i = next;
            latin1(&value)
        };
        let name = latin1(name).to_lowercase();
        if !params.iter().any(|(n, _)| *n == name) {
            params.push((name, value));
        }
    }
    Some((kind, params))
}

/// busboy's `basename`: after the last slash of either kind, and `.` and `..` read as empty.
fn basename(path: &str) -> String {
    let tail = path.rsplit(['/', '\\']).next().unwrap_or("");
    if tail == "." || tail == ".." { String::new() } else { tail.to_string() }
}

#[derive(Debug, PartialEq)]
pub(crate) enum Event {
    File { field: Option<String>, filename: String, mime: String },
    /// Bytes of the file that's open, and whether this chunk reached the size limit.
    Data(Vec<u8>, bool),
    FileEnd,
    /// A field's name, value and whether it was cut at 1 MB.
    Field(Option<String>, String, bool),
}

enum Part {
    None,
    File { size: usize },
    Field { bytes: Vec<u8>, truncated: bool },
}

#[derive(Default)]
struct Headers {
    pairs: Vec<(String, String)>,
    count: usize,
    bytes: usize,
    state: u8,
    name: Vec<u8>,
    value: Vec<u8>,
    crlf: u8,
}

/// The parser. `push` takes body bytes in any chunking and hands back what they completed.
pub(crate) struct Parser {
    delimiter: Vec<u8>,
    carry: Vec<u8>,
    headers: Option<Headers>,
    post_boundary: u8,
    skip: bool,
    part: Part,
    part_charset: String,
    part_name: Option<String>,
    file_limit: usize,
    pub complete: bool,
}

impl Parser {
    /// `file_limit` is multer's `fileSize` plus one, so a file exactly at the limit passes.
    pub(crate) fn new(boundary: &str, file_limit: usize) -> Parser {
        let mut p = Parser {
            delimiter: format!("\r\n--{boundary}").into_bytes(),
            carry: Vec::new(),
            headers: None,
            post_boundary: 0,
            skip: false,
            part: Part::None,
            part_charset: "utf8".into(),
            part_name: None,
            file_limit,
            complete: false,
        };
        let mut sink = Vec::new();
        let _ = p.push(b"\r\n", &mut sink);
        p
    }

    pub(crate) fn push(&mut self, chunk: &[u8], out: &mut Vec<Event>) -> Result<(), &'static str> {
        if self.complete {
            return Ok(());
        }
        self.carry.extend_from_slice(chunk);
        let d = self.delimiter.len();
        loop {
            let found = self.carry.windows(d).position(|w| w == self.delimiter.as_slice());
            match found {
                Some(at) => {
                    let data: Vec<u8> = self.carry.drain(..at + d).take(at).collect();
                    self.data(&data, out)?;
                    self.matched(out);
                    if self.complete {
                        return Ok(());
                    }
                }
                None => {
                    // Everything but a tail that could still become a delimiter.
                    let held = (1..d.min(self.carry.len() + 1)).rev().find(|&k| self.carry.ends_with(&self.delimiter[..k])).unwrap_or(0);
                    let safe = self.carry.len() - held;
                    let data: Vec<u8> = self.carry.drain(..safe).collect();
                    return self.data(&data, out);
                }
            }
        }
    }

    fn matched(&mut self, out: &mut Vec<Event>) {
        self.post_boundary = 1;
        match std::mem::replace(&mut self.part, Part::None) {
            Part::File { .. } => out.push(Event::FileEnd),
            Part::Field { bytes, truncated } => {
                // A Buffer, so UTF-8 always decodes: hint 2 gives that here.
                let value = decode(&bytes, &self.part_charset, 2).unwrap_or_default();
                out.push(Event::Field(self.part_name.clone(), value, truncated));
            }
            Part::None => {}
        }
    }

    fn data(&mut self, data: &[u8], out: &mut Vec<Event>) -> Result<(), &'static str> {
        let mut start = 0;
        let end = data.len();
        loop {
            if start == end {
                return Ok(());
            }
            if let Some(h) = &mut self.headers {
                let at = header_push(h, data, start)?;
                if h.state == 4 {
                    let done = std::mem::take(&mut h.pairs);
                    self.headers = None;
                    self.begin(&done, out);
                }
                start = at;
            }
            if start == end {
                return Ok(());
            }
            if self.post_boundary == 1 {
                match data[start] {
                    b'-' => {
                        self.post_boundary = 2;
                        start += 1;
                    }
                    b'\r' => {
                        self.post_boundary = 3;
                        start += 1;
                    }
                    _ => self.post_boundary = 0,
                }
                if start == end {
                    return Ok(());
                }
            }
            if self.post_boundary == 2 {
                self.post_boundary = 0;
                if data[start] == b'-' {
                    self.complete = true;
                    return Ok(());
                }
                self.body(b"-", out);
            } else if self.post_boundary == 3 {
                self.post_boundary = 0;
                if data[start] == b'\n' {
                    start += 1;
                    self.headers = Some(Headers::default());
                    continue;
                }
                self.body(b"\r", out);
            }
            self.body(&data[start..], out);
            return Ok(());
        }
    }

    fn body(&mut self, data: &[u8], out: &mut Vec<Event>) {
        if self.skip {
            return;
        }
        match &mut self.part {
            Part::File { size } => {
                let take = data.len().min(self.file_limit - *size);
                *size += take;
                let hit = *size == self.file_limit;
                if take > 0 || hit {
                    out.push(Event::Data(data[..take].to_vec(), hit));
                }
                if hit {
                    self.skip = true;
                }
            }
            Part::Field { bytes, truncated } => {
                let take = data.len().min(FIELD_SIZE_LIMIT - bytes.len());
                bytes.extend_from_slice(&data[..take]);
                if bytes.len() == FIELD_SIZE_LIMIT {
                    self.skip = true;
                    *truncated = true;
                }
            }
            Part::None => {}
        }
    }

    /// The header callback: a file, a field, or a part to skip.
    fn begin(&mut self, headers: &[(String, String)], out: &mut Vec<Event>) {
        self.skip = false;
        self.part_charset = "utf8".into();
        self.part_name = None;
        let first = |k: &str| headers.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        let Some((kind, params)) = first("content-disposition").and_then(|d| disposition(&d.chars().map(|c| c as u8).collect::<Vec<_>>())) else {
            self.skip = true;
            return;
        };
        if kind != "form-data" {
            self.skip = true;
            return;
        }
        let param = |k: &str| params.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
        self.part_name = param("name").filter(|n| !n.is_empty());
        let filename = param("filename*").filter(|f| !f.is_empty()).or_else(|| param("filename").filter(|f| !f.is_empty())).map(|f| basename(&f));
        let mut mime = "text/plain".to_string();
        if let Some((t, sub, ps)) = first("content-type").and_then(content_type) {
            mime = format!("{t}/{sub}");
            if let Some((_, cs)) = ps.iter().find(|(n, _)| n == "charset") {
                self.part_charset = cs.to_lowercase();
            }
        }
        if mime == "application/octet-stream" || filename.is_some() {
            self.part = Part::File { size: 0 };
            out.push(Event::File { field: self.part_name.clone(), filename: filename.unwrap_or_default(), mime });
        } else {
            self.part = Part::Field { bytes: Vec::new(), truncated: false };
        }
    }
}

/// `HeaderParser.push`: from `pos`, returns where the part body starts. State 4 is done.
fn header_push(h: &mut Headers, chunk: &[u8], mut pos: usize) -> Result<usize, &'static str> {
    const BAD: &str = "Malformed part header";
    let end = chunk.len();
    let mut start = pos;
    while pos < end {
        if h.state == 0 {
            let mut done = false;
            while pos < end {
                if h.bytes == MAX_HEADER_SIZE {
                    return Err(BAD);
                }
                h.bytes += 1;
                let c = chunk[pos];
                if !token(c) {
                    if c != b':' {
                        return Err(BAD);
                    }
                    h.name.extend_from_slice(&chunk[start..pos]);
                    if h.name.is_empty() {
                        return Err(BAD);
                    }
                    pos += 1;
                    done = true;
                    h.state = 1;
                    break;
                }
                pos += 1;
            }
            if !done {
                h.name.extend_from_slice(&chunk[start..pos]);
                break;
            }
        }
        if h.state == 1 {
            let mut done = false;
            while pos < end {
                if h.bytes == MAX_HEADER_SIZE {
                    return Err(BAD);
                }
                h.bytes += 1;
                if !matches!(chunk[pos], b' ' | b'\t') {
                    start = pos;
                    done = true;
                    h.state = 2;
                    break;
                }
                pos += 1;
            }
            if !done {
                break;
            }
        }
        match h.crlf {
            0 => {
                while pos < end {
                    if h.bytes == MAX_HEADER_SIZE {
                        return Err(BAD);
                    }
                    h.bytes += 1;
                    let c = chunk[pos];
                    if !field_vchar(c) {
                        if c != b'\r' {
                            return Err(BAD);
                        }
                        h.crlf += 1;
                        break;
                    }
                    pos += 1;
                }
                h.value.extend_from_slice(&chunk[start..pos.min(end)]);
                pos += 1;
            }
            1 => {
                if h.bytes == MAX_HEADER_SIZE {
                    return Err(BAD);
                }
                h.bytes += 1;
                if chunk[pos] != b'\n' {
                    return Err(BAD);
                }
                pos += 1;
                h.crlf += 1;
            }
            2 => {
                if h.bytes == MAX_HEADER_SIZE {
                    return Err(BAD);
                }
                h.bytes += 1;
                let c = chunk[pos];
                if c == b' ' || c == b'\t' {
                    start = pos;
                    h.crlf = 0;
                } else {
                    h.count += 1;
                    if h.count < MAX_HEADER_PAIRS {
                        h.pairs.push((latin1(&h.name).to_lowercase(), latin1(&h.value)));
                    }
                    if c == b'\r' {
                        h.crlf += 1;
                        pos += 1;
                    } else {
                        start = pos;
                        h.crlf = 0;
                        h.state = 0;
                        h.name.clear();
                        h.value.clear();
                    }
                }
            }
            _ => {
                if h.bytes == MAX_HEADER_SIZE {
                    return Err(BAD);
                }
                h.bytes += 1;
                if chunk[pos] != b'\n' {
                    return Err(BAD);
                }
                h.state = 4;
                return Ok(pos + 1);
            }
        }
    }
    Ok(pos.min(end))
}

#[cfg(test)]
mod tests {
    use super::{Event, Parser, content_type, disposition};

    fn run(body: &[u8], chunk: usize) -> (Vec<Event>, Result<(), &'static str>, bool) {
        let mut p = Parser::new("xx", 11);
        let mut out = Vec::new();
        let mut res = Ok(());
        for c in body.chunks(chunk) {
            res = p.push(c, &mut out);
            if res.is_err() {
                break;
            }
        }
        // Coalesce file data so different chunkings compare equal.
        let mut merged: Vec<Event> = Vec::new();
        for e in out {
            match (merged.last_mut(), e) {
                (Some(Event::Data(a, ha)), Event::Data(b, hb)) => {
                    a.extend(b);
                    *ha |= hb;
                }
                (_, e) => merged.push(e),
            }
        }
        (merged, res, p.complete)
    }

    #[test]
    fn parses_the_same_in_any_chunking() {
        let body = b"preamble\r\n--xx\r\nContent-Disposition: form-data; name=\"width\"\r\n\r\n40\r\n--xx\r\nContent-Disposition: form-data; name=\"file\"; filename=\"C:\\\\dir\\\\a b.png\"\r\nContent-Type: image/PNG\r\n\r\n\r\n--x-\r\r\n--xx--\r\nignored";
        let one = run(body, body.len());
        assert_eq!(one.0, vec![
            Event::Field(Some("width".into()), "40".into(), false),
            Event::File { field: Some("file".into()), filename: "a b.png".into(), mime: "image/png".into() },
            Event::Data(b"\r\n--x-\r".to_vec(), false),
            Event::FileEnd,
        ]);
        assert!(one.2);
        for n in 1..8 {
            assert_eq!(run(body, n).0, one.0, "chunk {n}");
        }
    }

    #[test]
    fn stops_at_the_size_limit_and_flags_bad_headers() {
        let body = b"--xx\r\nContent-Disposition: form-data; name=\"file\"; filename=\"f\"\r\n\r\n0123456789ABCDEF\r\n--xx--";
        let (events, _, _) = run(body, 5);
        assert_eq!(events[1], Event::Data(b"0123456789A".to_vec(), true));
        assert_eq!(run(b"--xx\r\nBad Header: x\r\n\r\n", 64).1, Err("Malformed part header"));
        // A body that ends right on the closing delimiter still completes.
        assert!(run(b"--xx\r\nContent-Disposition: form-data; name=\"a\"\r\n\r\nv\r\n--xx--", 64).2);
    }

    #[test]
    fn reads_params_as_busboy_does() {
        let d = |s: &str| disposition(s.as_bytes());
        assert_eq!(d("form-data; name=a; filename*=UTF-8''bl%C3%A5.png").unwrap().1[1].1, "blå.png");
        // Raw UTF-8 in a plain filename reads one character per byte, as multer leaves busboy to.
        assert_eq!(d("form-data; filename=\"bl\u{e5}\"").unwrap().1[0].1, "bl\u{c3}\u{a5}");
        assert_eq!(d("form-data; name=\"a\\\"b\"").unwrap().1[0].1, "a\"b");
        assert!(d("form-data; name").is_none());
        assert_eq!(content_type("Multipart/Form-Data; Boundary=\"a b\"").unwrap(), ("multipart".into(), "form-data".into(), vec![("boundary".into(), "a b".into())]));
        assert!(content_type("multipart").is_none());
    }
}
