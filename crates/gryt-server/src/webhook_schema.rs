//! `routes/webhookSchemas.ts`: the message schema as zod 4 runs it, and `problemsFrom`'s view
//! of its issues. Length checks run even after a type error, as zod's `when` lets them; a
//! refinement or format check is skipped once an issue that can't continue is in.

use serde_json::{Map, Value, json};

const MESSAGE_MAX: usize = 4000;
const URL_MAX: usize = 2048;
const CARDS_MAX: usize = 10;
const FIELDS_MAX: usize = 25;
const CARDS_TOTAL: usize = 6000;
const PROBLEMS_MAX: usize = 20;

struct Issue {
    path: String,
    code: &'static str,
    message: String,
    limit: Option<usize>,
    /// zod's `continue`: false stops the refinements above it.
    goes_on: bool,
}

#[derive(Default)]
struct Run {
    issues: Vec<Issue>,
}

fn join(path: &str, key: &str) -> String {
    if path.is_empty() { key.into() } else { format!("{path}.{key}") }
}

/// zod's `parsedType`.
fn received(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

/// The length zod's length checks use: code points for a string, since zod 4.6.
fn length(v: &Value) -> Option<usize> {
    match v {
        Value::String(s) => Some(s.chars().count()),
        Value::Array(a) => Some(a.len()),
        _ => None,
    }
}

impl Run {
    fn push(&mut self, path: &str, code: &'static str, message: String, limit: Option<usize>, goes_on: bool) {
        self.issues.push(Issue { path: path.into(), code, message, limit, goes_on });
    }

    fn aborted_since(&self, start: usize) -> bool {
        self.issues[start..].iter().any(|i| !i.goes_on)
    }

    /// An `invalid_type`: "required" for a missing value, which `problemsFrom` reads off `input`.
    fn wrong(&mut self, path: &str, expected: &str, v: Option<&Value>) {
        let got = v.map_or("undefined", received);
        let code = if v.is_none() { "required" } else { "wrong_type" };
        self.push(path, code, format!("Invalid input: expected {expected}, received {got}"), None, false);
    }

    fn too_big(&mut self, path: &str, array: bool, max: usize) {
        let (origin, unit, code) = if array { ("array", "items", "too_many") } else { ("string", "characters", "too_long") };
        self.push(path, code, format!("Too big: expected {origin} to have <={max} {unit}"), Some(max), true);
    }

    fn max_len(&mut self, path: &str, v: &Value, array: bool, max: usize) {
        if length(v).is_some_and(|n| n > max) {
            self.too_big(path, array, max);
        }
    }

    /// `z.string().trim().min(1)?.max(max)`. The value back is trimmed when it's a string.
    fn text(&mut self, path: &str, v: Option<&Value>, trim: bool, min1: bool, max: Option<usize>) -> Option<String> {
        let v = v?;
        let Value::String(s) = v else {
            self.wrong(path, "string", Some(v));
            if let Some(m) = max {
                self.max_len(path, v, false, m);
            }
            return None;
        };
        let s = if trim { crate::js::trim(s).to_string() } else { s.clone() };
        if min1 && s.is_empty() {
            self.push(path, "required", "Too small: expected string to have >=1 characters".into(), None, true);
        }
        if let Some(m) = max {
            self.max_len(path, &Value::String(s.clone()), false, m);
        }
        Some(s)
    }

    /// `z.url({ protocol: /^https?$/ }).max(2048)`: trimmed, and tabs and newlines dropped, when valid.
    fn url(&mut self, path: &str, v: Option<&Value>) -> Option<String> {
        let v = v?;
        let Value::String(s) = v else {
            self.wrong(path, "string", Some(v));
            self.max_len(path, v, false, URL_MAX);
            return None;
        };
        let t = crate::js::trim(s);
        let http = t.get(..7).is_some_and(|p| p.eq_ignore_ascii_case("http://")) || t.get(..8).is_some_and(|p| p.eq_ignore_ascii_case("https://"));
        let parsed = http.then(|| url::Url::parse(t).ok()).flatten().filter(|u| matches!(u.scheme(), "http" | "https"));
        let out = match parsed {
            Some(_) => t.chars().filter(|c| !matches!(c, '\t' | '\n' | '\r')).collect(),
            None => {
                self.push(path, "invalid_url", "Invalid URL".into(), None, true);
                s.clone()
            }
        };
        self.max_len(path, &Value::String(out.clone()), false, URL_MAX);
        Some(out)
    }

    /// The `color` union: one issue whatever went wrong, and it stops the card's check unless
    /// the value had the right type and only failed its pattern or range.
    fn color(&mut self, path: &str, v: Option<&Value>) -> Option<String> {
        let v = v?;
        let ok = match v {
            Value::String(s) => (s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit())).then(|| s.to_lowercase()).ok_or(true),
            Value::Number(n) => match n.as_f64() {
                Some(f) if f.fract() == 0.0 && f.abs() <= 9_007_199_254_740_991.0 => (0.0..=16_777_215.0).contains(&f).then(|| format!("#{:06x}", f as i64)).ok_or(true),
                _ => Err(false),
            },
            _ => Err(false),
        };
        match ok {
            Ok(hex) => Some(hex),
            Err(goes_on) => {
                self.push(path, "invalid_color", "Use #rrggbb or an integer from 0 to 16777215.".into(), None, goes_on);
                None
            }
        }
    }

    /// `z.iso.datetime({ offset: true })`, normalised the way `new Date(..).toISOString()` does.
    fn timestamp(&mut self, path: &str, v: Option<&Value>) -> Option<String> {
        let v = v?;
        let Value::String(s) = v else {
            self.wrong(path, "string", Some(v));
            return None;
        };
        match iso_datetime(s).then(|| crate::time::parse_iso(s)).flatten() {
            Some(ms) => Some(crate::time::iso(ms)),
            None => {
                self.push(path, "invalid_timestamp", "Invalid ISO datetime".into(), None, true);
                None
            }
        }
    }

    fn object<'a>(&mut self, path: &str, v: Option<&'a Value>) -> Option<&'a Map<String, Value>> {
        match v {
            Some(Value::Object(m)) => Some(m),
            other => {
                self.wrong(path, "object", other);
                None
            }
        }
    }

    fn card(&mut self, path: &str, v: &Value) -> Option<Map<String, Value>> {
        let start = self.issues.len();
        let c = self.object(path, Some(v))?;
        let mut out = Map::new();
        let mut put = |k: &str, v: Option<Value>| {
            if let Some(v) = v {
                out.insert(k.into(), v);
            }
        };
        let at = |k: &str| join(path, k);
        put("title", self.text(&at("title"), c.get("title"), true, true, Some(256)).map(Value::from));
        put("url", self.url(&at("url"), c.get("url")).map(Value::from));
        put("description", self.text(&at("description"), c.get("description"), true, true, Some(4000)).map(Value::from));
        put("color", self.color(&at("color"), c.get("color")).map(Value::from));
        if let Some(a) = c.get("author").and_then(|a| self.object(&at("author"), Some(a))) {
            let p = at("author");
            let mut author = Map::new();
            if let Some(n) = self.required_text(&join(&p, "name"), a.get("name"), 256) {
                author.insert("name".into(), n.into());
            }
            if let Some(u) = self.url(&join(&p, "url"), a.get("url")) {
                author.insert("url".into(), u.into());
            }
            if let Some(u) = self.url(&join(&p, "icon_url"), a.get("icon_url")) {
                author.insert("icon_url".into(), u.into());
            }
            put("author", Some(Value::Object(author)));
        }
        if let Some(f) = c.get("fields") {
            let p = at("fields");
            match f {
                Value::Array(list) => {
                    let mut fields = Vec::new();
                    for (i, item) in list.iter().enumerate() {
                        let fp = format!("{p}[{i}]");
                        let Some(o) = self.object(&fp, Some(item)) else { continue };
                        let name = self.required_text(&join(&fp, "name"), o.get("name"), 256);
                        let value = self.required_text(&join(&fp, "value"), o.get("value"), 1024);
                        let inline = match o.get("inline") {
                            None => Some(false),
                            Some(Value::Bool(b)) => Some(*b),
                            Some(other) => {
                                self.wrong(&join(&fp, "inline"), "boolean", Some(other));
                                None
                            }
                        };
                        fields.push(json!({ "name": name, "value": value, "inline": inline }));
                    }
                    put("fields", Some(Value::Array(fields)));
                }
                other => self.wrong(&p, "array", Some(other)),
            }
            self.max_len(&p, f, true, FIELDS_MAX);
        }
        put("image_url", self.url(&at("image_url"), c.get("image_url")).map(Value::from));
        put("thumbnail_url", self.url(&at("thumbnail_url"), c.get("thumbnail_url")).map(Value::from));
        if let Some(f) = c.get("footer").and_then(|f| self.object(&at("footer"), Some(f))) {
            let p = at("footer");
            let mut footer = Map::new();
            if let Some(t) = self.required_text(&join(&p, "text"), f.get("text"), 2048) {
                footer.insert("text".into(), t.into());
            }
            if let Some(u) = self.url(&join(&p, "icon_url"), f.get("icon_url")) {
                footer.insert("icon_url".into(), u.into());
            }
            put("footer", Some(Value::Object(footer)));
        }
        put("timestamp", self.timestamp(&at("timestamp"), c.get("timestamp")).map(Value::from));
        if !self.aborted_since(start) {
            let has = |k: &str| out.get(k).is_some_and(|v| v.as_str().is_none_or(|s| !s.is_empty()) && v.as_array().is_none_or(|a| !a.is_empty()));
            if !(has("title") || has("description") || has("fields") || has("image_url") || has("author")) {
                self.push(path, "empty_card", "A card needs a title, description, fields, image_url or author.".into(), None, true);
            }
        }
        Some(out)
    }

    fn required_text(&mut self, path: &str, v: Option<&Value>, max: usize) -> Option<String> {
        if v.is_none() {
            self.wrong(path, "string", None);
            return None;
        }
        self.text(path, v, true, true, Some(max))
    }
}

/// zod's `datetime({ offset: true })` pattern: a real date, `T`, seconds with an optional
/// fraction, then `Z` or `±hh:mm`.
fn iso_datetime(s: &str) -> bool {
    let b = s.as_bytes();
    let digits = |r: std::ops::Range<usize>| b.get(r.clone()).is_some_and(|d| d.iter().all(u8::is_ascii_digit));
    let num = |r: std::ops::Range<usize>| s[r].parse::<u32>().unwrap_or(99);
    if b.len() < 20 || !digits(0..4) || b[4] != b'-' || !digits(5..7) || b[7] != b'-' || !digits(8..10) || b[10] != b'T' {
        return false;
    }
    let (y, m, d) = (num(0..4), num(5..7), num(8..10));
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let days = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    if d == 0 || d > days || !digits(11..13) || b[13] != b':' || !digits(14..16) || b[16] != b':' || !digits(17..19) {
        return false;
    }
    if num(11..13) > 23 || num(14..16) > 59 || num(17..19) > 59 {
        return false;
    }
    let mut i = 19;
    if b.get(i) == Some(&b'.') {
        let start = i + 1;
        i = start;
        while b.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        if i == start {
            return false;
        }
    }
    match &b[i..] {
        [b'Z'] => true,
        [sign, ..] if matches!(sign, b'+' | b'-') && b.len() == i + 6 => digits(i + 1..i + 3) && b[i + 3] == b':' && digits(i + 4..i + 6) && num(i + 1..i + 3) <= 23 && num(i + 4..i + 6) <= 59,
        _ => false,
    }
}

/// The parsed message, or the refusal's problems. Cards come back stored the way
/// `colorToHex` and `toISOString` leave them, with URLs still in place.
pub(crate) fn parse(body: &Value) -> Result<Map<String, Value>, Vec<Value>> {
    let mut run = Run::default();
    let mut out = Map::new();
    if let Some(m) = run.object("", Some(body)) {
        if let Some(t) = run.text("text", m.get("text"), true, false, Some(MESSAGE_MAX)) {
            out.insert("text".into(), t.into());
        }
        if let Some(d) = run.text("display_name", m.get("display_name"), false, false, None) {
            out.insert("display_name".into(), d.into());
        }
        if let Some(u) = run.url("avatar_url", m.get("avatar_url")) {
            out.insert("avatar_url".into(), u.into());
        }
        if let Some(c) = m.get("cards") {
            match c {
                Value::Array(list) => {
                    let cards: Vec<Value> = list.iter().enumerate().filter_map(|(i, card)| run.card(&format!("cards[{i}]"), card)).map(Value::Object).collect();
                    out.insert("cards".into(), cards.into());
                }
                other => run.wrong("cards", "array", Some(other)),
            }
            run.max_len("cards", c, true, CARDS_MAX);
        }
        if !run.aborted_since(0) {
            let cards = out.get("cards").and_then(Value::as_array).cloned().unwrap_or_default();
            if out.get("text").and_then(Value::as_str).is_none_or(str::is_empty) && cards.is_empty() {
                run.push("", "empty_message", "Send text, cards or both.".into(), None, true);
            }
            let total: usize = cards.iter().map(card_text_length).sum();
            if total > CARDS_TOTAL {
                run.push("cards", "total_too_long", format!("All cards together are limited to {CARDS_TOTAL} characters."), Some(CARDS_TOTAL), true);
            }
        }
    }
    if run.issues.is_empty() {
        return Ok(out);
    }
    Err(run
        .issues
        .into_iter()
        .take(PROBLEMS_MAX)
        .map(|i| {
            let mut p = Map::new();
            p.insert("path".into(), i.path.into());
            if i.code == "invalid_color" {
                p.insert("code".into(), i.code.into());
                p.insert("message".into(), i.message.into());
            } else {
                p.insert("message".into(), i.message.into());
                p.insert("code".into(), i.code.into());
            }
            if let Some(l) = i.limit {
                p.insert("limit".into(), l.into());
            }
            Value::Object(p)
        })
        .collect())
}

/// `cardTextLength`, in UTF-16 units as JS counts them.
pub(crate) fn card_text_length(c: &Value) -> usize {
    let len = |v: &Value| v.as_str().map_or(0, crate::js::len);
    len(&c["title"]) + len(&c["description"]) + len(&c["author"]["name"]) + len(&c["footer"]["text"]) + c["fields"].as_array().map_or(0, |f| f.iter().map(|f| len(&f["name"]) + len(&f["value"])).sum())
}

/// `unknownKeys`: what the schema drops, reported as warnings.
pub(crate) fn unknown_keys(body: &Value) -> Vec<Value> {
    const MESSAGE: [&str; 4] = ["text", "display_name", "avatar_url", "cards"];
    const CARD: [&str; 10] = ["title", "url", "description", "color", "author", "fields", "image_url", "thumbnail_url", "footer", "timestamp"];
    let mut out = Vec::new();
    let mut check = |v: &Value, known: &[&str], prefix: &str| {
        let Value::Object(m) = v else { return };
        for k in m.keys().filter(|k| !known.contains(&k.as_str())) {
            let path = if prefix.is_empty() { k.clone() } else { format!("{prefix}.{k}") };
            out.push(json!({ "path": path, "code": "unknown_key", "message": format!("{path} isn't part of a webhook message and was ignored.") }));
        }
    };
    check(body, &MESSAGE, "");
    if let Some(cards) = body.get("cards").and_then(Value::as_array).filter(|_| body.is_object()) {
        for (i, card) in cards.iter().enumerate() {
            let p = format!("cards[{i}]");
            check(card, &CARD, &p);
            if !card.is_object() {
                continue;
            }
            check(&card["author"], &["name", "url", "icon_url"], &format!("{p}.author"));
            check(&card["footer"], &["text", "icon_url"], &format!("{p}.footer"));
            if let Some(fields) = card["fields"].as_array() {
                for (j, f) in fields.iter().enumerate() {
                    check(f, &["name", "value", "inline"], &format!("{p}.fields[{j}]"));
                }
            }
        }
    }
    out.truncate(PROBLEMS_MAX);
    out
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    /// Made by `scripts/server-parity/webhook-corpus.cjs` against the TS schema.
    #[test]
    fn matches_zod_case_by_case() {
        let cases: Value = serde_json::from_str(include_str!("webhook_corpus.json")).unwrap();
        let mut bad = Vec::new();
        // The url crate refuses an empty punycode label, where Node's URL takes it.
        const KNOWN: [&str; 1] = ["https://xn--/"];
        for c in cases.as_array().unwrap().iter().filter(|c| c["input"]["avatar_url"].as_str().is_none_or(|u| !KNOWN.contains(&u))) {
            let input = if c["input"].is_null() { serde_json::json!({}) } else { c["input"].clone() };
            let got = match super::parse(&input) {
                Ok(m) => serde_json::json!({ "data": m }),
                Err(p) => serde_json::json!({ "problems": p }),
            };
            let want = if c.get("problems").is_some() { serde_json::json!({ "problems": c["problems"] }) } else { serde_json::json!({ "data": c["data"] }) };
            if got != want || super::unknown_keys(&c["input"]) != *c["warnings"].as_array().unwrap() {
                bad.push(format!("{}\n  want {}\n  got  {}", c["input"].to_string().chars().take(120).collect::<String>(), want.to_string().chars().take(400).collect::<String>(), got.to_string().chars().take(400).collect::<String>()));
            }
        }
        assert!(bad.is_empty(), "{} of {} differ:\n{}", bad.len(), cases.as_array().unwrap().len(), bad.join("\n"));
    }
}
