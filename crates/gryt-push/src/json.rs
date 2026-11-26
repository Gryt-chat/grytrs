//! `readJson`'s `JSON.parse`, for the top-level fields the relay reads. serde_json's own parse
//! stops at 128 levels and refuses lone surrogates, where JSON.parse takes both.

use std::collections::HashMap;

#[derive(Debug, PartialEq)]
pub enum J {
    Str(String),
    True,
    /// Anything else: a number, false, null, an array or an object.
    Other,
}

const WS: [u8; 4] = *b" \t\n\r";

/// The body's top-level members, or None where TS answers `bad_json`. Later keys win, as in JS.
pub fn object(raw: &[u8]) -> Option<HashMap<String, J>> {
    let lossy = String::from_utf8_lossy(raw);
    let text: &str = if lossy.is_empty() { "{}" } else { &lossy };
    // Iterative and strict, so this is the grammar check; the walk below trusts it.
    serde_json::from_str::<serde::de::IgnoredAny>(text).ok()?;
    let b = text.as_bytes();
    let mut i = skip_ws(b, 0);
    if b.get(i) != Some(&b'{') {
        return None;
    }
    let mut out = HashMap::new();
    i = skip_ws(b, i + 1);
    if b.get(i) == Some(&b'}') {
        return Some(out);
    }
    loop {
        let (key, next) = string(text, i)?;
        i = skip_ws(b, skip_ws(b, next) + 1);
        let value = match b.get(i)? {
            b'"' => {
                let (s, next) = string(text, i)?;
                i = next;
                J::Str(s)
            }
            b't' => {
                i += 4;
                J::True
            }
            _ => {
                i = skip_value(b, i);
                J::Other
            }
        };
        out.insert(key, value);
        i = skip_ws(b, i);
        match b.get(i)? {
            b',' => i = skip_ws(b, i + 1),
            _ => return Some(out),
        }
    }
}

fn skip_ws(b: &[u8], mut i: usize) -> usize {
    while b.get(i).is_some_and(|c| WS.contains(c)) {
        i += 1;
    }
    i
}

/// The string starting at `i`, decoded, and the index after it. A lone surrogate becomes U+FFFD,
/// which matches no shape the relay checks, as the JS string wouldn't.
fn string(text: &str, i: usize) -> Option<(String, usize)> {
    let b = text.as_bytes();
    let mut j = i + 1;
    while *b.get(j)? != b'"' {
        j += if b[j] == b'\\' { 2 } else { 1 };
    }
    let s = serde_json::from_str::<String>(&text[i..=j]).unwrap_or_else(|_| "\u{fffd}".into());
    Some((s, j + 1))
}

/// Past a number, literal, array or object, counting brackets outside strings.
fn skip_value(b: &[u8], mut i: usize) -> usize {
    let mut depth = 0usize;
    while let Some(&c) = b.get(i) {
        match c {
            b'"' => {
                i += 1;
                while b.get(i).is_some_and(|&c| c != b'"') {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
            }
            b'[' | b'{' => depth += 1,
            b']' | b'}' if depth == 0 => return i,
            b']' | b'}' => {
                depth -= 1;
                if depth == 0 {
                    return i + 1;
                }
            }
            b',' if depth == 0 => return i,
            c if depth == 0 && WS.contains(&c) => return i,
            _ => {}
        }
        i += 1;
    }
    i
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_json_parse_reads() {
        let o = object(br#" {"a":"x","b":true,"c":[1,{"d":"]"}],"a":"y","e":null,"f":-1.5e999} "#).unwrap();
        assert_eq!((&o["a"], &o["b"], &o["c"], &o["f"]), (&J::Str("y".into()), &J::True, &J::Other, &J::Other));
        assert_eq!(object(b"").unwrap().len(), 0);
        let deep = format!(r#"{{"x":{}{}, "k":"v"}}"#, "[".repeat(3000), "]".repeat(3000));
        assert_eq!(object(deep.as_bytes()).unwrap()["k"], J::Str("v".into()));
        assert_eq!(object(br#"{"t":"\ud800x","t":"\\"}"#).unwrap()["t"], J::Str("\\".into()));
        assert_eq!(object(br#"{"t":"\ud800x"}"#).unwrap()["t"], J::Str("\u{fffd}".into()));
        for bad in [&b"null"[..], b"[]", b"\"s\"", b"{", b"{\"a\":1,}", b"\xef\xbb\xbf{}", b" ", b"{'a':1}", b"{\"a\":01}"] {
            assert!(object(bad).is_none(), "{}", String::from_utf8_lossy(bad));
        }
    }
}
