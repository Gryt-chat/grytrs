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

/// Length of the longest StrDecimalLiteral at the start of `s`, sign and `Infinity` included.
fn decimal_prefix(s: &str) -> usize {
    let b = s.as_bytes();
    let start = usize::from(matches!(b.first(), Some(b'+' | b'-')));
    if s[start..].starts_with("Infinity") {
        return start + 8;
    }
    let digits = |mut j: usize| {
        while b.get(j).is_some_and(u8::is_ascii_digit) {
            j += 1;
        }
        j
    };
    let int_end = digits(start);
    let mut end = int_end;
    if b.get(end) == Some(&b'.') {
        end = digits(end + 1);
    }
    if int_end == start && end <= start + 1 {
        return 0;
    }
    if matches!(b.get(end), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(b.get(end + 1), Some(b'+' | b'-')));
        let exp_end = digits(end + 1 + sign);
        if exp_end > end + 1 + sign {
            end = exp_end;
        }
    }
    end
}

fn decimal(s: &str) -> f64 {
    match s.trim_start_matches(['+', '-']) {
        "Infinity" if s.starts_with('-') => f64::NEG_INFINITY,
        "Infinity" => f64::INFINITY,
        _ => s.parse().unwrap_or(f64::NAN),
    }
}

/// `Number(s)` for a string: decimal, `Infinity`, or unsigned `0x`/`0o`/`0b`.
pub fn number(s: &str) -> f64 {
    let t = trim(s);
    if t.is_empty() {
        return 0.0;
    }
    let radix = match t.get(..2) {
        Some("0x" | "0X") => 16,
        Some("0o" | "0O") => 8,
        Some("0b" | "0B") => 2,
        _ => return if decimal_prefix(t) == t.len() { decimal(t) } else { f64::NAN },
    };
    let digits = &t[2..];
    if digits.is_empty() || !digits.chars().all(|c| c.is_digit(radix)) {
        return f64::NAN;
    }
    digits.chars().fold(0.0, |n, c| n * f64::from(radix) + f64::from(c.to_digit(radix).unwrap()))
}

/// `parseFloat(s)`.
pub fn parse_float(s: &str) -> f64 {
    let t = s.trim_start_matches(|c: char| (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}');
    match decimal_prefix(t) {
        0 => f64::NAN,
        n => decimal(&t[..n]),
    }
}

/// `Math.round`: halves go up, below zero too.
pub fn round(x: f64) -> f64 {
    let r = x.floor();
    if x - r >= 0.5 { r + 1.0 } else { r }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_read_like_js() {
        let n = ["0x10", "0b11", "0o7", " 1e2 ", ".5", "5.", "+5", ""].map(number);
        assert_eq!(n, [16.0, 3.0, 7.0, 100.0, 0.5, 5.0, 5.0, 0.0]);
        assert!(["-0x10", "1e", "1_0", "inf", ".", "0x"].map(number).iter().all(|v| v.is_nan()));
        assert_eq!(number("-Infinity"), f64::NEG_INFINITY);
        let f = ["  7", "8abc", "3e", "2e+1x", "6.7.8", "Infinityx", "-.5", "5."].map(parse_float);
        assert_eq!(f, [7.0, 8.0, 3.0, 20.0, 6.7, f64::INFINITY, -0.5, 5.0]);
        assert!(["x1", ".e1", "", "-"].map(parse_float).iter().all(|v| v.is_nan()));
        assert_eq!([2.5, -2.5, 0.49999999999999994, 1.49999].map(round), [3.0, -2.0, 0.0, 1.0]);
    }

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
