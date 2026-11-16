//! `ServerPluginsModal.tsx` with `pluginCapabilityWording.ts`, and the
//! announced-plugin parsing from `registerServerSocketEvents.ts`. Then
//! `PluginPanels.tsx` with `pluginPanels.ts` and `readPanel` from
//! `workerProtocol.ts`.

use serde_json::Value;
use std::collections::BTreeMap;

/// A plugin a server says it runs, as it describes itself. No version, on
/// the server's side: a version number narrows an attack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Announced {
    pub id: String,
    pub name: String,
    pub author: Option<String>,
    pub description: Option<String>,
    pub homepage: Option<String>,
    pub capabilities: Vec<String>,
}

fn opt_str(v: &Value, k: &str) -> Option<String> {
    v.get(k).and_then(Value::as_str).map(str::to_string)
}

/// `server_info.plugins`, as the client takes it. A server too old to say
/// sends nothing, which is an empty list.
pub fn announced(plugins: &Value) -> Vec<Announced> {
    let Some(list) = plugins.as_array() else { return Vec::new() };
    list.iter()
        .filter_map(|p| {
            let id = p.get("id")?.as_str()?.to_string();
            let homepage = opt_str(p, "homepage").filter(|h| {
                let lower = h.get(..8).unwrap_or(h).to_ascii_lowercase();
                lower.starts_with("https://") || lower.starts_with("http://")
            });
            Some(Announced {
                name: opt_str(p, "name").unwrap_or_else(|| id.clone()),
                id,
                author: opt_str(p, "author"),
                description: opt_str(p, "description"),
                homepage,
                capabilities: p
                    .get("capabilities")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(|c| c.as_str().map(str::to_string)).collect())
                    .unwrap_or_default(),
            })
        })
        .collect()
}

/// `describeCapability`. One this build doesn't know is shown, not hidden.
pub fn describe_capability(c: &str) -> String {
    match c {
        "messages:read" => "Reads every message you send in a channel".into(),
        "members:read" => "Sees when you join or leave, and the invite you used".into(),
        "moderation" => "Can kick you, ban you, and delete your messages".into(),
        "messaging" => "Talks to a copy of itself in people's Gryt apps".into(),
        other => format!("{other} \u{2014} this Gryt is too old to say what that means"),
    }
}

pub fn describe_capabilities(caps: &[String]) -> Vec<String> {
    caps.iter().map(|c| c.trim()).filter(|c| !c.is_empty()).map(describe_capability).collect()
}

/// `missingHalves`: the ones that talk to a copy of themselves in the app,
/// with no copy installed here.
pub fn missing_halves<'a>(plugins: &'a [Announced], installed: &[&str]) -> Vec<&'a Announced> {
    plugins
        .iter()
        .filter(|p| p.capabilities.iter().any(|c| c == "messaging") && !installed.contains(&p.id.as_str()))
        .collect()
}

pub fn title(host: &str) -> String {
    format!("What {} runs", if host.is_empty() { "this server" } else { host })
}

pub const INTRO: &str =
    "Plugins run inside the server, so they see what goes through it. Whoever runs this server chose these.";
pub const NOTHING_NAMED: &str = "This server has not named any plugins.";
pub const MISSING_BODY: &str =
    "Everything here works without them. You will just not see whatever they add.";
pub const NOT_INSTALLED: &str = " \u{b7} not installed here";
pub const ASKED_NOTHING: &str = "Asked for nothing, so it only sees what the server tells it.";
pub const NO_ADDRESS: &str = "Whoever runs the server knows where this came from.";

pub fn missing_heading(n: usize) -> String {
    if n == 1 {
        "One of these has a part you do not have".into()
    } else {
        format!("{n} of these have parts you do not have")
    }
}

pub fn link_label(missing: bool) -> &'static str {
    if missing { "Where to get it" } else { "Read about it" }
}

/* ── What a plugin may draw ─────────────────────────────────────────── */

pub const MAX_PANEL_TITLE: usize = 48;
pub const MAX_PANEL_ROWS: usize = 20;
pub const MAX_PANEL_LABEL: usize = 48;
pub const MAX_PANEL_VALUE: usize = 64;
pub const NOTHING_TO_SHOW: &str = "Nothing to show.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub label: String,
    pub value: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Panel {
    pub title: String,
    pub rows: Vec<Row>,
}

/// The control characters `readPanel` strips, bidi overrides included: a
/// right-to-left override makes a row render as another.
fn is_control(c: char) -> bool {
    matches!(c as u32,
        0x00..=0x1f | 0x7f..=0x9f | 0x200e | 0x200f | 0x202a..=0x202e | 0x2066..=0x2069)
}

/// `readText`: stripped, trimmed, cut to `max` UTF-16 units, or nothing.
fn read_text(v: Option<&Value>, max: usize) -> Option<String> {
    let clean: String = v?.as_str()?.chars().filter(|c| !is_control(*c)).collect();
    let clean = clean.trim();
    if clean.is_empty() {
        return None;
    }
    let mut used = 0;
    let end = clean
        .char_indices()
        .find(|(_, ch)| {
            used += ch.len_utf16();
            used > max
        })
        .map_or(clean.len(), |(i, _)| i);
    Some(clean[..end].to_string())
}

/// `readPanel`. Everything here came from a plugin, and its data usually from
/// somebody else's client.
pub fn read_panel(v: &Value) -> Result<Panel, &'static str> {
    let Some(obj) = v.as_object() else {
        return Err("a panel is an object with a title and rows");
    };
    let title = read_text(obj.get("title"), MAX_PANEL_TITLE).ok_or("title has to be a non-empty string")?;
    let rows = obj.get("rows").and_then(Value::as_array).ok_or("rows has to be an array")?;
    let rows = rows
        .iter()
        .take(MAX_PANEL_ROWS)
        .filter_map(|r| {
            let r = r.as_object()?;
            Some(Row {
                label: read_text(r.get("label"), MAX_PANEL_LABEL)?,
                value: read_text(r.get("value"), MAX_PANEL_VALUE),
            })
        })
        .collect();
    Ok(Panel { title, rows })
}

/// `pluginPanels.ts`: one panel per addon, replaced rather than stacked, and
/// drawn in addon-id order.
#[derive(Debug, Clone, Default)]
pub struct Panels(BTreeMap<String, (String, Panel)>);

impl Panels {
    pub fn show(&mut self, addon_id: &str, addon_name: &str, panel: Panel) {
        self.0.insert(addon_id.to_string(), (addon_name.to_string(), panel));
    }

    pub fn hide(&mut self, addon_id: &str) {
        self.0.remove(addon_id);
    }

    pub fn forget(&mut self) {
        self.0.clear();
    }

    /// `(addon id, addon name, panel)`, sorted by id.
    pub fn shown(&self) -> impl Iterator<Item = (&str, &str, &Panel)> {
        self.0.iter().map(|(id, (name, p))| (id.as_str(), name.as_str(), p))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn announced_plugins_are_read_carefully() {
        let got = announced(&json!([
            { "id": "dice", "name": "Dice", "author": "Kari", "homepage": "HTTPS://dice.example",
              "capabilities": ["messages:read", 4, "messaging"] },
            { "id": "old" },
            { "id": "bad-link", "homepage": "javascript:alert(1)" },
            { "name": "no id" },
        ]));
        assert_eq!(got.len(), 3);
        assert_eq!(got[0].homepage.as_deref(), Some("HTTPS://dice.example"));
        assert_eq!(got[0].capabilities, ["messages:read", "messaging"]);
        assert_eq!(got[1].name, "old");
        assert_eq!(got[2].homepage, None);
        assert!(announced(&Value::Null).is_empty());
    }

    #[test]
    fn capabilities_are_said_in_words_and_unknown_ones_shown() {
        let caps = vec!["moderation".to_string(), " ".into(), "files:write".into()];
        assert_eq!(
            describe_capabilities(&caps),
            [
                "Can kick you, ban you, and delete your messages".to_string(),
                "files:write \u{2014} this Gryt is too old to say what that means".into(),
            ]
        );
    }

    #[test]
    fn only_messaging_plugins_can_be_missing() {
        let ps = announced(&json!([
            { "id": "a", "capabilities": ["messaging"] },
            { "id": "b", "capabilities": ["messages:read"] },
            { "id": "c", "capabilities": ["messaging"] },
        ]));
        let missing: Vec<_> = missing_halves(&ps, &["c"]).into_iter().map(|p| p.id.as_str()).collect();
        assert_eq!(missing, ["a"]);
        assert_eq!(missing_heading(1), "One of these has a part you do not have");
        assert_eq!(missing_heading(3), "3 of these have parts you do not have");
    }

    #[test]
    fn the_title_falls_back() {
        assert_eq!(title("chat.example"), "What chat.example runs");
        assert_eq!(title(""), "What this server runs");
    }

    #[test]
    fn a_panel_is_stripped_and_capped() {
        let p = read_panel(&json!({
            "title": "  Scores\u{202e}  ",
            "rows": [
                { "label": "Kari", "value": "12" },
                { "label": "" },
                "not a row",
                { "label": "x".repeat(60), "value": 5 },
            ]
        }))
        .unwrap();
        assert_eq!(p.title, "Scores");
        assert_eq!(p.rows.len(), 2);
        assert_eq!(p.rows[0].value.as_deref(), Some("12"));
        assert_eq!(p.rows[1].label.len(), 48);
        assert_eq!(p.rows[1].value, None);
    }

    #[test]
    fn a_panel_needs_a_title_and_rows() {
        assert_eq!(read_panel(&json!([])), Err("a panel is an object with a title and rows"));
        assert_eq!(read_panel(&json!({ "rows": [] })), Err("title has to be a non-empty string"));
        assert_eq!(read_panel(&json!({ "title": "t" })), Err("rows has to be an array"));
        let many: Vec<_> = (0..30).map(|i| json!({ "label": format!("r{i}") })).collect();
        assert_eq!(read_panel(&json!({ "title": "t", "rows": many })).unwrap().rows.len(), 20);
    }

    #[test]
    fn panels_replace_and_sort_by_addon_id() {
        let mut s = Panels::default();
        let p = |t: &str| Panel { title: t.into(), rows: vec![] };
        s.show("zzz", "Z", p("one"));
        s.show("aaa", "A", p("two"));
        s.show("zzz", "Z", p("three"));
        let order: Vec<_> = s.shown().map(|(id, _, p)| (id, p.title.as_str())).collect();
        assert_eq!(order, [("aaa", "two"), ("zzz", "three")]);
        s.hide("aaa");
        s.forget();
        assert!(s.is_empty());
    }
}
