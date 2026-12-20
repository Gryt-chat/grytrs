use crate::http::HttpError;
use crate::json::{self, JsStr, Obj, Value};

pub struct Limits {
    pub max_message_chars: usize,
    pub max_log_lines: usize,
    pub max_log_line_chars: usize,
    pub max_extra_chars: usize,
}

pub struct Report {
    pub payload: Value,
}

impl Report {
    pub fn field(&self, path: &[&str]) -> Option<String> {
        let mut v = &self.payload;
        for k in path {
            let Value::Obj(o) = v else { return None };
            v = o.get(k)?;
        }
        match v {
            Value::Str(s) => Some(json::utf8(s)),
            _ => None,
        }
    }
}

fn object(v: Option<&Value>) -> Option<&Obj> {
    match v {
        Some(Value::Obj(o)) => Some(o),
        _ => None,
    }
}

const ELLIPSIS: u16 = 0x2026;

fn str_of(v: Option<&Value>, max: usize) -> Option<JsStr> {
    let text: JsStr = match v? {
        Value::Str(s) => s.clone(),
        Value::Num(n) => json::number(*n).encode_utf16().collect(),
        Value::Bool(b) => if *b { "true" } else { "false" }.encode_utf16().collect(),
        _ => return None,
    };
    let t = json::trim(&text);
    if t.is_empty() {
        return None;
    }
    Some(if t.len() > max { t[..max].iter().copied().chain([ELLIPSIS]).collect() } else { t.to_vec() })
}

fn str(v: Option<&Value>, max: usize) -> Value {
    str_of(v, max).map_or(Value::Null, Value::Str)
}

fn num(v: Option<&Value>) -> Value {
    let n = match v {
        Some(Value::Str(s)) => json::to_number(s),
        Some(Value::Num(n)) => *n,
        _ => return Value::Null,
    };
    if !n.is_finite() {
        return Value::Null;
    }
    let x = n * 100.0;
    let f = x.floor();
    Value::Num((if x - f >= 0.5 { f + 1.0 } else { f }) / 100.0)
}

fn bool(v: Option<&Value>) -> Value {
    match v {
        Some(Value::Bool(b)) => Value::Bool(*b),
        Some(Value::Str(s)) if *s == json::u("true") => Value::Bool(true),
        Some(Value::Str(s)) if *s == json::u("false") => Value::Bool(false),
        _ => Value::Null,
    }
}

pub fn clean(s: &[u16]) -> JsStr {
    s.iter().copied().filter(|&u| !matches!(u, 0x00..=0x08 | 0x0b | 0x0c | 0x0e..=0x1f | 0x7f)).collect()
}

fn section<'a>(raw: &'a Obj, key: &str) -> Option<&'a Obj> {
    object(raw.get(key))
}

fn permissions(raw: Option<&Value>) -> Value {
    let Some(raw) = object(raw) else { return Value::Null };
    let mut out = Obj::default();
    for (key, value) in raw.0.iter().take(12) {
        let (Some(name), Some(state)) = (str_of(Some(&Value::Str(key.clone())), 40), str_of(Some(value), 40)) else { continue };
        if name != json::u("__proto__") {
            out.set(name, Value::Str(state));
        }
    }
    if out.is_empty() { Value::Null } else { Value::Obj(out) }
}

fn extras(raw: Option<&Value>, max: usize) -> Value {
    let Some(v @ Value::Obj(_)) = raw else { return Value::Null };
    if max == 0 {
        return Value::Null;
    }
    let Some(text) = json::stringify_max(v, max) else { return Value::Null };
    json::parse(&text.encode_utf16().collect::<Vec<_>>()).unwrap_or(Value::Null)
}

fn obj(fields: Vec<(&str, Value)>) -> Value {
    Value::Obj(Obj(fields.into_iter().map(|(k, v)| (k.encode_utf16().collect(), v)).collect()))
}

pub fn normalise(raw: &Value, app_id: &str, limits: &Limits) -> Result<Report, HttpError> {
    let Value::Obj(raw) = raw else { return Err(HttpError::new(400, "invalid_body", "Body must be a JSON object")) };

    let ty = str_of(raw.get("type"), 20).map(|t| json::lower(&t));
    let ty = match ty.as_deref().map(json::utf8).as_deref() {
        Some(t @ ("bug" | "feedback")) => t.to_string(),
        _ => return Err(HttpError::new(400, "invalid_type", "type must be \"bug\" or \"feedback\"")),
    };
    let Some(message) = str_of(raw.get("message"), limits.max_message_chars) else {
        return Err(HttpError::new(400, "empty_message", "message is required"));
    };

    let empty = Obj::default();
    let app = section(raw, "app").unwrap_or(&empty);
    let device = section(raw, "device").unwrap_or(&empty);
    let runtime = section(raw, "runtime").unwrap_or(&empty);
    let context = section(raw, "context").unwrap_or(&empty);
    let error = section(raw, "error").unwrap_or(&empty);
    let screen = section(device, "screen").unwrap_or(&empty);

    let logs = match raw.get("logs") {
        Some(Value::Arr(lines)) => {
            let from = if limits.max_log_lines == 0 { 0 } else { lines.len().saturating_sub(limits.max_log_lines) };
            lines[from..].iter().filter_map(|l| str_of(Some(l), limits.max_log_line_chars)).map(|l| Value::Str(clean(&l))).collect()
        }
        _ => Vec::new(),
    };

    let platform = match str_of(device.get("platform"), 20) {
        Some(p) => Value::Str(json::lower(&p)),
        None => Value::Null,
    };

    let payload = obj(vec![
        ("type", json::s(&ty)),
        ("title", str(raw.get("title"), 200)),
        ("message", Value::Str(clean(&message))),
        ("contact", str(raw.get("contact"), 200)),
        (
            "app",
            obj(vec![
                ("id", json::s(app_id)),
                ("version", str(app.get("version"), 40)),
                ("build", str(app.get("build"), 40)),
                ("channel", str(app.get("channel"), 20)),
                ("commit", str(app.get("commit"), 60)),
                ("installId", str(app.get("installId"), 100)),
                ("locale", str(app.get("locale"), 20)),
            ]),
        ),
        (
            "device",
            obj(vec![
                ("platform", platform),
                ("osVersion", str(device.get("osVersion"), 40)),
                ("model", str(device.get("model"), 80)),
                ("manufacturer", str(device.get("manufacturer"), 60)),
                ("arch", str(device.get("arch"), 20)),
                ("isEmulator", bool(device.get("isEmulator"))),
                (
                    "screen",
                    if screen.is_empty() {
                        Value::Null
                    } else {
                        obj(vec![("width", num(screen.get("width"))), ("height", num(screen.get("height"))), ("scale", num(screen.get("scale")))])
                    },
                ),
                ("memoryMb", num(device.get("memoryMb"))),
                ("diskFreeMb", num(device.get("diskFreeMb"))),
                ("batteryPct", num(device.get("batteryPct"))),
                ("timezone", str(device.get("timezone"), 60)),
            ]),
        ),
        (
            "runtime",
            obj(vec![
                ("engine", str(runtime.get("engine"), 30)),
                ("engineVersion", str(runtime.get("engineVersion"), 40)),
                ("nodeVersion", str(runtime.get("nodeVersion"), 40)),
                ("chromeVersion", str(runtime.get("chromeVersion"), 40)),
                ("electronVersion", str(runtime.get("electronVersion"), 40)),
                ("reactNativeVersion", str(runtime.get("reactNativeVersion"), 40)),
                ("expoVersion", str(runtime.get("expoVersion"), 40)),
                ("userAgent", str(runtime.get("userAgent"), 400)),
            ]),
        ),
        (
            "context",
            obj(vec![
                ("route", str(context.get("route"), 200)),
                ("serverVersion", str(context.get("serverVersion"), 40)),
                ("sfuVersion", str(context.get("sfuVersion"), 40)),
                ("connected", bool(context.get("connected"))),
                ("voiceActive", bool(context.get("voiceActive"))),
                ("networkType", str(context.get("networkType"), 20)),
                ("online", bool(context.get("online"))),
                ("sessionUptimeSec", num(context.get("sessionUptimeSec"))),
                ("permissions", permissions(context.get("permissions"))),
            ]),
        ),
        (
            "error",
            if error.is_empty() {
                Value::Null
            } else {
                obj(vec![("name", str(error.get("name"), 100)), ("message", str(error.get("message"), 1000)), ("stack", str(error.get("stack"), 8000))])
            },
        ),
        ("logs", Value::Arr(logs)),
        ("extra", extras(raw.get("extra"), limits.max_extra_chars)),
    ]);
    Ok(Report { payload })
}

pub fn new_id(now_ms: i64, random_hex: &str) -> String {
    let mut n = now_ms.max(0) as u64;
    let mut digits = Vec::new();
    loop {
        digits.push(char::from_digit((n % 36) as u32, 36).unwrap_or('0'));
        n /= 36;
        if n == 0 {
            break;
        }
    }
    format!("rep_{}{random_hex}", digits.iter().rev().collect::<String>())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalises_like_report_ts() {
        let limits = Limits { max_message_chars: 200, max_log_lines: 2, max_log_line_chars: 80, max_extra_chars: 50 };
        let raw = json::parse(&json::u(r#"{"type":" BUG ","message":" hi\u0007 ","logs":["a","b","c"],"device":{"screen":{"width":"1.005"}},"extra":{"k":"v"}}"#)).unwrap();
        let r = normalise(&raw, "mobile", &limits).ok().unwrap();
        let text = json::stringify(&r.payload);
        assert!(text.starts_with(r#"{"type":"bug","title":null,"message":"hi","contact":null,"app":{"id":"mobile""#), "{text}");
        assert!(text.contains(r#""screen":{"width":1,"height":null,"scale":null}"#) && text.ends_with(r#""logs":["b","c"],"extra":{"k":"v"}}"#), "{text}");
        let bad = |t: &str| normalise(&json::parse(&json::u(t)).unwrap(), "x", &limits).err().map(|e| e.code);
        assert_eq!((bad("[]"), bad(r#"{"type":"x"}"#), bad(r#"{"type":"bug","message":" "}"#)), (Some("invalid_body"), Some("invalid_type"), Some("empty_message")));
        assert_eq!(new_id(1_700_000_000_000, "ab"), "rep_loyw3v28ab");
    }

    #[test]
    fn deep_extra_and_many_keys_stay_cheap() {
        let deep = format!(r#"{{"type":"bug","message":"x","extra":{{"a":{}{}}}}}"#, "[".repeat(200_000), "]".repeat(200_000));
        let on_worker_stack = std::thread::Builder::new().stack_size(2 << 20).spawn(move || {
            let limits = Limits { max_message_chars: 200, max_log_lines: 2, max_log_line_chars: 80, max_extra_chars: 50 };
            normalise(&json::parse(&json::u(&deep)).unwrap(), "x", &limits).is_ok()
        });
        assert!(on_worker_stack.unwrap().join().unwrap());
        let keys = (0..60_000).rev().map(|i| format!(r#""{i}":0"#)).collect::<Vec<_>>().join(",");
        let started = std::time::Instant::now();
        let parsed = json::parse(&json::u(&format!(r#"{{"b":1,{keys},"a":2,"b":3}}"#))).unwrap();
        let Value::Obj(o) = &parsed else { panic!() };
        assert!(started.elapsed().as_secs() < 2, "{:?}", started.elapsed());
        let names: Vec<String> = o.0.iter().map(|(k, _)| String::from_utf16_lossy(k)).collect();
        assert_eq!((&names[..2], &names[60_000..]), (&["0".to_string(), "1".to_string()][..], &["b".to_string(), "a".to_string()][..]));
        assert_eq!(o.get("b"), Some(&Value::Num(3.0)));
    }
}
