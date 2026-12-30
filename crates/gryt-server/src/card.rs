use serde_json::{Map, Value, json};

pub(crate) fn hex(v: Option<&Value>) -> Option<String> {
    let s = crate::js::trim(v?.as_str()?);
    let h = s.strip_prefix('#').unwrap_or(s);
    (h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit())).then(|| format!("#{}", h.to_ascii_lowercase()))
}

fn int(v: Option<&Value>, min: i64, max: i64) -> Option<i64> {
    let f = v?.as_f64()?;
    (f.fract() == 0.0 && f >= min as f64 && f <= max as f64).then_some(f as i64)
}

fn id(v: Option<&Value>, max: usize) -> Option<&str> {
    v?.as_str().filter(|s| (1..=max).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'))
}

fn emoji(v: Option<&Value>) -> Option<&str> {
    let s = v?.as_str()?;
    let n = s.chars().count();
    ((1..=96).contains(&n) && s.chars().all(|c| c as u32 > 0x1f && (c as u32) < 0x7f || c as u32 > 0x9f)).then_some(s)
}

pub fn normalise(value: &Value) -> Option<Value> {
    let raw = value.as_object()?;
    let get = |k: &str| raw.get(k);
    let is = |k: &str, v: &str| get(k).and_then(Value::as_str) == Some(v);
    let mut out = Map::new();
    let (c1, c2) = (hex(get("c1")), hex(get("c2")));
    if is("fill", "gradient") && c1.is_some() && c2.is_some() {
        out.insert("fill".into(), "gradient".into());
        out.insert("c1".into(), c1.into());
        out.insert("c2".into(), c2.into());
        if let Some(a) = int(get("angle"), 0, 360) {
            out.insert("angle".into(), a.into());
        }
    } else if (is("fill", "solid") || is("fill", "gradient")) && c1.is_some() {
        out.insert("fill".into(), "solid".into());
        out.insert("c1".into(), c1.into());
    }
    if let Some(p) = id(get("pattern"), 32).filter(|p| *p != "none") {
        out.insert("pattern".into(), p.into());
    }
    for (k, allowed) in [("cover", &["card"][..]), ("fade", &["banner", "none"]), ("colours", &["banner"])] {
        if let Some(v) = get(k).and_then(Value::as_str).filter(|v| allowed.contains(v)) {
            out.insert(k.into(), v.into());
        }
    }
    let put_int = |out: &mut Map<String, Value>, k: &str, min, max, skip: Option<i64>| {
        if let Some(n) = int(get(k), min, max).filter(|n| Some(*n) != skip) {
            out.insert(k.into(), n.into());
        }
    };
    put_int(&mut out, "pScale", 50, 300, Some(100));
    put_int(&mut out, "pRotate", 0, 359, Some(0));
    put_int(&mut out, "pOpacity", 3, 40, None);
    if let Some(f) = get("pFade").and_then(Value::as_str).filter(|f| ["top", "bottom", "left", "right", "radial"].contains(f)) {
        out.insert("pFade".into(), f.into());
    }
    put_int(&mut out, "pSeed", 0, 65535, None);
    if let Some(ink) = hex(get("pInk")) {
        out.insert("pInk".into(), ink.into());
    }
    if let Some(icon) = id(get("pIcon"), 48) {
        out.insert("pIcon".into(), icon.into());
    }
    if let Some(e) = emoji(get("pEmoji")) {
        out.insert("pEmoji".into(), e.into());
    }
    put_int(&mut out, "pStroke", 40, 300, Some(100));
    if is("pLayer", "front") {
        out.insert("pLayer".into(), "front".into());
    }
    put_int(&mut out, "edge", 0, 6, Some(1));
    if let Some(v) = get("bannerSize").and_then(Value::as_str).filter(|v| ["short", "card"].contains(v)) {
        out.insert("bannerSize".into(), v.into());
    }
    if get("plain") == Some(&Value::Bool(true)) && out.is_empty() {
        out.insert("plain".into(), true.into());
    }
    (!out.is_empty()).then_some(Value::Object(out))
}

pub fn fields(card_style: Option<&str>, bio: Option<&str>, pronouns: Option<&str>, status_line: Option<&str>) -> Value {
    let style = card_style.and_then(|s| serde_json::from_str(s).ok()).and_then(|v: Value| normalise(&v));
    json!({ "cardStyle": style, "bio": bio, "pronouns": pronouns, "statusLine": status_line })
}

pub fn poster(value: &Value) -> Option<Value> {
    let raw = value.as_object()?;
    let layout = raw.get("layout").and_then(Value::as_str).filter(|l| ["classic", "centred", "quiet"].contains(l))?;
    let picked: Map<String, Value> = ["fill", "c1", "c2", "angle", "pattern"].iter().filter_map(|k| raw.get(*k).map(|v| (k.to_string(), v.clone()))).collect();
    let mut out = Map::new();
    out.insert("layout".into(), layout.into());
    if let Some(Value::Object(card)) = normalise(&Value::Object(picked)) {
        out.extend(card);
    }
    if let Some(id) = raw.get("image").and_then(Value::as_str).filter(|i| is_file_id(i)) {
        out.insert("image".into(), id.into());
        if raw.get("video") == Some(&Value::Bool(true)) {
            out.insert("video".into(), true.into());
        }
        let palette = raw.get("palette").map(|p| gryt_core::links::read_palette_up_to(p, gryt_core::channel_poster::PALETTE_MAX)).unwrap_or_default();
        if !palette.is_empty() {
            out.insert("palette".into(), gryt_core::palette_mesh::to_json(&palette));
        }
    }
    if raw.get("words") == Some(&Value::Bool(false)) {
        out.insert("words".into(), false.into());
    }
    if let Some(shade) = raw.get("shade").and_then(Value::as_u64).filter(|s| *s < 100) {
        out.insert("shade".into(), shade.into());
    }
    Some(Value::Object(out))
}

pub(crate) fn is_file_id(id: &str) -> bool {
    id.len() == 36 && id.bytes().enumerate().all(|(i, b)| if matches!(i, 8 | 13 | 18 | 23) { b == b'-' } else { b.is_ascii_hexdigit() })
}

#[test]
fn a_poster_keeps_no_words_and_a_shade_in_range() {
    let p = |words: Value, shade: Value| poster(&json!({ "layout": "classic", "fill": "solid", "words": words, "shade": shade })).unwrap();
    assert_eq!((p(false.into(), 40.into())["words"].clone(), p(false.into(), 0.into())["shade"].clone()), (json!(false), json!(0)));
    for (words, shade) in [(json!(true), json!(100)), (json!("no"), json!(-1)), (Value::Null, json!("dark"))] {
        let p = p(words, shade);
        assert!(p.get("words").is_none() && p.get("shade").is_none());
    }
}

#[test]
fn a_poster_takes_a_picture_by_its_file_id() {
    let id = "00000000-0000-4000-8000-00000000000a";
    let with = |image: Value| poster(&json!({ "layout": "classic", "fill": "solid", "image": image, "video": true })).unwrap();
    assert_eq!((with(id.into())["image"].as_str(), with(id.into())["video"].as_bool()), (Some(id), Some(true)));
    for bad in [json!("../x"), json!("https://example.com/a.png"), json!(7), Value::Null] {
        let p = with(bad);
        assert!(p.get("image").is_none() && p.get("video").is_none());
    }
}

#[test]
fn a_poster_keeps_only_a_palette_that_reads_and_only_with_a_picture() {
    let id = "00000000-0000-4000-8000-00000000000a";
    let point = json!({ "x": 0.25, "y": 2, "color": "#a1b2c3", "extra": 1 });
    let with = |image: Value, palette: Value| poster(&json!({ "layout": "classic", "fill": "solid", "image": image, "palette": palette })).unwrap();
    assert_eq!(with(id.into(), json!([point]))["palette"], json!([{ "x": 0.25, "y": 1.0, "color": "#a1b2c3" }]));
    assert_eq!(with(id.into(), json!(vec![point.clone(); 99]))["palette"].as_array().map(Vec::len), Some(64));
    for (image, palette) in [(json!(id), json!("red")), (json!(id), json!([{ "x": 0.5 }])), (Value::Null, json!([point]))] {
        assert!(with(image, palette).get("palette").is_none());
    }
}

pub fn stored_poster(stored: Option<&str>) -> Option<Value> {
    poster(&serde_json::from_str(stored.filter(|s| !s.is_empty())?).ok()?)
}
