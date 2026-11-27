//! `models.ts`: the two things that can read a report and say what it is, against one schema.
//! Anthropic and Ollama, over plain HTTP(S) through gryt_core's client.

use std::time::Duration;

use gryt_core::http;
use rand_core::{OsRng, RngCore};

use crate::config::TriageConfig;
use crate::json::{self, JsStr, Value};

#[derive(Clone, Copy, PartialEq)]
pub enum Purpose {
    Triage,
    Draft,
}

#[derive(Debug)]
pub struct ModelError {
    pub message: String,
    /// `err.name === "TimeoutError"`.
    pub timeout: bool,
}

fn fail(message: impl Into<String>) -> ModelError {
    ModelError { message: message.into(), timeout: false }
}

const CAP: usize = 16 << 20;

pub struct Model {
    pub name: String,
    cfg: TriageConfig,
}

/// Greedy decoding in thinking mode can loop until the timeout, so thinking gets Qwen's sampling.
fn sampling(think: bool) -> Vec<(&'static str, Value)> {
    if think {
        vec![("temperature", Value::Num(0.6)), ("top_p", Value::Num(0.95)), ("top_k", Value::Num(20.0))]
    } else {
        vec![("temperature", Value::Num(0.0))]
    }
}

fn units(s: &str, max: usize) -> String {
    let u: Vec<u16> = s.encode_utf16().take(max).collect();
    String::from_utf16_lossy(&u)
}

impl Model {
    pub fn new(cfg: &TriageConfig) -> Model {
        let name = if cfg.provider == "ollama" { format!("ollama:{}", cfg.model) } else { format!("anthropic:{}", cfg.model) };
        if cfg.provider == "ollama" {
            eprintln!("[triage] {} on {}", cfg.model, cfg.ollama_url);
        } else {
            eprintln!("[triage] {} through the API", cfg.model);
        }
        Model { name, cfg: cfg.clone() }
    }

    /// Returns whatever the model said, which the schema constrains to JSON.
    pub async fn classify(&self, system: &str, prompt: &JsStr, schema: &Value, purpose: Purpose) -> Result<JsStr, ModelError> {
        if self.cfg.provider == "ollama" {
            let think = if purpose == Purpose::Draft { self.cfg.draft_think } else { self.cfg.think };
            let limit = Duration::from_millis(self.cfg.timeout_ms as u64);
            return tokio::time::timeout(limit, self.ollama(system, prompt, schema, think))
                .await
                .unwrap_or_else(|_| Err(ModelError { message: "The operation was aborted due to timeout".into(), timeout: true }));
        }
        self.anthropic(system, prompt, schema).await
    }

    async fn ollama(&self, system: &str, prompt: &JsStr, schema: &Value, think: bool) -> Result<JsStr, ModelError> {
        let c = &self.cfg;
        let mut options = sampling(think);
        options.push(("num_ctx", Value::Num(c.num_ctx as f64)));
        let body = crate::http::obj(&[
            ("model", json::s(&c.model)),
            ("stream", Value::Bool(true)),
            ("format", schema.clone()),
            ("keep_alive", json::s(&c.keep_alive)),
            ("think", Value::Bool(think)),
            ("options", crate::http::obj(&options)),
            ("messages", Value::Arr(vec![
                crate::http::obj(&[("role", json::s("system")), ("content", json::s(system))]),
                crate::http::obj(&[("role", json::s("user")), ("content", Value::Str(prompt.clone()))]),
            ])),
        ]);
        let url = format!("{}/api/chat", c.ollama_url.strip_suffix('/').unwrap_or(&c.ollama_url));
        let text = json::stringify(&body);
        let res = http::send("POST", &url, CAP, None, Some(&http::Body::json(text.as_bytes()))).await.map_err(|e| fail(e.to_string()))?;
        let body = String::from_utf8_lossy(&res.body).into_owned();
        if !(200..300).contains(&res.status) {
            return Err(fail(format!("Ollama replied {} {}", res.status, units(&body, 200))));
        }
        // One JSON object per line, each carrying the next fragment. A last line without its newline is never read.
        let mut content: JsStr = Vec::new();
        let complete = body.rfind('\n').map_or("", |i| &body[..i]);
        for line in complete.split('\n') {
            if json::trim(&json::u(line)).is_empty() {
                continue;
            }
            let Some(frame) = json::parse(&json::u(line)).and_then(json::into_obj) else { return Err(fail("Unexpected token in JSON")) };
            if let Some(e) = frame.get("error").filter(|e| !matches!(e, Value::Null | Value::Bool(false)) && !matches!(e, Value::Str(s) if s.is_empty())) {
                return Err(fail(format!("Ollama: {}", js_string(e))));
            }
            if let Some(Value::Obj(m)) = frame.get("message") {
                if let Some(Value::Str(s)) = m.get("content") {
                    content.extend_from_slice(s);
                }
            }
        }
        // Belt and braces for a thinking model that narrates anyway.
        Ok(json::trim(&strip_think(&content)).to_vec())
    }

    async fn anthropic(&self, system: &str, prompt: &JsStr, schema: &Value) -> Result<JsStr, ModelError> {
        let key = crate::config::trimmed("ANTHROPIC_API_KEY");
        let Some(key) = key else {
            return Err(fail("Could not resolve authentication method. Expected either apiKey or authToken to be set. Or for one of the \"X-Api-Key\" or \"Authorization\" headers to be explicitly omitted"));
        };
        let base = crate::config::trimmed("ANTHROPIC_BASE_URL").unwrap_or("https://api.anthropic.com".into());
        let url = format!("{}/v1/messages", base.strip_suffix('/').unwrap_or(&base));
        let body = crate::http::obj(&[
            ("model", json::s(&self.cfg.model)),
            ("max_tokens", Value::Num(2000.0)),
            ("system", json::s(system)),
            ("messages", Value::Arr(vec![crate::http::obj(&[("role", json::s("user")), ("content", Value::Str(prompt.clone()))])])),
            ("output_config", crate::http::obj(&[("effort", json::s("low")), ("format", crate::http::obj(&[("type", json::s("json_schema")), ("schema", schema.clone())]))])),
        ]);
        let text = json::stringify(&body);
        let headers = [("x-api-key", key.as_str()), ("anthropic-version", "2023-06-01")];
        // The SDK tries three times: a connection error, a 408, 409, 429 or a 5xx is worth another go.
        let mut attempt = 0;
        let res = loop {
            let sent = tokio::time::timeout(Duration::from_secs(600), http::post_with_headers(&url, CAP, &http::Body::json(text.as_bytes()), &headers)).await;
            let (retryable, retry_after) = match &sent {
                Ok(Ok(r)) => (matches!(r.status, 408 | 409 | 429 | 500..), r.retry_after.as_deref().and_then(|v| v.trim().parse::<f64>().ok())),
                _ => (true, None),
            };
            if !retryable || attempt == 2 {
                break sent;
            }
            let mut jitter = [0u8; 1];
            OsRng.fill_bytes(&mut jitter);
            let backoff = 0.5 * f64::from(1u32 << attempt) * (1.0 - f64::from(jitter[0]) / 255.0 * 0.25);
            tokio::time::sleep(Duration::from_secs_f64(retry_after.filter(|s| (0.0..60.0).contains(s)).unwrap_or(backoff))).await;
            attempt += 1;
        };
        let res = match res {
            Err(_) => return Err(fail("Request timed out.")),
            Ok(Err(_)) => return Err(fail("Connection error.")),
            Ok(Ok(r)) => r,
        };
        let raw = String::from_utf8_lossy(&res.body).into_owned();
        let parsed = json::parse(&json::u(&raw));
        if !(200..300).contains(&res.status) {
            return Err(fail(api_error(res.status, parsed.as_ref(), &raw)));
        }
        let Some(msg) = parsed.and_then(json::into_obj) else { return Err(fail("Unexpected end of JSON input")) };
        // A safety classifier can decline outright, and it arrives as a 200 with no content.
        if msg.get("stop_reason") == Some(&json::s("refusal")) {
            let category = match msg.get("stop_details") {
                Some(Value::Obj(d)) => d.get("category").filter(|c| !matches!(c, Value::Null)).map(js_string),
                _ => None,
            };
            return Err(fail(format!("Refused ({})", category.unwrap_or("no category".into()))));
        }
        let mut out: JsStr = Vec::new();
        if let Some(Value::Arr(blocks)) = msg.get("content") {
            for b in blocks {
                if let Value::Obj(b) = b {
                    if b.get("type") == Some(&json::s("text")) {
                        if let Some(Value::Str(t)) = b.get("text") {
                            out.extend_from_slice(t);
                        }
                    }
                }
            }
        }
        Ok(out)
    }
}

/// `APIError.makeMessage`.
fn api_error(status: u16, body: Option<&Value>, raw: &str) -> String {
    let msg = match body {
        Some(Value::Obj(o)) => match o.get("message") {
            Some(Value::Str(s)) if !s.is_empty() => Some(json::utf8(s)),
            Some(m) if !matches!(m, Value::Null | Value::Bool(false) | Value::Str(_)) => Some(json::stringify(m)),
            _ => Some(json::stringify(body.unwrap_or(&Value::Null))),
        },
        Some(v @ (Value::Arr(_) | Value::Str(_))) => Some(json::stringify(v)),
        _ => Some(raw.to_string()).filter(|r| !r.is_empty()),
    };
    match msg {
        Some(m) => format!("{status} {m}"),
        None => format!("{status} status code (no body)"),
    }
}

/// `String(value)` for what a model or Ollama puts in a field.
fn js_string(v: &Value) -> String {
    match v {
        Value::Str(s) => json::utf8(s),
        Value::Num(n) => json::number(*n),
        Value::Bool(b) => b.to_string(),
        Value::Null => "null".into(),
        Value::Arr(_) => "[object Array]".into(),
        Value::Obj(_) => "[object Object]".into(),
    }
}

/// `.replace(/<think>[\s\S]*?<\/think>/g, "")`.
fn strip_think(s: &[u16]) -> JsStr {
    let (open, close) = (json::u("<think>"), json::u("</think>"));
    let find = |from: usize, pat: &[u16]| s[from..].windows(pat.len()).position(|w| w == pat).map(|i| i + from);
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(a) = find(i, &open) {
        let Some(b) = find(a + open.len(), &close) else { break };
        out.extend_from_slice(&s[i..a]);
        i = b + close.len();
    }
    out.extend_from_slice(&s[i..]);
    out
}
