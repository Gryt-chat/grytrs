//! Discord's HTTP API as the bridge calls it through discord.js's `REST`: the bot token, JSON in
//! and out, and a wait when Discord says to. shortcut: no per-bucket queue, a 429 is waited out
//! and retried; add buckets if the bridge starts hitting them.

use std::time::Duration;

use serde_json::Value;

const ATTEMPTS: usize = 5;

/// Where the API is. `DISCORD_API_BASE` exists for a fake Discord in tests.
pub(crate) fn base() -> String {
    std::env::var("DISCORD_API_BASE").ok().filter(|b| !b.is_empty()).unwrap_or_else(|| "https://discord.com/api/v10".into())
}

#[derive(Debug)]
pub(crate) struct RestError {
    pub(crate) status: u16,
    /// Discord's own error code from the body, when it sent one.
    pub(crate) code: Option<i64>,
    pub(crate) message: String,
}

impl std::fmt::Display for RestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.message, self.status)
    }
}

/// How long a 429 says to wait, from the body's `retry_after` or the header.
fn wait_for(reply: &crate::fetch::Reply) -> Duration {
    let body = serde_json::from_str::<Value>(&reply.body).ok().and_then(|b| b["retry_after"].as_f64());
    let secs = body.or_else(|| reply.header("retry-after").and_then(|h| h.parse().ok())).unwrap_or(1.0);
    Duration::from_secs_f64(secs.clamp(0.0, 60.0))
}

#[derive(Clone)]
pub(crate) struct Rest {
    token: String,
}

impl Rest {
    pub(crate) fn new(token: &str) -> Self {
        Self { token: token.to_string() }
    }

    /// One call; `route` starts with a slash. Answers the JSON body, or null for a 204.
    pub(crate) async fn call(&self, method: &str, route: &str, body: Option<&Value>) -> Result<Value, RestError> {
        let url = format!("{}{route}", base());
        let auth = format!("Bot {}", self.token);
        let text = body.map(Value::to_string);
        let mut headers = vec![("user-agent", "DiscordBot (https://gryt.chat, 1)")];
        // Interaction replies and webhook-token routes carry their own token, so discord.js sends no bot token.
        if !route.starts_with("/interactions/") && !route.starts_with("/webhooks/") {
            headers.push(("authorization", auth.as_str()));
        }
        if text.is_some() {
            headers.push(("content-type", "application/json"));
        }
        for _ in 0..ATTEMPTS {
            let reply = crate::fetch::request(method, &url, &headers, text.as_deref().map(str::as_bytes), Duration::from_secs(15))
                .await
                .map_err(|message| RestError { status: 0, code: None, message })?;
            if reply.status == 429 {
                tokio::time::sleep(wait_for(&reply)).await;
                continue;
            }
            let json = if reply.body.is_empty() { Value::Null } else { serde_json::from_str(&reply.body).unwrap_or(Value::Null) };
            if reply.ok() {
                return Ok(json);
            }
            let message = json["message"].as_str().map_or_else(|| format!("{method} {route} failed"), String::from);
            return Err(RestError { status: reply.status, code: json["code"].as_i64(), message });
        }
        Err(RestError { status: 429, code: None, message: "Discord kept asking to wait".into() })
    }

    pub(crate) async fn get(&self, route: &str) -> Result<Value, RestError> {
        self.call("GET", route, None).await
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn waits_as_told() {
        let reply = |body: &str, header: Option<&str>| crate::fetch::Reply { status: 429, body: body.into(), headers: header.map(|h| vec![("retry-after".into(), h.into())]).unwrap_or_default() };
        assert_eq!(super::wait_for(&reply(r#"{"retry_after": 0.25}"#, Some("9"))).as_millis(), 250);
        assert_eq!(super::wait_for(&reply("", Some("2"))).as_secs(), 2);
        assert_eq!(super::wait_for(&reply("", None)).as_secs(), 1);
    }

    #[tokio::test]
    #[ignore = "reaches discord.com"]
    async fn discord_refuses_a_made_up_token() {
        let e = super::Rest::new("not-a-token").get("/applications/@me").await.unwrap_err();
        assert_eq!((e.status, e.code), (401, Some(0)));
    }
}
