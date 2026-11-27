use std::time::Duration;

pub use gryt_core::http::Response;

/// Runs one of gryt-core's async requests to completion, giving up after `limit`.
pub fn block_on<T>(limit: Duration, fut: impl Future<Output = Result<T, gryt_core::http::Error>>) -> Result<T, String> {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
    rt.block_on(async {
        match tokio::time::timeout(limit, fut).await {
            Ok(r) => r.map_err(|e| e.to_string()),
            Err(_) => Err("context deadline exceeded".into()),
        }
    })
}

pub fn get(url: &str, limit: Duration) -> Result<Response, String> {
    block_on(limit, gryt_core::http::get(url, 4096))
}

// shortcut: gryt-core's Response drops the reason phrase, so this is the standard text; read the status line if a server sends its own.
pub fn status_text(code: u16) -> String {
    let reason = match code {
        200 => "OK",
        301 => "Moved Permanently",
        302 => "Found",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        500 => "Internal Server Error",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        _ => "",
    };
    format!("{code} {reason}").trim_end().to_string()
}
