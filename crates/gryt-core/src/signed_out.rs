use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};

use crate::js::{number_to_string, trim, OBJECT_PROTOTYPE};

pub const KEY: &str = "gryt.signedOutServers";

#[derive(Debug, Clone, PartialEq)]
enum Js {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Js>),
    Obj(Vec<(String, Js)>),
}

impl<'de> Deserialize<'de> for Js {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Js;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("JSON")
            }
            fn visit_unit<E: de::Error>(self) -> Result<Js, E> {
                Ok(Js::Null)
            }
            fn visit_bool<E: de::Error>(self, b: bool) -> Result<Js, E> {
                Ok(Js::Bool(b))
            }
            fn visit_i64<E: de::Error>(self, n: i64) -> Result<Js, E> {
                Ok(Js::Num(n as f64))
            }
            fn visit_u64<E: de::Error>(self, n: u64) -> Result<Js, E> {
                Ok(Js::Num(n as f64))
            }
            fn visit_f64<E: de::Error>(self, n: f64) -> Result<Js, E> {
                Ok(Js::Num(n))
            }
            fn visit_str<E: de::Error>(self, s: &str) -> Result<Js, E> {
                Ok(Js::Str(s.to_string()))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<Js, A::Error> {
                let mut items = Vec::new();
                while let Some(x) = a.next_element()? {
                    items.push(x);
                }
                Ok(Js::Arr(items))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> Result<Js, A::Error> {
                let mut entries = Vec::new();
                while let Some((k, v)) = a.next_entry::<String, Js>()? {
                    set(&mut entries, k, v);
                }
                Ok(Js::Obj(entries))
            }
        }
        d.deserialize_any(V)
    }
}

fn set(entries: &mut Vec<(String, Js)>, key: String, value: Js) {
    match entries.iter_mut().find(|(k, _)| *k == key) {
        Some(slot) => slot.1 = value,
        None => entries.push((key, value)),
    }
}

fn array_index(key: &str) -> Option<u32> {
    let canonical = key == "0" || (!key.starts_with('0') && !key.is_empty() && key.bytes().all(|b| b.is_ascii_digit()));
    key.parse::<u32>().ok().filter(|&n| canonical && n != u32::MAX)
}

fn js_order(entries: &[(String, Js)]) -> Vec<&(String, Js)> {
    let mut indexed: Vec<_> = entries.iter().filter_map(|e| array_index(&e.0).map(|n| (n, e))).collect();
    indexed.sort_by_key(|(n, _)| *n);
    let rest = entries.iter().filter(|e| array_index(&e.0).is_none());
    indexed.into_iter().map(|(_, e)| e).chain(rest).collect()
}

fn stringify(v: &Js, out: &mut String) {
    match v {
        Js::Null => out.push_str("null"),
        Js::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Js::Num(n) if n.is_finite() => out.push_str(&number_to_string(*n)),
        Js::Num(_) => out.push_str("null"),
        Js::Str(s) => out.push_str(&serde_json::to_string(s).unwrap_or_default()),
        Js::Arr(items) => {
            out.push('[');
            for (i, x) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                stringify(x, out);
            }
            out.push(']');
        }
        Js::Obj(entries) => {
            out.push('{');
            for (i, (k, x)) in js_order(entries).into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&serde_json::to_string(k).unwrap_or_default());
                out.push(':');
                stringify(x, out);
            }
            out.push('}');
        }
    }
}

type Record = Vec<(String, Js)>;

fn read(stored: Option<&str>) -> Record {
    match stored.filter(|s| !s.is_empty()).and_then(|s| serde_json::from_str::<Js>(s).ok()) {
        Some(Js::Obj(entries)) => entries,
        _ => Vec::new(),
    }
}

fn write(record: Record) -> String {
    let mut out = String::new();
    stringify(&Js::Obj(record), &mut out);
    out
}

fn has(record: &Record, key: &str) -> bool {
    record.iter().any(|(k, _)| k == key) || OBJECT_PROTOTYPE.contains(&key)
}

pub fn normalise(host: &str) -> String {
    trim(host).to_lowercase()
}

pub fn mark_signed_out(stored: Option<&str>, host: &str, now_iso: &str) -> Option<String> {
    let key = normalise(host);
    if key.is_empty() {
        return None;
    }
    let mut record = read(stored);
    set(&mut record, key, Js::Str(now_iso.to_string()));
    Some(write(record))
}

pub fn is_signed_out(stored: Option<&str>, host: &str) -> bool {
    let key = normalise(host);
    !key.is_empty() && has(&read(stored), &key)
}

pub fn clear_signed_out(stored: Option<&str>, host: &str) -> Option<String> {
    let key = normalise(host);
    if key.is_empty() {
        return None;
    }
    let mut record = read(stored);
    if !has(&record, &key) {
        return None;
    }
    record.retain(|(k, _)| *k != key);
    Some(write(record))
}
