use serde_json::{json, Value};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LastView {
    Server { host: String },
    Dm { host: String, conversation_id: Option<String> },
    Discovery,
}

pub fn last_view_from(v: &Value) -> Option<LastView> {
    let o = v.as_object()?;
    let host = || o.get("host").and_then(Value::as_str).map(String::from);
    match o.get("kind").and_then(Value::as_str)? {
        "discovery" => Some(LastView::Discovery),
        "server" => Some(LastView::Server { host: host()? }),
        "dm" => {
            let conversation_id = match o.get("conversationId")? {
                Value::Null => None,
                Value::String(s) => Some(s.clone()),
                _ => return None,
            };
            Some(LastView::Dm { host: host()?, conversation_id })
        }
        _ => None,
    }
}

pub fn last_view_value(view: &LastView) -> Value {
    match view {
        LastView::Server { host } => json!({ "kind": "server", "host": host }),
        LastView::Dm { host, conversation_id } => json!({ "kind": "dm", "host": host, "conversationId": conversation_id }),
        LastView::Discovery => json!({ "kind": "discovery" }),
    }
}

pub fn last_view_host(view: Option<&LastView>) -> Option<&str> {
    match view? {
        LastView::Server { host } | LastView::Dm { host, .. } => Some(host),
        LastView::Discovery => None,
    }
}
