//! `GET /api/media/metadata` (`routes/mediaMetadata.ts`, `utils/remoteImageMetadata.ts`,
//! `utils/imageHeaderSize.ts`): a remote picture's type and size, read off its header.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

const TTL: Duration = Duration::from_secs(3600);
const CACHE_MAX: usize = 1000;
const READ_MAX: usize = 450_000;

/// Insertion order, so the oldest goes first when it's full, as a JS `Map` gives it.
static CACHE: Mutex<Vec<(String, Value, Instant)>> = Mutex::new(Vec::new());

/// `imageHeaderSize`: never a decode, since the bytes are a stranger's. Unknown formats are None.
pub(crate) fn header_size(b: &[u8]) -> Option<(u32, u32)> {
    let ok = |w: u32, h: u32| (w > 0 && h > 0 && w <= 65535 && h <= 65535).then_some((w, h));
    let be32 = |i: usize| u32::from_be_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    let le16 = |i: usize| u32::from(u16::from_le_bytes([b[i], b[i + 1]]));
    let be16 = |i: usize| u32::from(u16::from_be_bytes([b[i], b[i + 1]]));
    let le24 = |i: usize| u32::from(b[i]) | u32::from(b[i + 1]) << 8 | u32::from(b[i + 2]) << 16;
    if b.len() >= 24 && be32(0) == 0x8950_4e47 && &b[12..16] == b"IHDR" {
        return ok(be32(16), be32(20));
    }
    if b.len() >= 10 && &b[..4] == b"GIF8" {
        return ok(le16(6), le16(8));
    }
    if b.len() >= 30 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        return match &b[12..16] {
            b"VP8X" => ok(1 + le24(24), 1 + le24(27)),
            b"VP8 " if b[23] == 0x9d && b[24] == 0x01 && b[25] == 0x2a => ok(le16(26) & 0x3fff, le16(28) & 0x3fff),
            b"VP8L" if b[20] == 0x2f => {
                let bits = u32::from_le_bytes([b[21], b[22], b[23], b[24]]);
                ok((bits & 0x3fff) + 1, ((bits >> 14) & 0x3fff) + 1)
            }
            _ => None,
        };
    }
    if b.len() >= 4 && b[0] == 0xff && b[1] == 0xd8 {
        // The markers, walked to the first start-of-frame.
        let mut at = 2;
        while at + 9 < b.len() {
            if b[at] != 0xff {
                return None;
            }
            let marker = b[at + 1];
            if marker == 0xd8 || (0xd0..=0xd7).contains(&marker) || marker == 0x01 {
                at += 2;
                continue;
            }
            let length = be16(at + 2) as usize;
            if length < 2 {
                return None;
            }
            if (0xc0..=0xcf).contains(&marker) && ![0xc4, 0xc8, 0xcc].contains(&marker) {
                return ok(be16(at + 7), be16(at + 5));
            }
            at += 2 + length;
        }
    }
    None
}

/// `fetchRemoteImageMetadata`: cached an hour; anything that goes wrong is the empty answer.
pub(crate) async fn metadata(url: &str) -> Value {
    if let Some((_, v, _)) = CACHE.lock().unwrap().iter().find(|(u, _, at)| u == url && at.elapsed() < TTL) {
        return v.clone();
    }
    let empty = json!({ "url": url, "mime": null, "width": null, "height": null });
    let fetched = tokio::time::timeout(Duration::from_secs(6), crate::safe_fetch::get(url, "image/*", crate::safe_fetch::Limit::Cut(READ_MAX))).await;
    let Ok(Ok(reply)) = fetched else { return empty };
    let mime = reply.header("content-type").unwrap_or_default().to_lowercase();
    if !(200..300).contains(&reply.status) || !mime.starts_with("image/") {
        return empty;
    }
    let size = header_size(&reply.body);
    let data = json!({ "url": url, "mime": mime, "width": size.map(|s| s.0), "height": size.map(|s| s.1) });
    let mut cache = CACHE.lock().unwrap();
    cache.retain(|(u, _, at)| u != url && at.elapsed() < TTL * 2);
    if cache.len() >= CACHE_MAX {
        cache.remove(0);
    }
    cache.push((url.to_string(), data.clone(), Instant::now()));
    data
}

/// The route: token, `use_link_previews`, then the lookup.
pub(crate) async fn get(state: &crate::http::State, auth: Option<&str>, host: &str, query: Option<&str>) -> crate::http::Res {
    {
        let Some(db) = &state.db else { return crate::http::json(hyper::StatusCode::INTERNAL_SERVER_ERROR, &json!({ "error": "internal_error" })) };
        let db = db.lock().unwrap();
        let p = match crate::api::bearer(state, &db, auth, host) {
            Ok(p) => p,
            Err(res) => return res,
        };
        if let Err(res) = crate::api::may(&db, &p, "use_link_previews") {
            return res;
        }
    }
    let q = crate::uploads::query(query);
    let Some(url) = q.get("url").cloned().flatten().filter(|u| !u.is_empty()) else {
        return crate::http::json(hyper::StatusCode::BAD_REQUEST, &json!({ "error": "missing_url", "message": "URL parameter is required" }));
    };
    crate::http::json(hyper::StatusCode::OK, &metadata(&url).await)
}

#[cfg(test)]
mod tests {
    #[test]
    fn sizes_read_off_headers() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend_from_slice(&[0, 0, 1, 0, 0, 0, 0, 200]);
        assert_eq!(super::header_size(&png), Some((256, 200)));
        assert_eq!(super::header_size(b"GIF89a\x10\x00\x20\x00"), Some((16, 32)));
        let jpeg = [0xff, 0xd8, 0xff, 0xe0, 0, 4, 0, 0, 0xff, 0xc0, 0, 17, 8, 0, 48, 0, 64, 3, 0, 0];
        assert_eq!(super::header_size(&jpeg), Some((64, 48)));
        assert_eq!(super::header_size(b"<svg/>"), None);
    }
}
