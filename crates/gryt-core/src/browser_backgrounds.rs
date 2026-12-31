use serde_json::Value;

use crate::http::{Body, boundary, multipart, send_patient};
use crate::lang::{Msg, msg, tr};
use crate::links::PalettePoint;

const UNREACHED: Msg = msg("Couldn\u{2019}t reach the server.");
const SLOW: Msg = msg("The server is still working on it. The pictures show up as they\u{2019}re ready.");
const SILENT: Msg = msg("The server didn\u{2019}t answer. Try again in a moment.");
const TYPES: [(&str, &str); 6] = [("png", "image/png"), ("jpg", "image/jpeg"), ("jpeg", "image/jpeg"), ("webp", "image/webp"), ("avif", "image/avif"), ("zip", "application/zip")];

// Where the packs are made, and where anybody can add to them.
pub const REPO: &str = "https://github.com/Gryt-chat/backgrounds";

#[derive(Debug, Clone, PartialEq)]
pub struct Background {
    pub id: String,
    pub file_id: String,
    pub name: String,
    pub group: String,
    pub palette: Vec<PalettePoint>,
}

// A set of pictures the server can fetch by itself.
#[derive(Debug, Clone, PartialEq)]
pub struct Pack {
    pub id: String,
    pub name: String,
    // The group and name of each picture, in the pack's own order.
    pub pictures: Vec<(String, String)>,
    pub cover: Vec<u8>,
}

impl Pack {
    // What the server has of it.
    pub fn have<'a>(&self, all: &'a [Background]) -> Vec<&'a Background> {
        all.iter().filter(|b| self.pictures.iter().any(|(g, n)| *g == b.group && *n == b.name)).collect()
    }
}

fn picture_of(v: &Value) -> Vec<u8> {
    use base64::Engine as _;
    v.as_str().and_then(|d| base64::engine::general_purpose::STANDARD.decode(d).ok()).unwrap_or_default()
}

pub fn read_packs(v: &Value) -> Vec<Pack> {
    let pictures = |p: &Value| p["pictures"].as_array().into_iter().flatten().filter_map(|x| Some((x[0].as_str()?.into(), x[1].as_str()?.into()))).collect();
    let one = |p: &Value| Some(Pack { id: p["id"].as_str()?.into(), name: p["name"].as_str()?.into(), pictures: pictures(p), cover: picture_of(&p["cover"]) });
    v["packs"].as_array().into_iter().flatten().filter_map(one).collect()
}

// Those that came with no pack.
pub fn own<'a>(all: &'a [Background], packs: &[Pack]) -> Vec<&'a Background> {
    all.iter().filter(|b| !packs.iter().any(|p| p.pictures.iter().any(|(g, n)| *g == b.group && *n == b.name))).collect()
}

// How many pictures were added and how many weren't, or what the server said instead.
pub fn outcome(status: u16, v: &Value) -> Result<(usize, usize), String> {
    match v["results"].as_array() {
        Some(all) => {
            let good = all.iter().filter(|r| r["ok"] == true).count();
            Ok((good, all.len() - good))
        }
        None if status == 413 => Err(tr(msg("That file is too big. A picture can be 10 MB, and a zip 200 MB.")).into()),
        None => Err(match v["message"].as_str().filter(|m| !m.is_empty()) {
            Some(said) => crate::lang::server(said),
            // What a proxy in front of the server says when it's tired of waiting.
            None if [408, 504, 524].contains(&status) => tr(SLOW).into(),
            None if [502, 503, 520, 521, 522, 523].contains(&status) => tr(SILENT).into(),
            None => crate::trf!("The server couldn\u{2019}t add the pictures (error {status}).", status = status),
        }),
    }
}

// The pictures in the order they came, by group. Those without one are last.
pub fn groups<'a>(all: &[&'a Background]) -> Vec<(&'a str, Vec<&'a Background>)> {
    let mut out: Vec<(&str, Vec<&Background>)> = vec![];
    for b in all.iter().copied() {
        match out.iter_mut().find(|(g, _)| *g == b.group) {
            Some((_, list)) => list.push(b),
            None => out.push((&b.group, vec![b])),
        }
    }
    out.sort_by_key(|(g, _)| g.is_empty());
    out
}

async fn ask(method: &str, url: &str, token: &str, body: &Body<'_>) -> Result<(usize, usize), String> {
    let auth = format!("Bearer {token}");
    let r = send_patient(method, url, 256 * 1024, body, &[("Authorization", &auth)]).await.map_err(|_| tr(UNREACHED).to_string())?;
    outcome(r.status, &serde_json::from_slice(&r.body).unwrap_or_default())
}

pub fn mime_of(name: &str) -> Option<&'static str> {
    let end = name.rsplit_once('.')?.1.to_ascii_lowercase();
    TYPES.iter().find(|(e, _)| *e == end).map(|t| t.1)
}

pub async fn upload(base: &str, token: &str, name: &str, bytes: &[u8]) -> Result<(usize, usize), String> {
    let Some(mime) = mime_of(name) else { return Ok((0, 1)) };
    let edge = boundary();
    let name: String = name.chars().filter(|c| !c.is_control() && !['"', '\\'].contains(c)).collect();
    let form = multipart(&[], "file", &name, mime, bytes, &edge);
    ask("POST", &format!("{base}/api/browser/backgrounds"), token, &Body { content_type: &format!("multipart/form-data; boundary={edge}"), bytes: &form }).await
}

// All of it, or only the picture at one place in it.
pub async fn add_pack(base: &str, token: &str, id: &str, only: Option<usize>) -> Result<(usize, usize), String> {
    let only = only.map(|n| format!("?only={n}")).unwrap_or_default();
    ask("POST", &format!("{base}/api/browser/backgrounds/packs/{id}{only}"), token, &Body { content_type: "application/json", bytes: b"{}" }).await
}

async fn told(url: String, token: &str) -> Option<Value> {
    let got = crate::http::get_with(&url, 8 * 1024 * 1024, Some(token)).await.ok()?;
    if got.status == 200 { serde_json::from_slice(&got.body).ok() } else { None }
}

pub async fn packs(base: &str, token: &str) -> Option<Vec<Pack>> {
    told(format!("{base}/api/browser/backgrounds/packs"), token).await.map(|v| read_packs(&v))
}

// A small copy of each picture in a pack, in its own order.
pub async fn looks(base: &str, token: &str, pack: &str) -> Option<Vec<Vec<u8>>> {
    let v = told(format!("{base}/api/browser/backgrounds/packs/{pack}"), token).await?;
    Some(v["pictures"].as_array()?.iter().map(|p| picture_of(&p["data"])).collect())
}

// An empty list means the server has none of its own, so the app shows the ones it ships with.
pub fn parse(v: &Value) -> Vec<Background> {
    let Some(items) = v.as_array() else { return Vec::new() };
    items
        .iter()
        .filter_map(|b| {
            let s = |k: &str| b.get(k).and_then(Value::as_str).map(String::from);
            Some(Background {
                id: s("id")?,
                file_id: s("fileId")?,
                name: s("name").unwrap_or_default(),
                group: s("group").unwrap_or_default(),
                palette: b.get("palette").map(|p| crate::links::read_palette_up_to(p, crate::channel_poster::PALETTE_MAX)).unwrap_or_default(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn groups_keep_their_order_and_the_loose_ones_are_last() {
        let one = |id: &str, group: &str| super::Background { id: id.into(), file_id: "f".into(), name: String::new(), group: group.into(), palette: vec![] };
        let all = [one("a", ""), one("b", "Winter"), one("c", "Spring"), one("d", "Winter")];
        let got: Vec<_> = super::groups(&all.iter().collect::<Vec<_>>()).into_iter().map(|(g, l)| (g, l.iter().map(|b| b.id.as_str()).collect::<String>())).collect();
        assert_eq!(got, [("Winter", "bd".to_string()), ("Spring", "c".into()), ("", "a".into())]);
    }

    #[test]
    fn an_answer_says_how_many_came_along() {
        use super::outcome;
        assert_eq!(outcome(201, &json!({ "results": [{ "ok": true }, { "ok": false, "error": "too_many" }, { "ok": true }] })), Ok((2, 1)));
        assert_eq!(outcome(409, &json!({ "error": "too_many", "message": "A server can have 100 backgrounds." })), Err("A server can have 100 backgrounds.".into()));
        assert!(outcome(413, &json!(null)).unwrap_err().contains("too big") && outcome(500, &json!({})).unwrap_err().contains("500"));
        assert!(outcome(524, &json!(null)).unwrap_err().contains("still working") && outcome(502, &json!(null)).unwrap_err().contains("answer"));
        assert_eq!((super::mime_of("/a/Mushroom.JPG"), super::mime_of("a.gif"), super::mime_of("jpg")), (Some("image/jpeg"), None, None));
    }

    #[test]
    fn a_packs_pictures_are_known_by_group_and_name() {
        let packs = super::read_packs(&json!({ "packs": [{ "id": "gryt-city", "name": "Gryt City", "pictures": [["Winter", "Snow Owl"], ["Spring", "First Crocus"]], "cover": "aGk=" }, { "name": "no id" }] }));
        assert_eq!((packs.len(), packs[0].cover.as_slice()), (1, &b"hi"[..]));
        let one = |id: &str, group: &str, name: &str| super::Background { id: id.into(), file_id: "f".into(), name: name.into(), group: group.into(), palette: vec![] };
        let all = [one("a", "Winter", "Snow Owl"), one("b", "", "Snow Owl")];
        let ids = |l: Vec<&super::Background>| l.iter().map(|b| b.id.clone()).collect::<String>();
        assert_eq!((ids(packs[0].have(&all)), ids(super::own(&all, &packs))), ("a".into(), "b".into()));
    }

    #[test]
    fn a_background_needs_an_id_and_a_file() {
        let got = super::parse(&json!([
            { "id": "a", "fileId": "f", "name": "Mushroom Walk", "group": "Autumn", "palette": [{ "x": 0.5, "y": 0.5, "color": "#a1b2c3" }] },
            { "id": "b", "name": "no file" },
            { "id": "c", "fileId": "g", "palette": null },
        ]));
        assert_eq!(got.len(), 2);
        assert_eq!((got[0].name.as_str(), got[0].group.as_str(), got[0].palette.len()), ("Mushroom Walk", "Autumn", 1));
        assert_eq!((got[1].name.as_str(), got[1].palette.len()), ("", 0));
        assert!(super::parse(&json!({})).is_empty());
    }
}
