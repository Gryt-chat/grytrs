//! `src/admin/setIcon.ts`: the owner's icon upload, from a file on disk.

use super::consola;

const USAGE: &str = "Set the server icon from a PNG, JPEG or WebP file, the same way the owner's upload does.

Usage:
  node dist/admin/setIcon.js --file /path/to/icon.png";

/// Eight seconds at 60fps, as in `server_icon.rs`.
const MAX_FRAMES: u64 = 480;
const INVALID: &str = "Could not process image. Please upload a valid PNG/JPEG/WebP/GIF/AVIF under the size limit.";

pub fn main(args: &[String]) -> i32 {
    let file = args.iter().position(|a| a == "--file").and_then(|i| args.get(i + 1)).filter(|f| !f.is_empty());
    if file.is_none() || args.iter().any(|a| a == "--help" || a == "-h") {
        println!("{USAGE}");
        return if file.is_some() { 0 } else { 2 };
    }
    if crate::storage::disabled() {
        consola::error("Uploads are turned off on this server, so it can't store an icon.");
        return 1;
    }
    match run(file.unwrap()) {
        Ok(key) => {
            consola::success(&format!("Icon updated {}", consola::object(&[("key", consola::Val::Str(key))])));
            0
        }
        Err(e) => {
            consola::error(&e);
            1
        }
    }
}

/// `setIcon` and `saveRasterServerIcon`. shortcut: always re-encoded in-process, never through the image worker, since there's no server running to settle its job.
fn run(file: &str) -> Result<String, String> {
    let data_dir = super::data_dir();
    let db = super::open().map_err(|e| format!("Failed to set the icon {e}"))?;
    let body = std::fs::read(file).map_err(|e| format!("Failed to set the icon {}", node_error(&e, file)))?;
    let mime = crate::upload_post::sniff(&body).filter(|m| matches!(*m, "image/png" | "image/jpeg" | "image/webp")).ok_or("Not a PNG, JPEG or WebP file")?;
    let now = crate::time::now_ms();
    let cfg = crate::db::members::create_server_config_if_not_exists(&db, now).map_err(|e| e.to_string())?;
    let animated = mime == "image/webp";
    let frames = crate::image_check::validate(&body, animated)?.pages.unwrap_or(1);
    if animated && frames > MAX_FRAMES {
        return Err(format!("This icon has {frames} frames and the limit is {MAX_FRAMES} — about {} seconds at 60fps. Shorten it or lower its frame rate and upload it again.", MAX_FRAMES / 60));
    }
    let out = crate::picture::server_icon(&body, animated).map_err(|_| INVALID)?;
    let (stored, ext) = if animated { ("image/webp", "webp") } else { ("image/avif", "avif") };
    let key = format!("server-icons/admin/{}.{ext}", crate::db::members::random_uuid());
    crate::upload_post::put_bytes(&data_dir, &key, &out, stored).map_err(|e| format!("Icon upload failed: {e}"))?;
    db.execute("UPDATE server_config SET updated_at = ?, icon_url = ?, is_configured = ? WHERE id = ?", rusqlite::params![crate::time::iso_now(), key, 1, crate::db::members::SERVER_CONFIG_ID]).map_err(|e| e.to_string())?;
    if let Some(prev) = cfg.icon_url.filter(|k| !k.is_empty()) {
        let _ = crate::storage::remove(&data_dir, &prev);
    }
    crate::moderation::audit(&db, None, "icon_update", Some(&key), None);
    Ok(key)
}

/// Node's `readFileSync` messages for the two failures that happen; the stack trace after it isn't copied.
fn node_error(e: &std::io::Error, file: &str) -> String {
    match e.kind() {
        std::io::ErrorKind::NotFound => format!("ENOENT: no such file or directory, open '{file}'"),
        std::io::ErrorKind::IsADirectory => "EISDIR: illegal operation on a directory, read".into(),
        _ => e.to_string(),
    }
}
