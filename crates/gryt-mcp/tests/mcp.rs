use gryt_mcp::protocol::{handle, ServerMeta};
use serde_json::json;

fn meta() -> ServerMeta {
    ServerMeta { name: "gryt".into(), version: "0.0.0".into(), instructions: "test".into() }
}

#[tokio::test]
async fn answers_initialize_with_tools_as_its_only_capability() {
    let out = handle(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#, &[], &meta()).await.unwrap();
    assert_eq!(out["result"]["capabilities"], json!({ "tools": {} }));
}

#[tokio::test]
async fn does_not_answer_notifications_and_rejects_unknown_methods() {
    assert_eq!(handle(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#, &[], &meta()).await, None);
    let out = handle(r#"{"jsonrpc":"2.0","id":2,"method":"nope"}"#, &[], &meta()).await.unwrap();
    assert_eq!(out["error"]["code"], -32601);
}
