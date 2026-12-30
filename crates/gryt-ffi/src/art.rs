use base64::Engine as _;
use gryt_core::owl_avatar::{face, Face};
use gryt_core::{owl, planets, qr};
use serde_json::{json, Value};

const OWL_SIZE: u32 = 256;
const OWL_URL: &str = "gryt-owl:/";
const MAX_PX: u64 = 1024;

// Where a person's picture is: the owl they designed, else what they uploaded, else the owl of their name.
pub fn avatar_url(nickname: &str, worn: Option<&str>, uploaded: Option<String>) -> Option<String> {
    let name = crate::previews::escape(nickname);
    Some(match face(uploaded, nickname, worn)? {
        Face::Uploaded(url) => url,
        Face::Designed { worn, .. } => format!("{OWL_URL}{name}/{worn}"),
        Face::Named(_) => format!("{OWL_URL}{name}"),
    })
}

// A tiny picture of the colours in a bigger one, stretched over its space until it's in.
pub fn blur(points: &[gryt_core::links::PalettePoint], w: u32, h: u32) -> Option<String> {
    if points.is_empty() {
        return None;
    }
    let (w, h) = gryt_core::palette_mesh::size(w, h);
    let size = resvg::tiny_skia::IntSize::from_wh(w, h)?;
    let pixmap = resvg::tiny_skia::Pixmap::from_vec(gryt_core::palette_mesh::mesh(points, w, h), size)?;
    Some(base64::engine::general_purpose::STANDARD.encode(pixmap.encode_png().ok()?))
}

// The PNG behind an avatar_url that is an owl, or behind a drawn banner.
pub fn owl_png(url: &str) -> Option<String> {
    if url.starts_with(crate::readme::SCENE_URL) {
        return crate::readme::scene_png(url);
    }
    if url.starts_with(crate::editors::SWATCH_URL) {
        return crate::editors::swatch_png(url);
    }
    let mut parts = url.strip_prefix(OWL_URL)?.split('/');
    let bytes = gryt_core::md_image::percent_decode(parts.next()?)?;
    owl(&json!({ "nickname": bytes, "worn": parts.next(), "px": 192 }))["png"].as_str().map(String::from)
}

pub fn owl(command: &Value) -> Value {
    let text = |key: &str| command.get(key).and_then(Value::as_str);
    let Some(nickname) = text("nickname") else { return json!({ "type": "error", "message": "owl needs a nickname" }) };
    let drawn = match face(None::<()>, nickname, text("worn")) {
        Some(Face::Designed { seed, worn }) => owl::decode_worn(Some(&worn)).map(|o| (owl::svg_with(&seed, OWL_SIZE, &o), owl::colour_with(&seed, &o))),
        Some(Face::Named(seed)) => Some((owl::svg(&seed, OWL_SIZE), owl::colour(&seed))),
        _ => None,
    };
    let (svg, colour) = drawn.unzip();
    let mut out = json!({ "type": "art", "kind": "owl", "key": nickname, "worn": text("worn"), "svg": svg, "colour": colour });
    add_png(&mut out, command);
    out
}

pub fn owl_colour(nickname: &str, worn: Option<&str>) -> String {
    match face(None::<()>, nickname, worn) {
        Some(Face::Designed { seed, worn }) => owl::decode_worn(Some(&worn)).map(|o| owl::colour_with(&seed, &o)),
        Some(Face::Named(seed)) => Some(owl::colour(&seed)),
        _ => None,
    }
    .unwrap_or_else(|| "#7c5cff".into())
}

pub fn planet(command: &Value) -> Value {
    let Some(name) = command.get("name").and_then(Value::as_str) else { return json!({ "type": "error", "message": "planet needs a name" }) };
    let mut out = json!({ "type": "art", "kind": "planet", "key": name, "svg": planets::svg(name) });
    add_png(&mut out, command);
    out
}

pub fn qr(command: &Value) -> Value {
    let Some(text) = command.get("text").and_then(Value::as_str).filter(|t| !t.is_empty()) else { return json!({ "type": "error", "message": "qr needs a text" }) };
    let svg = qr::encode(text, qr::Ecc::High).map(|q| qr::svg(&qr::art(&q, false), ""));
    let mut out = json!({ "type": "art", "kind": "qr", "key": text, "svg": svg });
    add_png(&mut out, command);
    out
}

fn add_png(out: &mut Value, command: &Value) {
    let (Some(px), Some(svg)) = (command.get("px").and_then(Value::as_u64).filter(|px| (1..=MAX_PX).contains(px)), out["svg"].as_str()) else { return };
    out["png"] = png(svg, px as u32).into();
}

pub fn png(svg: &str, px: u32) -> Option<String> {
    png_sized(svg, px, px)
}

pub fn png_sized(svg: &str, w: u32, h: u32) -> Option<String> {
    draw(svg, w, h, |iw, ih| resvg::tiny_skia::Transform::from_scale(w as f32 / iw, h as f32 / ih))
}

fn draw(svg: &str, w: u32, h: u32, place: impl Fn(f32, f32) -> resvg::tiny_skia::Transform) -> Option<String> {
    // Card patterns come from other people's profiles; usvg's default reads any path an href names.
    let options = resvg::usvg::Options {
        image_href_resolver: resvg::usvg::ImageHrefResolver {
            resolve_data: resvg::usvg::ImageHrefResolver::default_data_resolver(),
            resolve_string: Box::new(|_, _| None),
        },
        ..Default::default()
    };
    let tree = resvg::usvg::Tree::from_str(svg, &options).ok()?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(w, h)?;
    let size = tree.size();
    resvg::render(&tree, place(size.width(), size.height()), &mut pixmap.as_mut());
    Some(base64::engine::general_purpose::STANDARD.encode(pixmap.encode_png().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decoded(v: &Value) -> Vec<u8> {
        base64::engine::general_purpose::STANDARD.decode(v["png"].as_str().unwrap()).unwrap()
    }

    #[test]
    fn owls_are_the_ones_the_desktop_draws() {
        let named = owl(&json!({ "nickname": " Kari " }));
        assert_eq!(named["svg"], owl::svg("kari", OWL_SIZE));
        assert_eq!(named["colour"], owl::colour("kari"));
        assert!(named.get("png").is_none());
        let look = "afby----ciajac--------aa--cj------";
        let designed = owl(&json!({ "nickname": "Kari", "worn": look }));
        let o = owl::decode_worn(Some(look)).unwrap();
        assert_eq!(designed["svg"], owl::svg_with("kari", OWL_SIZE, &o));
        assert_eq!(owl(&json!({ "nickname": "Kari", "worn": "a" }))["svg"], named["svg"]);
        assert_eq!(owl(&json!({ "nickname": "  " }))["svg"], Value::Null);
        assert_eq!(owl(&json!({}))["type"], "error");
    }

    #[test]
    fn an_image_href_never_reads_a_local_file() {
        let red = png_sized("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 4 4'><rect width='4' height='4' fill='red'/></svg>", 4, 4).unwrap();
        let path = std::env::temp_dir().join("gryt-ffi-href-test.png");
        std::fs::write(&path, base64::engine::general_purpose::STANDARD.decode(&red).unwrap()).unwrap();
        let blank = png_sized("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 4 4'></svg>", 4, 4);
        let linked = png_sized(&format!("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 4 4'><image href='{}' width='4' height='4'/></svg>", path.display()), 4, 4);
        std::fs::remove_file(&path).ok();
        assert_eq!(linked, blank);
        let inline = png_sized(&format!("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 4 4'><image href='data:image/png;base64,{red}' width='4' height='4'/></svg>"), 4, 4);
        assert_ne!(inline, blank, "a data: URL still draws");
    }

    #[test]
    fn a_png_comes_back_at_the_size_asked_for() {
        for art in [owl(&json!({ "nickname": "Kari", "px": 64 })), planet(&json!({ "name": "Lan party", "px": 48 }))] {
            let png = decoded(&art);
            assert_eq!(&png[1..4], b"PNG");
            let px = art["kind"].as_str().map(|k| if k == "owl" { 64 } else { 48 }).unwrap();
            assert_eq!(u32::from_be_bytes(png[16..20].try_into().unwrap()), px);
        }
        assert!(planet(&json!({ "name": "x", "px": 5000 })).get("png").is_none());
        assert_eq!(planet(&json!({ "name": "Lan party" }))["svg"], planets::svg("Lan party"));
    }

    #[test]
    fn a_qr_is_cores_code_without_the_logo() {
        let art = qr(&json!({ "text": "gryt://link/abc", "px": 96 }));
        let code = qr::encode("gryt://link/abc", qr::Ecc::High).unwrap();
        assert_eq!(art["svg"], qr::svg(&qr::art(&code, false), ""));
        assert_eq!(&decoded(&art)[1..4], b"PNG");
        assert_eq!(qr(&json!({ "text": "" }))["type"], "error");
    }
}
