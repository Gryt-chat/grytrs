//! `JSON.parse` and `JSON.stringify` as V8 runs them, over JS values: UTF-16 strings (lone
//! surrogates and all), doubles, and objects in JS property order. No recursion, at any depth.

pub type JsStr = Vec<u16>;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Num(f64),
    Str(JsStr),
    Arr(Vec<Value>),
    Obj(Obj),
}

/// Integer-like keys first and ascending, then the rest in insertion order, as V8 keeps them.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Obj(pub Vec<(JsStr, Value)>);

fn index_of(key: &[u16]) -> Option<u32> {
    if key.is_empty() || key.len() > 10 || (key[0] == u16::from(b'0') && key.len() > 1) {
        return None;
    }
    let mut n: u64 = 0;
    for &u in key {
        if !(u16::from(b'0')..=u16::from(b'9')).contains(&u) {
            return None;
        }
        n = n * 10 + u64::from(u - u16::from(b'0'));
    }
    (n < u64::from(u32::MAX)).then_some(n as u32)
}

impl Obj {
    pub fn get(&self, key: &str) -> Option<&Value> {
        let k: JsStr = key.encode_utf16().collect();
        self.0.iter().find(|(n, _)| *n == k).map(|(_, v)| v)
    }

    /// `obj[key] = value`: an existing key keeps its place.
    pub fn set(&mut self, key: JsStr, value: Value) {
        if let Some(slot) = self.0.iter_mut().find(|(n, _)| *n == key) {
            slot.1 = value;
            return;
        }
        let pos = match index_of(&key) {
            Some(i) => self.0.iter().position(|(n, _)| index_of(n).is_none_or(|j| j > i)).unwrap_or(self.0.len()),
            None => self.0.len(),
        };
        self.0.insert(pos, (key, value));
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl Drop for Value {
    fn drop(&mut self) {
        fn take(v: &mut Value, stack: &mut Vec<Value>) {
            match v {
                Value::Arr(a) => stack.append(a),
                Value::Obj(o) => stack.extend(o.0.drain(..).map(|(_, v)| v)),
                _ => {}
            }
        }
        let mut stack = Vec::new();
        take(self, &mut stack);
        while let Some(mut v) = stack.pop() {
            take(&mut v, &mut stack);
        }
    }
}

/// The object inside, taken out (Value's Drop rules out moving it).
pub fn into_obj(mut v: Value) -> Option<Obj> {
    match &mut v {
        Value::Obj(o) => Some(std::mem::take(o)),
        _ => None,
    }
}

pub fn u(text: &str) -> JsStr {
    text.encode_utf16().collect()
}

pub fn s(text: &str) -> Value {
    Value::Str(u(text))
}

enum Open {
    Arr(Vec<Value>),
    Obj(Obj, Option<JsStr>),
}

struct Parser<'a> {
    src: &'a [u16],
    i: usize,
}

impl Parser<'_> {
    fn ws(&mut self) {
        while self.src.get(self.i).is_some_and(|&c| matches!(c, 0x20 | 0x09 | 0x0a | 0x0d)) {
            self.i += 1;
        }
    }

    fn peek(&self) -> Option<u16> {
        self.src.get(self.i).copied()
    }

    fn eat(&mut self, c: u8) -> bool {
        if self.peek() == Some(u16::from(c)) {
            self.i += 1;
            true
        } else {
            false
        }
    }

    fn literal(&mut self, word: &str) -> Option<()> {
        for b in word.bytes() {
            self.eat(b).then_some(())?;
        }
        Some(())
    }

    fn string(&mut self) -> Option<JsStr> {
        self.eat(b'"').then_some(())?;
        let mut out = Vec::new();
        loop {
            let c = self.peek()?;
            self.i += 1;
            match c {
                0x22 => return Some(out),
                0x5c => {
                    let e = self.peek()?;
                    self.i += 1;
                    out.push(match e {
                        0x22 | 0x5c | 0x2f => e,
                        0x62 => 0x08,
                        0x66 => 0x0c,
                        0x6e => 0x0a,
                        0x72 => 0x0d,
                        0x74 => 0x09,
                        0x75 => {
                            let hex = self.src.get(self.i..self.i + 4)?;
                            self.i += 4;
                            let text = String::from_utf16(hex).ok()?;
                            text.bytes().all(|b| b.is_ascii_hexdigit()).then_some(())?;
                            u16::from_str_radix(&text, 16).ok()?
                        }
                        _ => return None,
                    });
                }
                c if c < 0x20 => return None,
                c => out.push(c),
            }
        }
    }

    fn number(&mut self) -> Option<f64> {
        let start = self.i;
        let digit = |c: Option<u16>| c.is_some_and(|c| (0x30..=0x39).contains(&c));
        self.eat(b'-');
        if !self.eat(b'0') {
            digit(self.peek()).then_some(())?;
            while digit(self.peek()) {
                self.i += 1;
            }
        }
        if self.eat(b'.') {
            digit(self.peek()).then_some(())?;
            while digit(self.peek()) {
                self.i += 1;
            }
        }
        if self.eat(b'e') || self.eat(b'E') {
            let _ = self.eat(b'+') || self.eat(b'-');
            digit(self.peek()).then_some(())?;
            while digit(self.peek()) {
                self.i += 1;
            }
        }
        String::from_utf16(&self.src[start..self.i]).ok()?.parse().ok()
    }

    /// A scalar, or None with `open` pushed for a container.
    fn value(&mut self, stack: &mut Vec<Open>) -> Option<Option<Value>> {
        self.ws();
        Some(Some(match self.peek()? {
            0x7b => {
                self.i += 1;
                stack.push(Open::Obj(Obj::default(), None));
                return Some(None);
            }
            0x5b => {
                self.i += 1;
                stack.push(Open::Arr(Vec::new()));
                return Some(None);
            }
            0x22 => Value::Str(self.string()?),
            0x74 => self.literal("true").map(|_| Value::Bool(true))?,
            0x66 => self.literal("false").map(|_| Value::Bool(false))?,
            0x6e => self.literal("null").map(|_| Value::Null)?,
            _ => Value::Num(self.number()?),
        }))
    }
}

/// `JSON.parse(text)`, or None where it throws.
pub fn parse(text: &[u16]) -> Option<Value> {
    let mut p = Parser { src: text, i: 0 };
    let mut stack: Vec<Open> = Vec::new();
    let mut done = p.value(&mut stack)?;
    loop {
        let Some(v) = done.take() else {
            // Just opened: empty, or its first member.
            p.ws();
            let arr = matches!(stack.last()?, Open::Arr(_));
            done = if p.eat(if arr { b']' } else { b'}' }) { Some(close(&mut stack)) } else { member(&mut p, &mut stack, arr)? };
            continue;
        };
        match stack.last_mut() {
            None => {
                p.ws();
                return (p.i == text.len()).then_some(v);
            }
            Some(Open::Arr(a)) => a.push(v),
            Some(Open::Obj(o, key)) => o.set(key.take()?, v),
        }
        p.ws();
        let arr = matches!(stack.last()?, Open::Arr(_));
        done = if p.eat(b',') {
            member(&mut p, &mut stack, arr)?
        } else if p.eat(if arr { b']' } else { b'}' }) {
            Some(close(&mut stack))
        } else {
            return None;
        };
    }
}

fn member(p: &mut Parser, stack: &mut Vec<Open>, arr: bool) -> Option<Option<Value>> {
    if !arr {
        p.ws();
        let k = p.string()?;
        p.ws();
        p.eat(b':').then_some(())?;
        if let Some(Open::Obj(_, key)) = stack.last_mut() {
            *key = Some(k);
        }
    }
    p.value(stack)
}

fn close(stack: &mut Vec<Open>) -> Value {
    match stack.pop() {
        Some(Open::Arr(a)) => Value::Arr(a),
        Some(Open::Obj(o, _)) => Value::Obj(o),
        None => Value::Null,
    }
}

/// `Number.prototype.toString()`.
pub fn number(x: f64) -> String {
    if x.is_nan() {
        return "NaN".into();
    }
    if x == 0.0 {
        return "0".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "Infinity" } else { "-Infinity" }.into();
    }
    let sci = format!("{:e}", x.abs());
    let (mantissa, exp) = sci.split_once('e').unwrap_or((&sci, "0"));
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let (k, n) = (digits.len() as i32, exp.parse::<i32>().unwrap_or(0) + 1);
    let body = if k <= n && n <= 21 {
        format!("{digits}{}", "0".repeat((n - k) as usize))
    } else if 0 < n && n <= 21 {
        format!("{}.{}", &digits[..n as usize], &digits[n as usize..])
    } else if -6 < n && n <= 0 {
        format!("0.{}{digits}", "0".repeat(-n as usize))
    } else {
        let sign = if n - 1 < 0 { '-' } else { '+' };
        let rest = if k == 1 { String::new() } else { format!(".{}", &digits[1..]) };
        format!("{}{rest}e{sign}{}", &digits[..1], (n - 1).abs())
    };
    if x < 0.0 { format!("-{body}") } else { body }
}

fn quote(out: &mut String, units: &[u16]) {
    out.push('"');
    for c in char::decode_utf16(units.iter().copied()) {
        match c {
            Ok('"') => out.push_str("\\\""),
            Ok('\\') => out.push_str("\\\\"),
            Ok('\u{8}') => out.push_str("\\b"),
            Ok('\u{c}') => out.push_str("\\f"),
            Ok('\n') => out.push_str("\\n"),
            Ok('\r') => out.push_str("\\r"),
            Ok('\t') => out.push_str("\\t"),
            Ok(c) if c < ' ' => out.push_str(&format!("\\u{:04x}", c as u32)),
            Ok(c) => out.push(c),
            Err(e) => out.push_str(&format!("\\u{:04x}", e.unpaired_surrogate())),
        }
    }
    out.push('"');
}

/// `JSON.stringify(v)`, or None once it passes `max` UTF-16 units.
pub fn stringify_max(v: &Value, max: usize) -> Option<String> {
    enum Step<'a> {
        Val(&'a Value),
        Key(&'a [u16]),
        Lit(&'static str),
    }
    let (mut out, mut units) = (String::new(), 0);
    let mut todo = vec![Step::Val(v)];
    while let Some(step) = todo.pop() {
        let from = out.len();
        match step {
            Step::Lit(l) => out.push_str(l),
            Step::Key(k) => {
                quote(&mut out, k);
                out.push(':');
            }
            Step::Val(Value::Null) => out.push_str("null"),
            Step::Val(Value::Bool(b)) => out.push_str(if *b { "true" } else { "false" }),
            Step::Val(Value::Num(n)) => out.push_str(&if n.is_finite() { number(*n) } else { "null".into() }),
            Step::Val(Value::Str(s)) => quote(&mut out, s),
            Step::Val(Value::Arr(a)) => {
                out.push('[');
                todo.push(Step::Lit("]"));
                for (i, e) in a.iter().enumerate().rev() {
                    todo.push(Step::Val(e));
                    if i > 0 {
                        todo.push(Step::Lit(","));
                    }
                }
            }
            Step::Val(Value::Obj(o)) => {
                out.push('{');
                todo.push(Step::Lit("}"));
                for (i, (k, e)) in o.0.iter().enumerate().rev() {
                    todo.push(Step::Val(e));
                    todo.push(Step::Key(k));
                    if i > 0 {
                        todo.push(Step::Lit(","));
                    }
                }
            }
        }
        units += out[from..].encode_utf16().count();
        if units > max {
            return None;
        }
    }
    Some(out)
}

pub fn stringify(v: &Value) -> String {
    stringify_max(v, usize::MAX).unwrap_or_default()
}

/// `JSON.stringify(v, null, indent)`.
pub fn stringify_pretty(v: &Value, indent: usize) -> String {
    enum Step<'a> {
        Val(&'a Value, usize),
        Key(&'a [u16]),
        Lit(&'static str),
        Line(usize),
    }
    let mut out = String::new();
    let mut todo = vec![Step::Val(v, 0)];
    while let Some(step) = todo.pop() {
        match step {
            Step::Lit(l) => out.push_str(l),
            Step::Line(depth) => {
                out.push('\n');
                out.push_str(&" ".repeat(indent * depth));
            }
            Step::Key(k) => {
                quote(&mut out, k);
                out.push_str(": ");
            }
            Step::Val(Value::Null, _) => out.push_str("null"),
            Step::Val(Value::Bool(b), _) => out.push_str(if *b { "true" } else { "false" }),
            Step::Val(Value::Num(n), _) => out.push_str(&if n.is_finite() { number(*n) } else { "null".into() }),
            Step::Val(Value::Str(s), _) => quote(&mut out, s),
            Step::Val(Value::Arr(a), _) if a.is_empty() => out.push_str("[]"),
            Step::Val(Value::Obj(o), _) if o.is_empty() => out.push_str("{}"),
            Step::Val(Value::Arr(a), d) => {
                out.push('[');
                todo.push(Step::Lit("]"));
                todo.push(Step::Line(d));
                for (i, e) in a.iter().enumerate().rev() {
                    todo.push(Step::Val(e, d + 1));
                    todo.push(Step::Line(d + 1));
                    if i > 0 {
                        todo.push(Step::Lit(","));
                    }
                }
            }
            Step::Val(Value::Obj(o), d) => {
                out.push('{');
                todo.push(Step::Lit("}"));
                todo.push(Step::Line(d));
                for (i, (k, e)) in o.0.iter().enumerate().rev() {
                    todo.push(Step::Val(e, d + 1));
                    todo.push(Step::Key(k));
                    todo.push(Step::Line(d + 1));
                    if i > 0 {
                        todo.push(Step::Lit(","));
                    }
                }
            }
        }
    }
    out
}

/// `StringToNumber`: what `Number(text)` gives, NaN included.
pub fn to_number(text: &[u16]) -> f64 {
    let t = trim(text);
    let Ok(t) = String::from_utf16(t) else { return f64::NAN };
    if t.is_empty() {
        return 0.0;
    }
    for (prefix, radix) in [("0x", 16), ("0X", 16), ("0o", 8), ("0O", 8), ("0b", 2), ("0B", 2)] {
        if let Some(d) = t.strip_prefix(prefix) {
            if d.is_empty() || !d.chars().all(|c| c.is_digit(radix)) {
                return f64::NAN;
            }
            // shortcut: past 128 bits the digits are summed in floats, which can round differently.
            return u128::from_str_radix(d, radix).map_or_else(|_| d.chars().fold(0.0, |a, c| a * f64::from(radix) + f64::from(c.to_digit(radix).unwrap_or(0))), |n| n as f64);
        }
    }
    let unsigned = t.strip_prefix(['+', '-']).unwrap_or(&t);
    if unsigned == "Infinity" {
        return if t.starts_with('-') { f64::NEG_INFINITY } else { f64::INFINITY };
    }
    let (mantissa, exp) = match unsigned.find(['e', 'E']) {
        Some(i) => (&unsigned[..i], Some(&unsigned[i + 1..])),
        None => (unsigned, None),
    };
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let mantissa_ok = match mantissa.split_once('.') {
        Some((a, b)) => (digits(a) || a.is_empty()) && (digits(b) || b.is_empty()) && !(a.is_empty() && b.is_empty()),
        None => digits(mantissa),
    };
    let exp_ok = exp.is_none_or(|e| digits(e.strip_prefix(['+', '-']).unwrap_or(e)));
    if !mantissa_ok || !exp_ok {
        return f64::NAN;
    }
    t.parse().unwrap_or(f64::NAN)
}

/// JS's WhiteSpace and LineTerminator, which `trim` and `Number` both strip.
pub fn is_space(u: u16) -> bool {
    matches!(u, 0x09..=0x0d | 0x20 | 0xa0 | 0x1680 | 0x2000..=0x200a | 0x2028 | 0x2029 | 0x202f | 0x205f | 0x3000 | 0xfeff)
}

pub fn trim(s: &[u16]) -> &[u16] {
    let start = s.iter().position(|&u| !is_space(u)).unwrap_or(s.len());
    let end = s.iter().rposition(|&u| !is_space(u)).map_or(start, |i| i + 1);
    &s[start..end]
}

/// `toLowerCase`, leaving lone surrogates where they are.
pub fn lower(s: &[u16]) -> JsStr {
    let mut out = Vec::with_capacity(s.len());
    let mut run = String::new();
    for c in char::decode_utf16(s.iter().copied()) {
        match c {
            Ok(c) => run.push(c),
            Err(e) => {
                out.extend(run.to_lowercase().encode_utf16());
                run.clear();
                out.push(e.unpaired_surrogate());
            }
        }
    }
    out.extend(run.to_lowercase().encode_utf16());
    out
}

/// What node:sqlite and a log line make of a JS string: lone surrogates become U+FFFD.
pub fn utf8(s: &[u16]) -> String {
    String::from_utf16_lossy(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u(t: &str) -> JsStr {
        t.encode_utf16().collect()
    }

    fn round(t: &str) -> Option<String> {
        parse(&u(t)).map(|v| stringify(&v))
    }

    #[test]
    fn pretty_prints_like_stringify_with_two_spaces() {
        let v = parse(&u(r#"{"a":[1,{"b":null}],"c":[],"d":{},"e":"x\ud800"}"#)).unwrap();
        assert_eq!(stringify_pretty(&v, 2), "{\n  \"a\": [\n    1,\n    {\n      \"b\": null\n    }\n  ],\n  \"c\": [],\n  \"d\": {},\n  \"e\": \"x\\ud800\"\n}");
    }

    #[test]
    fn parses_and_writes_like_v8() {
        assert_eq!(round(r#" {"b":1,"a":[1.0,-0,1e400,"\ud800x"],"2":true,"10":null,"1":{}} "#).as_deref(), Some(r#"{"1":{},"2":true,"10":null,"b":1,"a":[1,0,null,"\ud800x"]}"#));
        assert_eq!(round(r#"{"a":1,"b":2,"a":3}"#).as_deref(), Some(r#"{"a":3,"b":2}"#));
        assert_eq!(round(r#""\u0001\u001f\"\\/""#).as_deref(), Some(r#""\u0001\u001f\"\\/""#));
        for bad in ["", "[1,]", "{\"a\":1,}", "01", "1.", ".5", "+1", "[1] x", "\u{feff}{}", "\"\t\"", "nul", "{\"a\" 1}", "[", "\"\\x\""] {
            assert_eq!(round(bad), None, "{bad:?}");
        }
        let deep = format!("{}{}", "[".repeat(200_000), "]".repeat(200_000));
        assert!(parse(&u(&deep)).is_some());
    }

    #[test]
    fn numbers_print_like_js() {
        let cases = [(1e21, "1e+21"), (1e20, "100000000000000000000"), (0.1, "0.1"), (1e-7, "1e-7"), (1.5e-6, "0.0000015"), (-12.34, "-12.34"), (123e-20, "1.23e-18"), (5e-324, "5e-324"), (2f64.powi(60), "1152921504606847000")];
        for (x, want) in cases {
            assert_eq!(number(x), want);
        }
        let nums = [(" 12 ", 12.0), ("", 0.0), ("0x1F", 31.0), ("1e3", 1000.0), (".5", 0.5), ("5.", 5.0), ("-Infinity", f64::NEG_INFINITY), ("\u{a0}7\u{2028}", 7.0)];
        for (t, want) in nums {
            assert_eq!(to_number(&u(t)), want, "{t:?}");
        }
        for t in ["1_0", "inf", "NaN", "-0x1", "1e", "e1", ".", "0x", "12px", "infinity"] {
            assert!(to_number(&u(t)).is_nan(), "{t:?}");
        }
    }
}
