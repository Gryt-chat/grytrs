//! `ChatEditor`'s staged files and `uploadChatFile`: what a picked file is labelled as, and what a
//! refused upload tells the person sending it.

/// `File.type` as a browser fills it in from the extension, for what people send.
pub fn mime_for(name: &str) -> &'static str {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "svg" => "image/svg+xml",
        "mp4" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" | "opus" => "audio/ogg",
        "m4a" => "audio/mp4",
        "flac" => "audio/flac",
        "pdf" => "application/pdf",
        "zip" => "application/zip",
        "gz" => "application/gzip",
        "tar" => "application/x-tar",
        "json" => "application/json",
        "js" | "mjs" => "text/javascript",
        "html" | "htm" => "text/html",
        "css" => "text/css",
        "xml" => "text/xml",
        "txt" | "log" => "text/plain",
        "md" => "text/markdown",
        "csv" => "text/csv",
        _ => "application/octet-stream",
    }
}

const NO_STORAGE: &str = "This server can't store files yet, so pictures and files can't be sent here. Let whoever runs it know that file storage isn't set up.";
const UPLOADS_OFF: &str = "File uploads are turned off on this server. Let whoever runs it know if you need them.";

/// `uploadChatFile`'s error: the server's message unless it names storage config, then what a
/// storage code means, then the code, then the status.
pub fn upload_refused(body: &[u8], status: u16) -> String {
    let data: serde_json::Value = serde_json::from_slice(body).unwrap_or_default();
    let text = |k: &str| data.get(k).and_then(serde_json::Value::as_str).filter(|s| !s.is_empty());
    let code = text("error").and_then(|e| match e {
        "s3_not_configured" | "S3_BUCKET not configured" => Some(NO_STORAGE),
        "s3_disabled" => Some(UPLOADS_OFF),
        _ => None,
    });
    match (text("message"), code) {
        (Some(m), _) if !m.contains("S3_BUCKET") && !m.contains("DISABLE_S3") => m.to_string(),
        (_, Some(c)) => c.to_string(),
        (Some(m), None) => m.to_string(),
        (None, None) => text("error").map_or_else(|| format!("Upload failed ({status})"), str::to_string),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picked_file_is_labelled_by_its_extension() {
        assert_eq!(mime_for("Shot.PNG"), "image/png");
        assert_eq!(mime_for("notes.txt"), "text/plain");
        assert_eq!(mime_for("noext"), "application/octet-stream");
    }

    #[test]
    fn storage_config_words_become_something_a_member_can_pass_on() {
        assert_eq!(upload_refused(br#"{"error":"s3_disabled"}"#, 503), UPLOADS_OFF);
        assert_eq!(upload_refused(br#"{"error":"s3_not_configured","message":"S3_BUCKET missing"}"#, 503), NO_STORAGE);
        assert_eq!(upload_refused(br#"{"message":"File too large"}"#, 413), "File too large");
        assert_eq!(upload_refused(b"", 500), "Upload failed (500)");
    }
}
