use super::create::{light_surface_hover, light_token, token, Appearance, Curve, Glass, Motion, ThemeOptions, LIGHT_ACCENT_LIGHT, RADIUS};
use crate::js;
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::sync::OnceLock;

pub const HUE_KEYS: [&str; 11] =
    ["accent", "accentLight", "secondary", "secondaryLight", "success", "danger", "dangerLight", "warning", "onAccent", "onSecondary", "onDanger"];
pub const NEUTRAL_KEYS: [&str; 7] = ["bg", "surface", "surfaceRaised", "surfaceHover", "border", "muted", "text"];
pub const RADIUS_KEYS: [&str; 5] = ["sm", "md", "lg", "xl", "full"];
pub const FONT_KEYS: [&str; 3] = ["body", "display", "mono"];
pub const MOTION_CURVES: [&str; 3] = ["spring", "smooth", "linear"];
pub const MOTION_SCALE_MAX: f64 = 3.0;
pub const GLASS_SURFACES: [&str; 2] = ["backdrop", "dialog"];
pub const GLASS_BLUR_MAX: f64 = 32.0;
pub const GLASS_MAX: [f64; 6] = [GLASS_BLUR_MAX, 1.0, 64.0, 64.0, 1.0, 0.3];
pub const DEFAULT_BACKDROP: Glass = Glass { blur: 3.0, opacity: 0.6, refraction: 0.0, edge: 0.0, rim: 0.0, dispersion: 0.0 };
pub const DEFAULT_DIALOG: Glass = Glass { blur: 25.0, opacity: 0.5, refraction: 10.0, edge: 45.0, rim: 0.8, dispersion: 0.2 };
pub const FONT_STACK_MAX: usize = 200;
// Sizes in points and fill strengths; each key with its maximum. A look reads only the ones it draws.
pub const SIZE_KEYS: [(&str, f64); 8] = [
    ("row", 64.0),
    ("rowRadius", 32.0),
    ("selection", 1.0),
    ("selectionLight", 1.0),
    ("switchWidth", 96.0),
    ("switchHeight", 48.0),
    ("knobWidth", 96.0),
    ("knobHeight", 48.0),
];
pub const THEME_NAME_MAX: usize = 60;
pub const DEFAULT_MOTION: Motion = Motion { scale: 1.0, curve: Curve::Spring };

const BODY_FONT: &str = "\"Atkinson Hyperlegible Next\", ui-sans-serif, system-ui, sans-serif";
const MONO_FONT: &str = "\"Atkinson Hyperlegible Mono\", ui-monospace, Menlo, Consolas, monospace";

pub type Palette = BTreeMap<String, String>;

#[derive(Debug, Clone, PartialEq)]
pub struct GrytTheme {
    pub name: Option<String>,
    pub hue: Palette,
    pub light_hue: Option<Palette>,
    pub dark: Palette,
    pub light: Palette,
    pub radius: BTreeMap<String, f64>,
    pub fonts: Option<Palette>,
    pub motion: Option<Motion>,
    pub glass: BTreeMap<String, Glass>,
    pub look: Option<String>,
    pub sizes: BTreeMap<String, f64>,
}

pub const LOOKS: [&str; 1] = ["cupertino"];

fn look(raw: &str) -> Option<String> {
    LOOKS.contains(&raw).then(|| raw.to_string())
}

pub fn glass(values: &[f64]) -> Option<Glass> {
    if values.len() < 2 || values.len() > GLASS_MAX.len() {
        return None;
    }
    let mut out = [0.0; 6];
    for (i, (v, max)) in values.iter().zip(GLASS_MAX).enumerate() {
        if !v.is_finite() || !(0.0..=max).contains(v) {
            return None;
        }
        out[i] = if max <= 1.0 { js::round(v * 100.0) / 100.0 } else { js::round(*v) };
    }
    Some(Glass::from_values(out))
}

pub fn size(key: &str, v: f64) -> Option<f64> {
    let (_, max) = SIZE_KEYS.iter().find(|(k, _)| *k == key)?;
    (v.is_finite() && (0.0..=*max).contains(&v)).then(|| if *max <= 1.0 { js::round(v * 100.0) / 100.0 } else { js::round(v * 2.0) / 2.0 })
}

fn sizes_json(raw: Option<&Value>) -> BTreeMap<String, f64> {
    let Some(Value::Object(raw)) = raw else { return BTreeMap::new() };
    raw.iter().filter_map(|(k, v)| Some((k.clone(), size(k, v.as_f64()?)?))).collect()
}

fn glass_text(g: &Glass) -> String {
    let values = g.values();
    let used = values.iter().rposition(|v| *v != 0.0).map_or(2, |i| (i + 1).max(2));
    values[..used].iter().map(|v| js::number_to_string(*v)).collect::<Vec<_>>().join(",")
}

fn glass_object(raw: &Map<String, Value>) -> Option<Glass> {
    let read = |k: &str| raw.get(k).map(js::number);
    let mut values = vec![read("blur")?, read("opacity")?];
    for field in &Glass::FIELDS[2..] {
        values.push(read(field).unwrap_or(0.0));
    }
    glass(&values)
}

pub fn default_fonts() -> Palette {
    [("body", BODY_FONT), ("display", BODY_FONT), ("mono", MONO_FONT)].iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

fn palette(keys: &[&str], value: impl Fn(&str) -> String) -> Palette {
    keys.iter().map(|k| (k.to_string(), value(k))).collect()
}

pub fn gryt_theme() -> &'static GrytTheme {
    static THEME: OnceLock<GrytTheme> = OnceLock::new();
    THEME.get_or_init(|| {
        let hover = light_surface_hover();
        GrytTheme {
            name: None,
            hue: palette(&HUE_KEYS, |k| token(k).into()),
            light_hue: Some(palette(&HUE_KEYS, |k| if k == "accentLight" { LIGHT_ACCENT_LIGHT.into() } else { token(k).into() })),
            dark: palette(&NEUTRAL_KEYS, |k| token(k).into()),
            light: palette(&NEUTRAL_KEYS, |k| if k == "surfaceHover" { hover.clone() } else { light_token(k).into() }),
            radius: RADIUS.iter().map(|(k, v)| (k.to_string(), *v)).collect(),
            fonts: None,
            motion: None,
            glass: BTreeMap::new(),
            look: None,
            sizes: BTreeMap::new(),
        }
    })
}

pub fn is_valid_bezier(parts: &[f64]) -> Option<[f64; 4]> {
    let [x1, y1, x2, y2] = <[f64; 4]>::try_from(parts).ok()?;
    let fine = [x1, y1, x2, y2].iter().all(|n| n.is_finite()) && (0.0..=1.0).contains(&x1) && (0.0..=1.0).contains(&x2);
    (fine && y1.abs() <= 10.0 && y2.abs() <= 10.0).then_some([x1, y1, x2, y2])
}

pub fn is_font_stack(value: &str) -> bool {
    let t = js::trim(value);
    if t.is_empty() || t.encode_utf16().count() > FONT_STACK_MAX {
        return false;
    }
    let refused = t.chars().any(|c| ";{}()<>\\".contains(c)) || t.contains("/*") || t.to_ascii_lowercase().contains("@import");
    !refused
}

pub fn normalize_theme_name(value: &str) -> String {
    let mut out = String::new();
    let mut gap = false;
    for c in value.chars() {
        if js::is_space(c) {
            if !gap {
                out.push(' ');
            }
            gap = true;
        } else {
            out.push(c);
            gap = false;
        }
    }
    let units: Vec<u16> = out.trim_matches(' ').encode_utf16().take(THEME_NAME_MAX).collect();
    String::from_utf16_lossy(&units)
}

pub fn is_hex_color(value: &str) -> bool {
    let t = js::trim(value);
    t.strip_prefix('#').is_some_and(|h| matches!(h.len(), 3 | 6) && h.bytes().all(|b| b.is_ascii_hexdigit()))
}

pub fn normalize_hex_color(value: &str) -> String {
    let hex = js::trim(value).to_lowercase();
    if hex.is_ascii() && hex.len() == 4 {
        let b = hex.as_bytes();
        return [b[1], b[1], b[2], b[2], b[3], b[3]].iter().fold(String::from("#"), |mut s, c| {
            s.push(*c as char);
            s
        });
    }
    hex
}

pub fn theme_hues(theme: &GrytTheme, appearance: Appearance) -> &Palette {
    match (&theme.light_hue, appearance) {
        (Some(light), Appearance::Light) => light,
        _ => &theme.hue,
    }
}

pub fn theme_to_options(theme: &GrytTheme, appearance: Appearance) -> ThemeOptions {
    let neutrals = if appearance == Appearance::Light { &theme.light } else { &theme.dark };
    ThemeOptions {
        appearance,
        color: theme_hues(theme, appearance).iter().chain(neutrals).map(|(k, v)| (k.clone(), v.clone())).collect(),
        radius: theme.radius.iter().map(|(k, v)| (k.clone(), *v)).collect(),
        fonts: theme.fonts.as_ref().map(|f| f.iter().map(|(k, v)| (k.clone(), v.clone())).collect()).unwrap_or_default(),
        motion: theme.motion,
        glass: theme.glass.iter().map(|(k, g)| (k.clone(), *g)).collect(),
        look: theme.look.clone(),
        sizes: theme.sizes.iter().map(|(k, v)| (k.clone(), *v)).collect(),
    }
}

fn hue_param(key: &str) -> String {
    key.chars().flat_map(|c| if c.is_ascii_uppercase() { vec!['-', c.to_ascii_lowercase()] } else { vec![c] }).collect()
}

fn neutral_param(key: &str) -> &str {
    match key {
        "surfaceRaised" => "raised",
        "surfaceHover" => "hover",
        k => k,
    }
}

fn curve_text(curve: &Curve) -> String {
    match curve {
        Curve::Spring => "spring".into(),
        Curve::Smooth => "smooth".into(),
        Curve::Linear => "linear".into(),
        Curve::Bezier(b) => b.map(js::number_to_string).join(","),
    }
}

fn get<'a>(p: &'a Palette, key: &str) -> &'a str {
    p.get(key).map_or("undefined", String::as_str)
}

pub fn encode_gryt_theme(theme: &GrytTheme, appearance: Option<Appearance>) -> Vec<(String, String)> {
    let base = gryt_theme();
    let mut out: Vec<(String, String)> = Vec::new();
    let bare = |hex: &str| normalize_hex_color(hex).chars().skip(1).collect::<String>();
    let name = normalize_theme_name(theme.name.as_deref().unwrap_or(""));
    if !name.is_empty() {
        out.push(("name".into(), name));
    }
    for key in HUE_KEYS {
        if get(&theme.hue, key) != get(&base.hue, key) {
            out.push((hue_param(key), bare(get(&theme.hue, key))));
        }
    }
    if let Some(light) = &theme.light_hue {
        for key in HUE_KEYS {
            if base.light_hue.as_ref().is_none_or(|b| get(light, key) != get(b, key)) {
                out.push((format!("lh-{}", hue_param(key)), bare(get(light, key))));
            }
        }
    }
    for (half, ours, theirs) in [("d", &theme.dark, &base.dark), ("l", &theme.light, &base.light)] {
        for key in NEUTRAL_KEYS {
            if get(ours, key) != get(theirs, key) {
                out.push((format!("{half}-{}", neutral_param(key)), bare(get(ours, key))));
            }
        }
    }
    for key in RADIUS_KEYS {
        let v = theme.radius.get(key).copied().unwrap_or(f64::NAN);
        if v != base.radius[key] {
            out.push((format!("r-{key}"), js::number_to_string(v)));
        }
    }
    if let Some(m) = &theme.motion {
        if m.scale != DEFAULT_MOTION.scale {
            out.push(("m-scale".into(), js::number_to_string(m.scale)));
        }
        if m.curve != DEFAULT_MOTION.curve {
            out.push(("m-curve".into(), curve_text(&m.curve)));
        }
    }
    for (surface, g) in &theme.glass {
        out.push((format!("g-{surface}"), glass_text(g)));
    }
    if let Some(l) = &theme.look {
        out.push(("look".into(), l.clone()));
    }
    for (key, v) in &theme.sizes {
        out.push((format!("s-{}", hue_param(key)), js::number_to_string(*v)));
    }
    if let Some(fonts) = &theme.fonts {
        let defaults = default_fonts();
        for key in FONT_KEYS {
            if get(fonts, key) != get(&defaults, key) {
                out.push((format!("f-{key}"), get(fonts, key).into()));
            }
        }
    }
    if appearance == Some(Appearance::Light) {
        out.push(("mode".into(), "light".into()));
    }
    out
}

pub fn decode_gryt_theme(input: &str) -> Option<(GrytTheme, Appearance)> {
    let text = js::trim(input);
    if text.is_empty() {
        return None;
    }
    if text.starts_with('{') {
        return decode_json(text);
    }
    let query = text.split_once('?').map_or(text, |(_, q)| q);
    decode_params(&js::search_params(query))
}

fn decode_params(params: &[(String, String)]) -> Option<(GrytTheme, Appearance)> {
    let param = |name: &str| params.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str());
    let mut theme = gryt_theme().clone();
    let mut present = false;
    let read = |name: &str, present: &mut bool| -> Option<String> {
        let raw = param(name)?;
        let hex = if raw.starts_with('#') { raw.to_string() } else { format!("#{raw}") };
        if !is_hex_color(&hex) {
            return None;
        }
        *present = true;
        Some(normalize_hex_color(&hex))
    };

    let name = normalize_theme_name(param("name").unwrap_or(""));
    if !name.is_empty() {
        theme.name = Some(name);
        present = true;
    }
    for key in HUE_KEYS {
        if let Some(v) = read(&hue_param(key), &mut present) {
            theme.hue.insert(key.into(), v);
        }
    }
    if param("lh-accent").is_some() {
        let mut light = theme.hue.clone();
        for key in HUE_KEYS {
            if let Some(v) = read(&format!("lh-{}", hue_param(key)), &mut present) {
                light.insert(key.into(), v);
            }
        }
        theme.light_hue = Some(light);
    }
    for (half, prefix) in [(&mut theme.dark, "d"), (&mut theme.light, "l")] {
        for key in NEUTRAL_KEYS {
            if let Some(v) = read(&format!("{prefix}-{}", neutral_param(key)), &mut present) {
                half.insert(key.into(), v);
            }
        }
    }
    for key in RADIUS_KEYS {
        let Some(raw) = param(&format!("r-{key}")) else { continue };
        let v = js::string_to_number(raw);
        if v.is_finite() && (0.0..=999.0).contains(&v) {
            theme.radius.insert(key.into(), js::round(v));
            present = true;
        }
    }
    if let Some(raw) = param("m-scale") {
        let scale = js::string_to_number(raw);
        if scale.is_finite() && (0.0..=MOTION_SCALE_MAX).contains(&scale) {
            theme.motion = Some(Motion { scale, ..theme.motion.unwrap_or(DEFAULT_MOTION) });
            present = true;
        }
    }
    if let Some(raw) = param("m-curve") {
        let curve = named_curve(raw).or_else(|| {
            let parts: Vec<f64> = raw.split(',').map(js::string_to_number).collect();
            is_valid_bezier(&parts).map(Curve::Bezier)
        });
        if let Some(curve) = curve {
            theme.motion = Some(Motion { curve, ..theme.motion.unwrap_or(DEFAULT_MOTION) });
            present = true;
        }
    }
    if let Some(l) = param("look").and_then(look) {
        theme.look = Some(l);
        present = true;
    }
    for surface in GLASS_SURFACES {
        let Some(raw) = param(&format!("g-{surface}")) else { continue };
        if let Some(g) = glass(&raw.split(',').map(js::string_to_number).collect::<Vec<_>>()) {
            theme.glass.insert(surface.into(), g);
            present = true;
        }
    }
    for (key, _) in SIZE_KEYS {
        if let Some(v) = param(&format!("s-{}", hue_param(key))).and_then(|raw| size(key, js::string_to_number(raw))) {
            theme.sizes.insert(key.into(), v);
            present = true;
        }
    }
    for key in FONT_KEYS {
        let Some(raw) = param(&format!("f-{key}")) else { continue };
        if is_font_stack(raw) {
            theme.fonts.get_or_insert_with(default_fonts).insert(key.into(), js::trim(raw).into());
            present = true;
        }
    }
    let appearance = if param("mode") == Some("light") { Appearance::Light } else { Appearance::Dark };
    present.then_some((theme, appearance))
}

fn named_curve(s: &str) -> Option<Curve> {
    match s {
        "spring" => Some(Curve::Spring),
        "smooth" => Some(Curve::Smooth),
        "linear" => Some(Curve::Linear),
        _ => None,
    }
}

fn object(value: Option<&Value>) -> Option<Map<String, Value>> {
    match value? {
        Value::Object(m) => Some(m.clone()),
        Value::Array(a) => Some(a.iter().enumerate().map(|(i, v)| (i.to_string(), v.clone())).collect()),
        _ => None,
    }
}

fn decode_json(text: &str) -> Option<(GrytTheme, Appearance)> {
    let source = match serde_json::from_str::<Value>(text).ok()? {
        Value::Object(m) => m,
        _ => return None,
    };
    let mut theme = gryt_theme().clone();
    let mut present = false;

    let colors = |value: Option<&Value>, target: &mut Palette, present: &mut bool| {
        let Some(entries) = object(value) else { return };
        for (key, raw) in entries {
            let Value::String(raw) = raw else { continue };
            if is_hex_color(&raw) && (target.contains_key(&key) || crate::js::OBJECT_PROTOTYPE.contains(&key.as_str())) {
                if key != "__proto__" {
                    target.insert(key, normalize_hex_color(&raw));
                }
                *present = true;
            }
        }
    };

    if let Some(Value::String(name)) = source.get("name") {
        let named = normalize_theme_name(name);
        if !named.is_empty() {
            theme.name = Some(named);
            present = true;
        }
    }
    colors(source.get("hue"), &mut theme.hue, &mut present);
    colors(source.get("dark"), &mut theme.dark, &mut present);
    colors(source.get("light"), &mut theme.light, &mut present);
    if object(source.get("lightHue")).is_some() {
        let mut light = theme.hue.clone();
        colors(source.get("lightHue"), &mut light, &mut present);
        theme.light_hue = Some(light);
    }

    if let Some(raw) = object(source.get("motion")) {
        let scale = raw.get("scale").map_or(f64::NAN, js::number);
        if scale.is_finite() && (0.0..=MOTION_SCALE_MAX).contains(&scale) {
            theme.motion = Some(Motion { scale, ..theme.motion.unwrap_or(DEFAULT_MOTION) });
            present = true;
        }
        let curve = match raw.get("curve") {
            Some(Value::String(s)) => named_curve(s),
            Some(Value::Array(a)) if a.iter().all(Value::is_number) => {
                is_valid_bezier(&a.iter().filter_map(Value::as_f64).collect::<Vec<_>>()).map(Curve::Bezier)
            }
            _ => None,
        };
        if let Some(curve) = curve {
            theme.motion = Some(Motion { curve, ..theme.motion.unwrap_or(DEFAULT_MOTION) });
            present = true;
        }
    }

    if let Some(fonts) = object(source.get("fonts")) {
        for (key, raw) in fonts {
            let Value::String(raw) = raw else { continue };
            if FONT_KEYS.contains(&key.as_str()) && is_font_stack(&raw) {
                theme.fonts.get_or_insert_with(default_fonts).insert(key, js::trim(&raw).into());
                present = true;
            }
        }
    }

    if let Some(l) = source.get("look").and_then(Value::as_str).and_then(look) {
        theme.look = Some(l);
        present = true;
    }
    if let Some(panes) = object(source.get("glass")) {
        for (surface, raw) in panes {
            let Some(raw) = raw.as_object() else { continue };
            if let Some(g) = GLASS_SURFACES.contains(&surface.as_str()).then(|| glass_object(raw)).flatten() {
                theme.glass.insert(surface, g);
                present = true;
            }
        }
    }

    let sizes = sizes_json(source.get("sizes"));
    if !sizes.is_empty() {
        theme.sizes.extend(sizes);
        present = true;
    }

    if let Some(radius) = object(source.get("radius")) {
        for (key, raw) in radius {
            let v = js::number(&raw);
            if RADIUS_KEYS.contains(&key.as_str()) && v.is_finite() && (0.0..=999.0).contains(&v) {
                theme.radius.insert(key, js::round(v));
                present = true;
            }
        }
    }

    present.then_some((theme, Appearance::Dark))
}

fn palette_json(v: &Value) -> Option<Palette> {
    v.as_object().map(|o| o.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect())
}

pub fn theme_from_json(v: &Value) -> Option<GrytTheme> {
    let motion = v.get("motion").and_then(Value::as_object).and_then(|m| {
        let curve = match m.get("curve")? {
            Value::String(s) => named_curve(s)?,
            Value::Array(a) => Curve::Bezier(<[f64; 4]>::try_from(a.iter().filter_map(Value::as_f64).collect::<Vec<_>>()).ok()?),
            _ => return None,
        };
        Some(Motion { scale: m.get("scale")?.as_f64()?, curve })
    });
    Some(GrytTheme {
        name: v.get("name").and_then(Value::as_str).map(String::from),
        hue: palette_json(v.get("hue")?)?,
        light_hue: v.get("lightHue").and_then(palette_json),
        dark: palette_json(v.get("dark")?)?,
        light: palette_json(v.get("light")?)?,
        radius: v.get("radius")?.as_object()?.iter().filter_map(|(k, v)| Some((k.clone(), v.as_f64()?))).collect(),
        fonts: v.get("fonts").and_then(palette_json),
        motion,
        glass: v
            .get("glass")
            .and_then(Value::as_object)
            .map(|o| o.iter().filter_map(|(k, g)| Some((k.clone(), glass_object(g.as_object()?)?))).collect())
            .unwrap_or_default(),
        look: v.get("look").and_then(Value::as_str).and_then(look),
        sizes: sizes_json(v.get("sizes")),
    })
}
