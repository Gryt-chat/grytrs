//! `index.ts` and `http.ts`: the listener and the public routes.

#[derive(Debug)]
pub struct HttpError {
    pub status: u16,
    pub code: &'static str,
    pub message: String,
    pub retry_after: Option<i64>,
}

impl HttpError {
    pub fn new(status: u16, code: &'static str, message: &str) -> Self {
        HttpError { status, code, message: message.into(), retry_after: None }
    }

    /// What `respondToError` says for anything that isn't an HttpError.
    pub fn internal() -> Self {
        Self::new(500, "internal", "Something went wrong")
    }
}
