//! `server:join`, the first half of `server/src/socket/handlers/join.ts`.

use serde_json::{Value, json};

use crate::auth::identity::BotDeclaration;
use crate::config::Service;
use crate::http::State;
use crate::js;
use crate::socket::Conn;

fn error(conn: &Conn, error: &str, message: &str) {
    conn.emit("server:error", json!({ "error": error, "message": message }));
}

/// Hands out the challenge. Nothing here is trusted: it's bound to the nonce so
/// it can't change before `server:verify`, and checked again there.
pub fn join(state: &State, conn: &Conn, p: &Value) {
    // shortcut: no per-address rate limit yet; it comes with the others in slice 8.
    match &state.cfg.service {
        Service::InService => {}
        Service::Misconfigured { var, value } => return error(conn, "auth_misconfigured", &format!("Unsupported {var} \"{value}\".")),
        Service::Closed => return error(conn, "auth_disabled", "This server has disabled authentication."),
    }
    // `(payload?.nickname || "User").trim()` throws on anything truthy but a string.
    let nickname = match p.get("nickname") {
        Some(Value::String(s)) if !s.is_empty() => js::trim(s),
        n if !js::truthy(n) => "User",
        _ => return error(conn, "join_failed", "Failed to initiate join."),
    };
    if js::len(nickname) > 50 {
        return error(conn, "invalid_nickname", "Nickname too long (max 50).");
    }
    let host = conn.host.as_deref().filter(|h| !h.is_empty()).unwrap_or("unknown");
    let invite = p.get("inviteCode").and_then(Value::as_str).map(|s| js::trim(s).to_string());
    let bot = js::truthy(p.get("bot")).then(|| {
        let b = &p["bot"];
        let text = |k: &str| b.get(k).and_then(Value::as_str).map(String::from);
        BotDeclaration {
            permissions: b["permissions"].as_array().into_iter().flatten().filter_map(Value::as_str).take(64).map(String::from).collect(),
            description: text("description"),
            claim_token: text("claimToken"),
        }
    });
    let nonce = state.challenges.create(&conn.id, host, nickname, invite, bot);
    conn.emit("server:challenge", json!({ "nonce": nonce, "serverHost": host, "identityTiers": state.cfg.identity_tiers }));
}
