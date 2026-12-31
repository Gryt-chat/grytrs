use std::future::Future;
use std::io::{BufRead as _, Write as _};
use std::pin::Pin;
use std::sync::Arc;

use serde_json::{json, Map, Value};

const PROTOCOL_VERSION: &str = "2025-06-18";

pub type Args = Map<String, Value>;
pub type ToolFuture = Pin<Box<dyn Future<Output = Result<String, String>> + Send>>;

pub struct Tool {
    pub name: &'static str,
    pub description: &'static str,
    pub input_schema: Value,
    pub read_only: bool,
    pub run: Box<dyn Fn(Args) -> ToolFuture + Send + Sync>,
}

pub struct ServerMeta {
    pub name: String,
    pub version: String,
    pub instructions: String,
}

fn shown(v: &Value) -> String {
    match v {
        Value::Null => "undefined".into(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

pub async fn handle(raw: &str, tools: &[Tool], meta: &ServerMeta) -> Option<Value> {
    let Ok(req) = serde_json::from_str::<Value>(raw) else {
        return Some(json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": "Parse error" } }));
    };
    let id = req.get("id").filter(|id| !id.is_null())?;
    let ok = |result: Value| Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }));
    let fail = |code: i64, message: String| Some(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } }));
    let params = &req["params"];

    match req["method"].as_str() {
        Some("initialize") => ok(json!({
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": { "tools": {} },
            "serverInfo": { "name": meta.name, "version": meta.version },
            "instructions": meta.instructions,
        })),
        Some("ping") => ok(json!({})),
        Some("tools/list") => ok(json!({
            "tools": tools.iter().map(|t| json!({
                "name": t.name,
                "description": t.description,
                "inputSchema": t.input_schema,
                "annotations": { "readOnlyHint": t.read_only, "destructiveHint": !t.read_only && t.name.starts_with("delete") },
            })).collect::<Vec<_>>(),
        })),
        Some("tools/call") => {
            let name = &params["name"];
            let Some(tool) = tools.iter().find(|t| name.as_str() == Some(t.name)) else {
                return fail(-32602, format!("Unknown tool: {}", shown(name)));
            };
            let args = params["arguments"].as_object().cloned().unwrap_or_default();
            // A tool failing is an answer the model should read, not a protocol error.
            match (tool.run)(args).await {
                Ok(text) => ok(json!({ "content": [{ "type": "text", "text": text }] })),
                Err(text) => ok(json!({ "content": [{ "type": "text", "text": text }], "isError": true })),
            }
        }
        _ => fail(-32601, format!("Method not found: {}", shown(&req["method"]))),
    }
}

// Newline-delimited JSON on stdin and stdout. Anything else on stdout breaks the client.
pub async fn serve_stdio(tools: Vec<Tool>, meta: ServerMeta) {
    let (tools, meta) = (Arc::new(tools), Arc::new(meta));
    let (lines_tx, mut lines) = tokio::sync::mpsc::unbounded_channel::<String>();
    std::thread::spawn(move || {
        let mut stdin = std::io::stdin().lock();
        let mut buf = Vec::new();
        while matches!(stdin.read_until(b'\n', &mut buf), Ok(n) if n > 0) {
            if lines_tx.send(String::from_utf8_lossy(&buf).into_owned()).is_err() {
                return;
            }
            buf.clear();
        }
    });
    while let Some(line) = lines.recv().await {
        if line.trim().is_empty() {
            continue;
        }
        let (tools, meta) = (tools.clone(), meta.clone());
        tokio::spawn(async move {
            if let Some(answer) = handle(&line, &tools, &meta).await {
                let mut out = std::io::stdout().lock();
                let _ = writeln!(out, "{answer}").and_then(|_| out.flush());
            }
        });
    }
}
