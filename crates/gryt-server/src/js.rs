//! The bits of JavaScript semantics the TS server's input handling leans on.

use serde_json::Value;

pub fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0),
        Some(Value::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

/// `String.prototype.trim`: Rust's whitespace has U+0085 and lacks U+FEFF.
pub fn trim(s: &str) -> &str {
    s.trim_matches(|c: char| (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}')
}

/// `\s` in a JS regex.
pub fn is_space(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}')
        || ('\u{2000}'..='\u{200a}').contains(&c)
}

/// `.length`, which counts UTF-16 code units.
pub fn len(s: &str) -> usize {
    s.encode_utf16().count()
}

/// `.slice(0, n)` in UTF-16 units. Stops short of a pair it would split, which JS keeps half of.
pub fn slice(s: &str, n: usize) -> &str {
    let mut units = 0;
    for (i, c) in s.char_indices() {
        units += c.len_utf16();
        if units > n {
            return &s[..i];
        }
    }
    s
}

/// `String(v)` for what JSON can hold. shortcut: numbers print Rust's way, which differs past 1e21.
pub fn string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.as_f64().filter(|f| f.fract() == 0.0 && f.abs() < 1e21).map(|f| format!("{:.0}", f + 0.0)).unwrap_or_else(|| n.to_string()),
        Value::Array(a) => a.iter().map(|e| if e.is_null() { String::new() } else { string(e) }).collect::<Vec<_>>().join(","),
        Value::Object(_) => "[object Object]".into(),
    }
}

/// `parseInt(s, 10)`, or None where it gives NaN.
pub fn parse_int(s: &str) -> Option<i64> {
    let t = trim(s);
    let (sign, digits) = match t.as_bytes().first() {
        Some(b'-') => (-1, &t[1..]),
        Some(b'+') => (1, &t[1..]),
        _ => (1, t),
    };
    let end = digits.find(|c: char| !c.is_ascii_digit()).unwrap_or(digits.len());
    digits[..end].parse::<i64>().ok().map(|n| sign * n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trim_and_length_count_like_js() {
        assert_eq!(trim("\u{feff} a \u{3000}"), "a");
        assert_eq!(trim("\u{85}a"), "\u{85}a");
        assert_eq!(len("😀a"), 3);
        assert_eq!([" 3d", "-2", "x", ""].map(parse_int), [Some(3), Some(-2), None, None]);
        assert_eq!((slice("😀ab", 1), slice("😀ab", 3), slice("ab", 9)), ("", "😀a", "ab"));
        let v: Value = serde_json::from_str(r#"[5, 1.5, true, null, [1, null, "x"], {}, -0]"#).unwrap();
        let got: Vec<String> = v.as_array().unwrap().iter().map(string).collect();
        assert_eq!(got, ["5", "1.5", "true", "null", "1,,x", "[object Object]", "0"]);
    }
}
