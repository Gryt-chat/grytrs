//! `manifest.ts` and `discoverPlugins`: what a plugin folder has to hold before anything is loaded.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Map, Value, json};

use crate::js;

/// `PLUGIN_CAPABILITIES`, in catalogue order.
pub const CAPABILITIES: [&str; 4] = ["messages:read", "members:read", "moderation", "messaging"];

#[derive(Debug, Clone, PartialEq)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub main: String,
    pub description: Option<String>,
    pub author: Option<String>,
    pub homepage: Option<String>,
    pub capabilities: Vec<&'static str>,
}

impl Manifest {
    /// What `announce` hands the join payload: no version, absent fields left out.
    pub fn announced(&self) -> Value {
        let mut o = Map::new();
        o.insert("id".into(), self.id.clone().into());
        o.insert("name".into(), self.name.clone().into());
        for (k, v) in [("author", &self.author), ("description", &self.description), ("homepage", &self.homepage)] {
            if let Some(v) = v {
                o.insert(k.into(), v.clone().into());
            }
        }
        o.insert("capabilities".into(), json!(self.capabilities));
        Value::Object(o)
    }
}

/// `declaredCapabilities`: unknown names dropped, deduplicated, in catalogue order.
fn declared(v: Option<&Value>) -> Vec<&'static str> {
    let Some(Value::Array(a)) = v else { return vec![] };
    CAPABILITIES.into_iter().filter(|c| a.iter().any(|e| e.as_str() == Some(*c))).collect()
}

static ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[a-z0-9][a-z0-9._-]{0,63}$").unwrap());
// JS `\w` is ASCII.
static VERSION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_.+-]{1,32}$").unwrap());

fn homepage(v: Option<&Value>) -> Option<String> {
    let raw = js::trim(v?.as_str()?);
    if raw.is_empty() || js::len(raw) > 300 {
        return None;
    }
    let url = url::Url::parse(raw).ok()?;
    matches!(url.scheme(), "http" | "https").then(|| url.to_string())
}

fn str_field(o: &Map<String, Value>, field: &str) -> Option<String> {
    o.get(field).and_then(Value::as_str).map(js::trim).filter(|s| !s.is_empty()).map(str::to_string)
}

fn quoted(s: &str) -> String {
    serde_json::to_string(s).unwrap()
}

/// `readManifest`, with the same reasons, since the operator reads them to know which field to fix.
pub fn read(raw: &Value) -> Result<Manifest, String> {
    let Value::Object(o) = raw else { return Err("manifest.json is not an object".into()) };
    let id = str_field(o, "id").ok_or("id is missing")?;
    if !ID.is_match(&id) {
        return Err(format!("id {} must be lower case letters, digits, dot, dash or underscore, starting with a letter or digit", quoted(&id)));
    }
    let name = str_field(o, "name").ok_or("name is missing")?;
    let version = str_field(o, "version").ok_or("version is missing")?;
    if !VERSION.is_match(&version) {
        return Err(format!("version {} is not a short printable string", quoted(&version)));
    }
    let main = str_field(o, "main").ok_or("main is missing")?;
    if main.contains("..") || main.starts_with('/') || main.starts_with('\\') {
        return Err(format!("main {} must stay inside the plugin folder", quoted(&main)));
    }
    Ok(Manifest {
        id,
        name,
        version,
        main,
        description: str_field(o, "description").map(|s| js::slice(&s, 200).to_string()),
        author: str_field(o, "author").map(|s| js::slice(&s, 80).to_string()),
        homepage: homepage(o.get("homepage")),
        capabilities: declared(o.get("capabilities")),
    })
}

pub struct Found {
    pub manifest: Manifest,
    pub entry: PathBuf,
}

/// `discoverPlugins`: folders in name order, and why each one that isn't a plugin was skipped.
pub fn discover(dir: &Path) -> (Vec<Found>, Vec<(String, String)>) {
    let (mut found, mut rejected) = (Vec::<Found>::new(), vec![]);
    let Ok(entries) = std::fs::read_dir(dir) else { return (found, rejected) };
    let mut names: Vec<String> = entries.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    for name in names {
        let folder = dir.join(&name);
        if !std::fs::metadata(&folder).is_ok_and(|m| m.is_dir()) {
            continue;
        }
        let raw = match std::fs::read_to_string(folder.join("manifest.json")) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err("no manifest.json".to_string()),
            Err(e) => Err(format!("manifest.json could not be read: {e}")),
            Ok(text) => serde_json::from_str::<Value>(&text).map_err(|e| format!("manifest.json could not be read: {e}")),
        };
        let manifest = match raw.and_then(|v| read(&v)) {
            Ok(m) => m,
            Err(reason) => {
                rejected.push((name, reason));
                continue;
            }
        };
        let entry = folder.join(&manifest.main);
        if !entry.starts_with(&folder) {
            rejected.push((name, "main resolves outside the plugin folder".into()));
            continue;
        }
        if let Some(clash) = found.iter().find(|p| p.manifest.id == manifest.id) {
            let clash = clash.entry.parent().and_then(|f| f.file_name()).map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
            rejected.push((name, format!("id {} is already used by {clash}", manifest.id)));
            continue;
        }
        found.push(Found { manifest, entry });
    }
    (found, rejected)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `manifest_corpus.json` is `readManifest` run by the TS server on each input.
    #[test]
    fn manifests_read_as_ts_reads_them() {
        let corpus: Vec<Value> = serde_json::from_str(include_str!("manifest_corpus.json")).unwrap();
        for case in corpus {
            let got = match read(&case["input"]) {
                Ok(m) => {
                    let mut o = json!({
                        "id": m.id, "name": m.name, "version": m.version, "main": m.main,
                        "description": m.description, "author": m.author, "homepage": m.homepage, "capabilities": m.capabilities,
                    });
                    o.as_object_mut().unwrap().retain(|_, v| !v.is_null());
                    json!({ "ok": true, "manifest": o })
                }
                Err(reason) => json!({ "ok": false, "reason": reason }),
            };
            assert_eq!(got, case["output"], "{}", case["input"]);
        }
    }

    #[test]
    fn discovery_skips_and_names_what_it_skips() {
        let dir = std::env::temp_dir().join(format!("gryt-plugins-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let put = |folder: &str, manifest: &str| {
            std::fs::create_dir_all(dir.join(folder)).unwrap();
            std::fs::write(dir.join(folder).join("manifest.json"), manifest).unwrap();
        };
        put("a", r#"{"id":"same","name":"A","version":"1","main":"a.wasm"}"#);
        put("b", r#"{"id":"same","name":"B","version":"1","main":"b.wasm"}"#);
        put("c", r#"{"id":"c","name":"C","version":"1"}"#);
        std::fs::create_dir_all(dir.join("d")).unwrap();
        std::fs::write(dir.join("file.txt"), "").unwrap();
        let (found, rejected) = discover(&dir);
        assert_eq!(found.iter().map(|f| f.manifest.name.as_str()).collect::<Vec<_>>(), ["A"]);
        assert_eq!(found[0].entry, dir.join("a").join("a.wasm"));
        assert_eq!(
            rejected,
            [("b".into(), "id same is already used by a".into()), ("c".into(), "main is missing".into()), ("d".into(), "no manifest.json".into())]
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
