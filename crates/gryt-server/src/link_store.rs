use std::sync::atomic::Ordering;

use gryt_image_worker::reencode::{Use, reencode};
use rusqlite::{Connection, OptionalExtension};
use serde_json::{Map, Value};

use crate::http::State;

pub(crate) const STALE_MS: i64 = 7 * 24 * 3600 * 1000;
// Viewing a stale preview refetches it, so this many days without a refetch means nobody has looked.
pub(crate) const UNSEEN_MS: i64 = 90 * 24 * 3600 * 1000;
const MAX_BYTES: u64 = 64 * 1024 * 1024;
const MAX_CARDS: i64 = 5_000;
const MAX_TEXT: usize = 1_000;
const MAX_DESCRIPTION: usize = 4_000;
const MAX_LINK: usize = 4_096;

pub(crate) struct Image {
    pub id: String,
    pub key: String,
    pub mime: String,
}

pub(crate) fn fetched_at(db: &Connection, url: &str) -> Option<i64> {
    db.query_row("SELECT fetched_at FROM link_previews WHERE url = ?", [url], |r| r.get(0)).ok()
}

pub(crate) fn load(state: &State, url: &str) -> Option<(Map<String, Value>, i64)> {
    let db = state.db.as_ref()?.lock().unwrap();
    let (card, at): (String, i64) = db.query_row("SELECT card, fetched_at FROM link_previews WHERE url = ?", [url], |r| Ok((r.get(0)?, r.get(1)?))).ok()?;
    Some((serde_json::from_str::<Value>(&card).ok()?.as_object()?.clone(), at))
}

// Sites write whole articles into these; an app shows a few lines.
pub(crate) fn shorten(card: &mut Map<String, Value>) {
    for (k, v) in card.iter_mut() {
        let Value::String(s) = v else { continue };
        match k.as_str() {
            "url" => {}
            "image" | "favicon" | "oembedUrl" if s.len() > MAX_LINK => *v = Value::Null,
            "image" | "favicon" | "oembedUrl" => {}
            _ => {
                if let Some((end, _)) = s.char_indices().nth(if k == "description" { MAX_DESCRIPTION } else { MAX_TEXT }) {
                    s.truncate(end);
                    s.push('…');
                }
            }
        }
    }
}

pub(crate) fn save(state: &State, url: &str, card: &Map<String, Value>, image: Option<&Image>) {
    let Some(db) = &state.db else { return };
    let db = db.lock().unwrap();
    let old: Option<String> = db.query_row("SELECT image_key FROM link_previews WHERE url = ?", [url], |r| r.get(0)).ok().flatten();
    let saved = db.execute(
        "INSERT INTO link_previews (url, card, image_id, image_key, image_mime, fetched_at) VALUES (?, ?, ?, ?, ?, ?)
         ON CONFLICT(url) DO UPDATE SET card = excluded.card, image_id = excluded.image_id, image_key = excluded.image_key, image_mime = excluded.image_mime, fetched_at = excluded.fetched_at",
        rusqlite::params![url, Value::Object(card.clone()).to_string(), image.map(|i| &i.id), image.map(|i| &i.key), image.map(|i| &i.mime), crate::time::now_ms()],
    );
    if let Err(e) = saved {
        eprintln!("[link-preview] could not store {url} {e}");
        return;
    }
    if let Some(old) = old.filter(|k| Some(k) != image.map(|i| &i.key)) {
        drop_unused(&db, &state.cfg.data_dir, &old);
    }
    if let Err(e) = cap_cards(&db, &state.cfg.data_dir, MAX_CARDS) {
        eprintln!("[link-preview] card cap failed {e}");
    }
    if image.is_some()
        && let Err(e) = cap(&db, &state.cfg.data_dir, MAX_BYTES)
    {
        eprintln!("[link-preview] cap failed {e}");
    }
}

// Sizes come from the files, so pictures stored before the cap count too; the newest-seen stay.
fn cap(db: &Connection, data_dir: &std::path::Path, max: u64) -> rusqlite::Result<usize> {
    let keys: Vec<String> = db.prepare("SELECT image_key FROM link_previews WHERE image_key IS NOT NULL GROUP BY image_key ORDER BY MAX(fetched_at) DESC")?.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
    let mut total = 0;
    let mut gone = 0;
    for key in keys {
        total += std::fs::metadata(crate::storage::path(data_dir, &key)).map_or(0, |m| m.len());
        if total > max {
            db.execute("UPDATE link_previews SET image_id = NULL, image_key = NULL, image_mime = NULL WHERE image_key = ?", [&key])?;
            if let Err(e) = crate::storage::remove(data_dir, &key) {
                eprintln!("[link-preview] could not remove {key} {e}");
            }
            gone += 1;
        }
    }
    Ok(gone)
}

fn drop_unused(db: &Connection, data_dir: &std::path::Path, key: &str) {
    if db.query_row("SELECT 1 FROM link_previews WHERE image_key = ?", [key], |_| Ok(())).is_err()
        && let Err(e) = crate::storage::remove(data_dir, key)
    {
        eprintln!("[link-preview] could not remove {key} {e}");
    }
}

pub(crate) fn prune(db: &Connection, data_dir: &std::path::Path, now: i64) -> rusqlite::Result<usize> {
    fetched_before(db, data_dir, now - UNSEEN_MS)
}

fn cap_cards(db: &Connection, data_dir: &std::path::Path, max: i64) -> rusqlite::Result<usize> {
    let oldest_kept: Option<i64> = db.query_row("SELECT fetched_at FROM link_previews ORDER BY fetched_at DESC LIMIT 1 OFFSET ?", [max - 1], |r| r.get(0)).optional()?;
    oldest_kept.map_or(Ok(0), |at| fetched_before(db, data_dir, at))
}

fn fetched_before(db: &Connection, data_dir: &std::path::Path, cutoff: i64) -> rusqlite::Result<usize> {
    let keys: Vec<String> =
        db.prepare("SELECT image_key FROM link_previews WHERE fetched_at < ? AND image_key IS NOT NULL")?.query_map([cutoff], |r| r.get(0))?.collect::<Result<_, _>>()?;
    let gone = db.execute("DELETE FROM link_previews WHERE fetched_at < ?", [cutoff])?;
    for key in keys {
        drop_unused(db, data_dir, &key);
    }
    Ok(gone)
}

fn stored(state: &State, id: &str) -> Option<(Image, Map<String, Value>)> {
    let db = state.db.as_ref()?.lock().unwrap();
    let (key, mime, card): (String, String, String) =
        db.query_row("SELECT image_key, image_mime, card FROM link_previews WHERE image_id = ? AND image_key IS NOT NULL LIMIT 1", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).ok()?;
    let card = serde_json::from_str::<Value>(&card).ok()?.as_object()?.clone();
    crate::storage::path(&state.cfg.data_dir, &key).is_file().then(|| (Image { id: id.into(), key, mime }, card))
}

pub(crate) fn body(state: &State, id: &str) -> Option<(Vec<u8>, String)> {
    let (image, _) = stored(state, id)?;
    Some((std::fs::read(crate::storage::path(&state.cfg.data_dir, &image.key)).ok()?, image.mime))
}

struct Shrunk {
    body: Vec<u8>,
    mime: String,
    ext: String,
    width: Option<i64>,
    height: Option<i64>,
    palette: Option<Value>,
}

// Ok(None) means nothing here may decode it: no worker that knows previews, and no GRYT_ALLOW_UNJAILED_IMAGES.
async fn shrink(state: &State, bytes: &[u8], mime: &str) -> Result<Option<Shrunk>, String> {
    if crate::upload_post::PREVIEWS.load(Ordering::Relaxed) {
        let w = crate::upload_post::through_worker(state, bytes, mime, "link-previews").await?;
        let palette = w.palette.and_then(|p| serde_json::from_str(&p).ok());
        return Ok(Some(Shrunk { body: w.body, mime: w.mime, ext: w.ext, width: w.width, height: w.height, palette }));
    }
    if crate::image_check::in_process().is_err() {
        return Ok(None);
    }
    let bytes = bytes.to_vec();
    let out = tokio::task::spawn_blocking(move || {
        crate::image_check::validate(&bytes, false).map_err(String::from)?;
        std::panic::catch_unwind(|| reencode(&bytes, Use::Preview)).unwrap_or_else(|_| Err("could not decode".into()))
    })
    .await
    .map_err(|e| e.to_string())??;
    let palette = out.palette.as_deref().map(gryt_image_worker::colour::to_json);
    Ok(Some(Shrunk { body: out.body, mime: out.mime.into(), ext: out.ext.into(), width: Some(out.width.into()), height: Some(out.height.into()), palette }))
}

pub(crate) fn can_keep(state: &State) -> bool {
    !crate::storage::disabled() && state.db.is_some()
}

pub(crate) async fn keep(state: &State, card: &mut Map<String, Value>, id: &str, original: Option<(Vec<u8>, String)>) -> Option<Image> {
    if !can_keep(state) {
        return None;
    }
    if let Some((image, was)) = stored(state, id) {
        for k in ["imageWidth", "imageHeight", "imagePalette"] {
            card.insert(k.into(), was.get(k).cloned().unwrap_or(Value::Null));
        }
        return Some(image);
    }
    let (bytes, mime) = original?;
    let shrunk = match shrink(state, &bytes, &mime).await {
        Ok(Some(s)) => s,
        Ok(None) => {
            let ext = mime.rsplit(['/', '.', '-']).next().unwrap_or("bin").to_string();
            Shrunk { body: bytes, mime, ext, width: None, height: None, palette: None }
        }
        Err(e) => {
            eprintln!("[link-preview] image refused {id} {e}");
            return None;
        }
    };
    let key = format!("link-previews/{id}.{}", shrunk.ext);
    if let Err(e) = crate::upload_post::put_bytes(&state.cfg.data_dir, &key, &shrunk.body, &shrunk.mime) {
        eprintln!("[link-preview] could not store {key} {e}");
        return None;
    }
    if let (Some(w), Some(h)) = (shrunk.width, shrunk.height) {
        card.insert("imageWidth".into(), w.into());
        card.insert("imageHeight".into(), h.into());
    }
    card.insert("imagePalette".into(), shrunk.palette.unwrap_or(Value::Null));
    Some(Image { id: id.into(), key, mime: shrunk.mime })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn state(dir: &std::path::Path) -> State {
        let mut cfg = crate::Config::from_map(&Default::default());
        cfg.data_dir = dir.to_path_buf();
        State::new(cfg, Some(crate::db::open(dir).unwrap()))
    }

    #[tokio::test]
    async fn a_stored_card_and_image_outlive_the_server() {
        let dir = std::env::temp_dir().join(format!("gryt-link-store-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut png = Vec::new();
        image::RgbImage::from_fn(1920, 1080, |x, _| if x < 960 { image::Rgb([200, 20, 20]) } else { image::Rgb([20, 20, 200]) })
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        {
            let s = state(&dir);
            let mut card = Map::new();
            card.insert("title".into(), "A page".into());
            let image = keep(&s, &mut card, "lp-test", Some((png, "image/png".into()))).await.unwrap();
            assert_eq!((image.mime.as_str(), &card["imageWidth"], &card["imageHeight"]), ("image/avif", &json!(1280), &json!(720)));
            assert!(card["imagePalette"].as_array().is_some_and(|p| (2..=7).contains(&p.len())));
            save(&s, "https://example.com/a", &card, Some(&image));
        }
        let s = state(&dir);
        let (card, at) = load(&s, "https://example.com/a").unwrap();
        assert_eq!(card["title"], "A page");
        assert!(crate::time::now_ms() - at < STALE_MS);
        let (body, mime) = body(&s, "lp-test").unwrap();
        assert_eq!((mime.as_str(), image::guess_format(&body).unwrap()), ("image/avif", image::ImageFormat::Avif));
        let mut again = Map::new();
        keep(&s, &mut again, "lp-test", None).await.unwrap();
        assert_eq!(again["imagePalette"], card["imagePalette"]);
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_card_keeps_a_few_lines_of_text_and_the_newest_cards_stay() {
        let long = "å".repeat(9_000);
        let mut card = json!({ "url": long, "title": long, "description": long, "image": format!("https://example.com/{long}"), "favicon": "https://example.com/a.ico", "status": 200 }).as_object().unwrap().clone();
        shorten(&mut card);
        let len = |k: &str| card[k].as_str().unwrap().chars().count();
        assert_eq!((len("url"), len("title"), len("description")), (9_000, 1_001, 4_001));
        assert_eq!((&card["image"], &card["favicon"], &card["status"]), (&Value::Null, &json!("https://example.com/a.ico"), &json!(200)));

        let dir = std::env::temp_dir().join(format!("gryt-link-cards-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let s = state(&dir);
        for i in 0..5 {
            save(&s, &format!("https://example.com/{i}"), &card, None);
            s.db.as_ref().unwrap().lock().unwrap().execute("UPDATE link_previews SET fetched_at = ? WHERE url = ?", rusqlite::params![i, format!("https://example.com/{i}")]).unwrap();
        }
        let db = s.db.as_ref().unwrap().lock().unwrap();
        assert_eq!((cap_cards(&db, &dir, 5).unwrap(), cap_cards(&db, &dir, 2).unwrap()), (0, 3));
        assert!(fetched_at(&db, "https://example.com/3").is_some() && fetched_at(&db, "https://example.com/2").is_none());
        drop(db);
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn replaced_and_unseen_images_are_removed() {
        let dir = std::env::temp_dir().join(format!("gryt-link-prune-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let s = state(&dir);
        let file = |key: &str| crate::storage::path(&dir, key);
        let put = |id: &str| {
            let key = format!("link-previews/{id}.avif");
            crate::upload_post::put_bytes(&dir, &key, b"x", "image/avif").unwrap();
            Image { id: id.into(), key, mime: "image/avif".into() }
        };
        let (a, b, shared) = (put("a"), put("b"), put("shared"));
        save(&s, "https://example.com/one", &Map::new(), Some(&a));
        save(&s, "https://example.com/one", &Map::new(), Some(&b));
        assert!(!file(&a.key).exists() && file(&b.key).exists());
        save(&s, "https://example.com/old", &Map::new(), Some(&shared));
        save(&s, "https://example.com/new", &Map::new(), Some(&shared));
        let db = s.db.as_ref().unwrap().lock().unwrap();
        db.execute("UPDATE link_previews SET fetched_at = 0 WHERE url != 'https://example.com/new'", []).unwrap();
        assert_eq!(prune(&db, &dir, crate::time::now_ms()).unwrap(), 2);
        assert!(!file(&b.key).exists() && file(&shared.key).exists());
        drop(db);
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_least_recently_fetched_pictures_go_over_the_cap() {
        let dir = std::env::temp_dir().join(format!("gryt-link-cap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let s = state(&dir);
        let put = |id: &str| {
            let key = format!("link-previews/{id}.avif");
            crate::upload_post::put_bytes(&dir, &key, &[0; 10], "image/avif").unwrap();
            Image { id: id.into(), key, mime: "image/avif".into() }
        };
        let (old, mid, new) = (put("old"), put("mid"), put("new"));
        for (url, image) in [("https://example.com/old", &old), ("https://example.com/mid", &mid), ("https://example.com/new", &new), ("https://example.com/new2", &new)] {
            save(&s, url, &Map::new(), Some(image));
        }
        let db = s.db.as_ref().unwrap().lock().unwrap();
        for (i, url) in ["https://example.com/old", "https://example.com/mid", "https://example.com/new"].iter().enumerate() {
            db.execute("UPDATE link_previews SET fetched_at = ? WHERE url = ?", rusqlite::params![i as i64, url]).unwrap();
        }
        assert_eq!(cap(&db, &dir, 25).unwrap(), 1);
        assert!(!crate::storage::path(&dir, &old.key).exists() && crate::storage::path(&dir, &mid.key).exists());
        let refs: Vec<Option<String>> = db.prepare("SELECT image_key FROM link_previews ORDER BY url").unwrap().query_map([], |r| r.get(0)).unwrap().collect::<Result<_, _>>().unwrap();
        assert_eq!(refs, [Some(mid.key.clone()), Some(new.key.clone()), Some(new.key.clone()), None]);
        drop(db);
        assert!(body(&s, "old").is_none() && body(&s, "mid").is_some());
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
