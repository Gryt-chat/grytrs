use crate::lang::tr;
use super::create::{token, Appearance, Curve, Glass, LIGHT_TOKENS, RADIUS};
use super::document::{decode_gryt_theme, normalize_hex_color, theme_hues, GrytTheme, Palette, FONT_KEYS, HUE_KEYS, NEUTRAL_KEYS, RADIUS_KEYS};
use crate::js::number_to_string;

fn default_colour(key: &str, a: Appearance) -> String {
    let light = (a == Appearance::Light).then(|| LIGHT_TOKENS.iter().find(|(k, _)| *k == key)).flatten();
    light.map_or_else(|| token(key).to_string(), |(_, v)| v.to_string())
}

fn changed_colours(draft: &GrytTheme, a: Appearance) -> Vec<(&'static str, String)> {
    let neutrals = if a == Appearance::Light { &draft.light } else { &draft.dark };
    let hues = theme_hues(draft, a);
    let from = |p: &Palette, keys: &[&'static str]| -> Vec<(&'static str, String)> {
        keys.iter().filter_map(|k| p.get(*k).map(|v| (*k, v.clone()))).collect()
    };
    from(hues, &HUE_KEYS)
        .into_iter()
        .chain(from(neutrals, &NEUTRAL_KEYS))
        .filter(|(k, v)| normalize_hex_color(v) != normalize_hex_color(&default_colour(k, a)))
        .collect()
}

fn options_literal(draft: &GrytTheme, a: Appearance) -> String {
    let mut lines: Vec<String> = Vec::new();
    if a == Appearance::Light {
        lines.push("  appearance: \"light\",".into());
    }
    let colours = changed_colours(draft, a);
    if !colours.is_empty() {
        lines.push("  color: {".into());
        for (i, (k, v)) in colours.iter().enumerate() {
            let comma = if i == colours.len() - 1 { "" } else { "," };
            lines.push(format!("    {k}: \"{}\"{comma}", normalize_hex_color(v)));
        }
        lines.push("  },".into());
    }
    let radius: Vec<String> = RADIUS
        .iter()
        .filter_map(|(k, base)| draft.radius.get(*k).filter(|v| **v != *base).map(|v| format!("{k}: {}", number_to_string(*v))))
        .collect();
    if !radius.is_empty() {
        lines.push(format!("  radius: {{ {} }}", radius.join(", ")));
    }
    if let Some(last) = lines.last_mut() {
        if let Some(cut) = last.strip_suffix(',') {
            *last = cut.to_string();
        }
    }
    if lines.is_empty() { String::new() } else { format!("{{\n{}\n}}", lines.join("\n")) }
}

pub fn theme_code(draft: &GrytTheme) -> String {
    let dark = options_literal(draft, Appearance::Dark);
    let light = options_literal(draft, Appearance::Light);
    format!(
        "import {{ createGrytTheme, GrytProvider }} from \"@gryt/ui\";

// One call per appearance. The scales are regenerated from these anchors, so
// every component moves with them — not just the tokens named here.
const dark = createGrytTheme({dark});

const light = createGrytTheme({light});

export function App({{ appearance }}: {{ appearance: \"dark\" | \"light\" }}) {{
  return (
    <GrytProvider theme={{appearance === \"light\" ? light : dark}}>
      {{/* your app */}}
    </GrytProvider>
  );
}}"
    )
}

fn string(s: &str) -> String {
    serde_json::to_string(s).expect("a string")
}

fn palette_json(p: &Palette, keys: &[&str], indent: &str) -> String {
    let mut entries: Vec<(&str, &String)> = keys.iter().filter_map(|k| p.get(*k).map(|v| (*k, v))).collect();
    entries.extend(p.iter().filter(|(k, _)| !keys.contains(&k.as_str())).map(|(k, v)| (k.as_str(), v)));
    object(entries.iter().map(|(k, v)| (k.to_string(), string(v))).collect(), indent)
}

fn object(fields: Vec<(String, String)>, indent: &str) -> String {
    if fields.is_empty() {
        return "{}".into();
    }
    let inner = format!("{indent}  ");
    let body: Vec<String> = fields.iter().map(|(k, v)| format!("{inner}{}: {v}", string(k))).collect();
    format!("{{\n{}\n{indent}}}", body.join(",\n"))
}

pub fn theme_json(d: &GrytTheme) -> String {
    let mut fields: Vec<(String, String)> = Vec::new();
    if let Some(name) = &d.name {
        fields.push(("name".into(), string(name)));
    }
    fields.push(("hue".into(), palette_json(&d.hue, &HUE_KEYS, "  ")));
    fields.push(("lightHue".into(), d.light_hue.as_ref().map_or("null".into(), |h| palette_json(h, &HUE_KEYS, "  "))));
    fields.push(("dark".into(), palette_json(&d.dark, &NEUTRAL_KEYS, "  ")));
    fields.push(("light".into(), palette_json(&d.light, &NEUTRAL_KEYS, "  ")));
    let radius = RADIUS_KEYS.iter().filter_map(|k| d.radius.get(*k).map(|v| (k.to_string(), number_to_string(*v)))).collect();
    fields.push(("radius".into(), object(radius, "  ")));
    if let Some(fonts) = &d.fonts {
        fields.push(("fonts".into(), palette_json(fonts, &FONT_KEYS, "  ")));
    }
    if let Some(m) = &d.motion {
        let curve = match m.curve {
            Curve::Spring => string("spring"),
            Curve::Smooth => string("smooth"),
            Curve::Linear => string("linear"),
            Curve::Bezier(b) => format!("[\n{}\n    ]", b.map(|n| format!("      {}", number_to_string(n))).join(",\n")),
        };
        fields.push(("motion".into(), object(vec![("scale".into(), number_to_string(m.scale)), ("curve".into(), curve)], "  ")));
    }
    if !d.glass.is_empty() {
        let pane = |g: &Glass| {
            let fields = Glass::FIELDS.iter().zip(g.values()).enumerate().filter(|(i, (_, v))| *i < 2 || *v != 0.0);
            object(fields.map(|(_, (k, v))| (k.to_string(), number_to_string(v))).collect(), "    ")
        };
        let panes = d.glass.iter().map(|(k, g)| (k.clone(), pane(g))).collect();
        fields.push(("glass".into(), object(panes, "  ")));
    }
    if let Some(l) = &d.look {
        fields.push(("look".into(), string(l)));
    }
    if !d.sizes.is_empty() {
        fields.push(("sizes".into(), object(d.sizes.iter().map(|(k, v)| (k.clone(), number_to_string(*v))).collect(), "  ")));
    }
    object(fields, "")
}

pub fn import_theme(input: &str) -> Result<(GrytTheme, Appearance), &'static str> {
    let text = crate::js::trim(input);
    if text.is_empty() {
        return Err(tr("Nothing to import."));
    }
    decode_gryt_theme(text).ok_or(if text.starts_with('{') { tr("No theme in that JSON.") } else { tr("No theme in that link.") })
}

#[cfg(test)]
mod glass_tests {
    use super::*;
    use crate::theme::create::Glass;
    use crate::theme::document::{encode_gryt_theme, gryt_theme, theme_from_json};

    fn frosted() -> GrytTheme {
        let mut t = gryt_theme().clone();
        t.glass.insert("backdrop".into(), Glass { blur: 18.0, opacity: 0.35, ..Default::default() });
        t.glass.insert("dialog".into(), Glass { blur: 24.0, opacity: 0.5, refraction: 10.0, edge: 18.0, rim: 0.6, dispersion: 0.25 });
        t
    }

    #[test]
    fn the_backdrop_survives_a_link_and_both_jsons() {
        let link: String = encode_gryt_theme(&frosted(), None).iter().map(|(k, v)| format!("{k}={v}&")).collect();
        assert_eq!(import_theme(&format!("?{link}")).unwrap().0.glass, frosted().glass);
        assert_eq!(import_theme(&theme_json(&frosted())).unwrap().0.glass, frosted().glass);
        let stored = serde_json::json!({"hue": {}, "dark": {}, "light": {}, "radius": {}, "glass": {"backdrop": {"blur": 18, "opacity": 0.35}, "dialog": {"blur": 24, "opacity": 0.5, "refraction": 10, "edge": 18, "rim": 0.6, "dispersion": 0.25}}});
        assert_eq!(theme_from_json(&stored).unwrap().glass, frosted().glass);
    }

    #[test]
    fn a_backdrop_out_of_range_or_unknown_is_dropped() {
        assert!(import_theme(r#"{"glass": {"backdrop": {"blur": 500, "opacity": 0.5}}}"#).is_err());
        assert!(import_theme(r#"{"glass": {"window": {"blur": 10, "opacity": 0.5}}}"#).is_err());
        assert!(import_theme(r#"{"glass": {"dialog": {"blur": 10, "opacity": 0.5, "rim": 2}}}"#).is_err());
        assert!(import_theme(r#"{"glass": {"dialog": {"blur": 10, "opacity": 0.5, "dispersion": 0.5}}}"#).is_err());
        assert!(gryt_theme().glass.is_empty());
    }

    #[test]
    fn the_look_survives_a_link_and_both_jsons_and_only_known_ones_load() {
        let t = crate::theme::presets::preset("cupertino").unwrap().theme.clone();
        assert_eq!(t.look.as_deref(), Some("cupertino"));
        let link: String = encode_gryt_theme(&t, None).iter().map(|(k, v)| format!("{k}={v}&")).collect();
        assert_eq!(import_theme(&format!("?{link}")).unwrap().0.look, t.look);
        assert_eq!(import_theme(&theme_json(&t)).unwrap().0.look, t.look);
        assert!(import_theme(r#"{"look": "aqua"}"#).is_err());
        assert_eq!(gryt_theme().look, None);
    }

    #[test]
    fn sizes_survive_a_link_and_both_jsons_and_bad_ones_drop() {
        let t = crate::theme::presets::preset("cupertino").unwrap().theme.clone();
        assert_eq!(t.sizes.get("row"), Some(&32.0));
        let link: String = encode_gryt_theme(&t, None).iter().map(|(k, v)| format!("{k}={v}&")).collect();
        assert_eq!(import_theme(&format!("?{link}")).unwrap().0.sizes, t.sizes);
        assert_eq!(import_theme(&theme_json(&t)).unwrap().0.sizes, t.sizes);
        let stored = serde_json::json!({"hue": {}, "dark": {}, "light": {}, "radius": {}, "sizes": {"row": 30, "selection": 2, "width": 4}});
        assert_eq!(theme_from_json(&stored).unwrap().sizes, [("row".to_string(), 30.0)].into());
        assert!(import_theme(r#"{"sizes": {"row": 500}}"#).is_err());
    }
}
